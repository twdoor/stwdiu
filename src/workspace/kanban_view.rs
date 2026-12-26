use std::{
    cell::RefCell,
    collections::BTreeMap,
    path::{Path, PathBuf},
    rc::Rc,
};

use contwr::{
    controls::{
        Button, ButtonVariant, Checkbox, ColorSwatch, Field, IconButton, InputEvent, ScrollArea,
        Scrollbar, TextInput,
    },
    display::{badge, divider, progress_bar},
    icons::IconName,
    layout::{column, icon, row, small_label},
    surfaces::{Cutout, paper_shadows, scroll_edges},
    theme::{ActiveTheme, ControlSize, Elevation, HUE_NAMES, IconSize, Tone, corner_radius},
};
use gpui::{
    AnyElement, App, Axis, Bounds, ClickEvent, Context, DispatchPhase, Div, Entity, FontWeight,
    Hsla, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, Pixels, Point,
    ScrollHandle, SharedString, Subscription, Window, canvas, div, img, point, prelude::*, px,
    relative, size,
};

use super::{
    Page, Workspace,
    context_menu::Action,
    markdown_view::ReadingMode,
    sidebar::{VaultDragKind, VaultItemDrag},
    view::{display_name, icon_button, kind_icon},
};
use crate::{
    kanban::{
        CardFilter, CardKind, CardPriority, CardSort, KanbanBoard, KanbanCard, KanbanCardMeta,
        KanbanColumn,
    },
    templates::{self, DEFAULT_STYLE},
    vault::{Kind, Vault, portable_path, relative_path},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum KanbanViewMode {
    #[default]
    Board,
    List,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum QuickEditTarget {
    NewCard(String),
    NewColumn,
    RenameColumn(String),
    ColumnWip(String),
    NewLabel,
    NewMilestone,
}

pub(super) struct QuickEdit {
    pub(super) target: QuickEditTarget,
    pub(super) input: Entity<TextInput>,
    pub(super) extra_input: Option<Entity<TextInput>>,
    pub(super) label_color: usize,
    _subs: Vec<Subscription>,
}

pub(super) struct CardDrawerState {
    pub(super) card_path: PathBuf,
    pub(super) card_id: String,
    title_input: Entity<TextInput>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) body_input: Entity<TextInput>,
    due_input: Entity<TextInput>,
    estimate_input: Entity<TextInput>,
    editing_body: bool,
    link_picker_open: bool,
    link_query: Entity<TextInput>,
    loaded_source: String,
    pub(super) dirty: bool,
    _subs: Vec<Subscription>,
}

pub(super) struct KanbanPaneState {
    board_path: Option<PathBuf>,
    pub(super) view_mode: KanbanViewMode,
    pub(super) sort: CardSort,
    pub(super) search: Option<Entity<TextInput>>,
    _search_sub: Option<Subscription>,
    pub(super) filter_priority: Option<CardPriority>,
    pub(super) filter_kind: Option<CardKind>,
    pub(super) filter_label: Option<String>,
    pub(super) filter_milestone: Option<String>,
    pub(super) quick_edit: Option<QuickEdit>,
    pub(super) category_import_column: Option<String>,
    pub(super) filter_open: bool,
    pub(super) manage_taxonomy: bool,
    pub(super) mobile_lane: Option<String>,
    pub(super) collapsed_checklists: std::collections::HashSet<String>,
    pub(super) drawer: Option<CardDrawerState>,
    pub(super) scroll: ScrollHandle,
}

impl Default for KanbanPaneState {
    fn default() -> Self {
        Self {
            board_path: None,
            view_mode: KanbanViewMode::default(),
            sort: CardSort::default(),
            search: None,
            _search_sub: None,
            filter_priority: None,
            filter_kind: None,
            filter_label: None,
            filter_milestone: None,
            quick_edit: None,
            category_import_column: None,
            filter_open: false,
            manage_taxonomy: false,
            mobile_lane: None,
            collapsed_checklists: std::collections::HashSet::new(),
            drawer: None,
            scroll: ScrollHandle::new(),
        }
    }
}

impl KanbanPaneState {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    pub(super) fn active_filter_count(&self) -> usize {
        usize::from(self.filter_priority.is_some())
            + usize::from(self.filter_kind.is_some())
            + usize::from(self.filter_label.is_some())
            + usize::from(self.filter_milestone.is_some())
    }

    pub(super) fn filter(&self, cx: &App) -> CardFilter {
        let query = self
            .search
            .as_ref()
            .map(|input| input.read(cx).text().to_owned())
            .unwrap_or_default();
        let labels = self.filter_label.iter().cloned().collect();
        CardFilter {
            query,
            labels,
            priority: self.filter_priority,
            milestone: self.filter_milestone.clone(),
            kind: self.filter_kind,
            column: None,
        }
    }

    pub(super) fn clear_filters(&mut self, window: &mut Window, cx: &mut App) {
        self.filter_priority = None;
        self.filter_kind = None;
        self.filter_label = None;
        self.filter_milestone = None;
        if let Some(search) = &self.search {
            search.update(cx, |input, cx| input.set_text("", window, cx));
        }
    }
}

#[derive(Clone)]
pub(super) struct NativeCardDrag {
    slot: usize,
    board_path: PathBuf,
    card_id: String,
    from_column: String,
    from_index: usize,
    title: String,
    bounds: Bounds<Pixels>,
    start: Point<Pixels>,
    position: Point<Pixels>,
    moving: bool,
}

struct LayoutCard {
    id: String,
    column: String,
    index: usize,
    bounds: Bounds<Pixels>,
}

#[derive(Default)]
struct NativeLayout {
    lanes: Vec<(String, Bounds<Pixels>)>,
    cards: Vec<LayoutCard>,
    stacks: Vec<ScrollHandle>,
}

struct DropSpot<'a> {
    column: &'a str,
    index: usize,
    marker: Bounds<Pixels>,
}

fn trash_bounds(view: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds::new(
        point(view.right() - px(68.), view.bottom() - px(68.)),
        size(px(56.), px(56.)),
    )
}

impl NativeLayout {
    fn destination(&self, drag: &NativeCardDrag, view: Bounds<Pixels>) -> Option<DropSpot<'_>> {
        let pos = drag.position;
        if !view.contains(&pos) || trash_bounds(view).contains(&pos) {
            return None;
        }
        let (column, bounds) = self
            .lanes
            .iter()
            .find(|(_, b)| pos.x >= b.left() && pos.x < b.right())?;
        let mut y = bounds.top() + px(48.);
        let mut index = 0usize;
        for card in self
            .cards
            .iter()
            .filter(|c| &c.column == column && c.id != drag.card_id)
        {
            let removed = usize::from(drag.from_column == *column && drag.from_index < card.index);
            if pos.y < card.bounds.center().y {
                index = card.index - removed;
                y = card.bounds.top() - px(4.);
                break;
            }
            index = card.index + 1 - removed;
            y = card.bounds.bottom() + px(4.);
        }
        if let Some(stack) = self
            .stacks
            .iter()
            .map(|s| s.bounds())
            .find(|b| b.left() >= bounds.left() && b.right() <= bounds.right())
        {
            y = y.clamp(stack.top(), stack.bottom());
        }
        let marker = Bounds::new(
            point(bounds.left() + px(10.), y - px(1.5)),
            size(bounds.size.width - px(20.), px(3.)),
        );
        Some(DropSpot {
            column,
            index,
            marker,
        })
    }

    fn edge_scroll(
        &self,
        board: &ScrollHandle,
        pos: Point<Pixels>,
    ) -> Option<(ScrollHandle, Point<Pixels>)> {
        fn edge(position: Pixels, start: Pixels, end: Pixels) -> Pixels {
            if position < start + px(32.) {
                px(8.)
            } else if position > end - px(32.) {
                -px(8.)
            } else {
                px(0.)
            }
        }
        let view = board.bounds();
        if !view.contains(&pos) || trash_bounds(view).contains(&pos) {
            return None;
        }
        let dx = edge(pos.x, view.left(), view.right());
        if dx != px(0.) {
            return Some((board.clone(), point(dx, px(0.))));
        }
        let stack = self
            .stacks
            .iter()
            .find(|s| pos.x >= s.bounds().left() && pos.x < s.bounds().right())?;
        let dy = edge(pos.y, stack.bounds().top(), stack.bounds().bottom());
        (dy != px(0.)).then(|| (stack.clone(), point(px(0.), dy)))
    }
}

pub(super) fn label_hue_index(color: &str) -> usize {
    HUE_NAMES
        .iter()
        .position(|name| name.eq_ignore_ascii_case(color.trim()))
        .unwrap_or(0)
}

pub(super) fn board_title(path: &Path, board: &KanbanBoard) -> String {
    if board.title.trim().is_empty() {
        display_name(path.parent().unwrap_or(path))
    } else {
        board.title.clone()
    }
}

pub(super) fn priority_color(priority: CardPriority, colors: &contwr::theme::Palette) -> Hsla {
    match priority {
        CardPriority::Urgent => colors.danger,
        CardPriority::High => colors.warning,
        CardPriority::Normal => colors.fg_muted,
        CardPriority::Low => colors.fg_subtle,
    }
}

impl Workspace {
    pub(super) fn flush_kanban_drawer(&mut self, slot: usize, cx: &mut Context<Self>) -> bool {
        let Some(board_path) = self.native_kanban[slot].board_path.clone() else {
            return true;
        };
        let Some(drawer) = self.native_kanban[slot].drawer.as_ref() else {
            return true;
        };
        if !drawer.dirty {
            return true;
        }
        let card_path = drawer.card_path.clone();
        let card_id = drawer.card_id.clone();
        let title = drawer.title_input.read(cx).text().trim().to_owned();
        let body = drawer.body_input.read(cx).text().to_owned();
        let due_raw = drawer.due_input.read(cx).text().trim().to_owned();
        let est_raw = drawer.estimate_input.read(cx).text().trim().to_owned();
        let loaded_source = drawer.loaded_source.clone();

        let Some(entry_text) = self
            .vault
            .as_ref()
            .and_then(|v| v.entries.get(&card_path))
            .map(|e| e.text.clone())
        else {
            self.set_notice("This card was removed. Copy your edits before leaving.", cx);
            return false;
        };
        let mut card = match KanbanCard::parse(&entry_text, &card_id) {
            Ok(card) => card,
            Err(err) => {
                self.set_status(err, cx);
                return false;
            }
        };
        let due = (!due_raw.is_empty()).then_some(due_raw);
        let estimate = if est_raw.is_empty() {
            None
        } else {
            match est_raw.parse::<u32>() {
                Ok(n) => Some(n),
                Err(_) => {
                    self.set_notice("Estimate must be a whole number.", cx);
                    return false;
                }
            }
        };
        // Merge metadata changes (including cover updates) made while the sheet
        // was open. Never mark a conflicting draft as saved.
        if entry_text != loaded_source
            && !KanbanCard::parse(&loaded_source, &card_id).is_ok_and(|base| {
                base.meta.title == card.meta.title
                    && base.body == card.body
                    && base.meta.due == card.meta.due
                    && base.meta.estimate == card.meta.estimate
            })
        {
            self.set_notice(
                "Card changed elsewhere. Copy your draft before reloading.",
                cx,
            );
            return false;
        }
        if !title.is_empty() {
            card.meta.title = title;
        }
        card.body = body;
        card.meta.due = due;
        card.meta.estimate = estimate;
        if let Err(err) = self.apply_board_edit(cx, |vault| {
            vault.update_kanban_card(&board_path, &card_path, card)
        }) {
            self.set_status(err, cx);
            return false;
        }
        let new_source = self
            .vault
            .as_ref()
            .unwrap()
            .entries
            .get(&card_path)
            .map(|e| e.text.clone())
            .unwrap_or_default();
        if let Some(d) = self.native_kanban[slot].drawer.as_mut() {
            d.loaded_source = new_source;
            d.dirty = false;
        }
        true
    }

    pub(super) fn sync_kanban_board_state(
        &mut self,
        slot: usize,
        board_path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.native_kanban[slot].board_path.as_deref() != Some(board_path) {
            let _ = self.flush_kanban_drawer(slot, cx);
            self.native_kanban[slot].reset();
            self.native_kanban[slot].board_path = Some(board_path.to_owned());
            let bp = board_path.to_owned();
            self.mutate_board(
                window,
                cx,
                move |vault| vault.sync_kanban_board_categories(&bp),
                |_, changed, _, cx| {
                    if changed {
                        cx.notify();
                    }
                },
            );
        }
        if self.native_kanban[slot].search.is_none() {
            let input = cx.new(|cx| {
                TextInput::new(window, cx).placeholder("Filter cards…", window, cx)
            });
            let sub = cx.subscribe_in(
                &input,
                window,
                move |_, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Changed | InputEvent::Submit) {
                        cx.notify();
                    }
                },
            );
            self.native_kanban[slot].search = Some(input);
            self.native_kanban[slot]._search_sub = Some(sub);
        }
    }

    pub(super) fn begin_native_quick_edit(
        &mut self,
        slot: usize,
        target: QuickEditTarget,
        initial: &str,
        placeholder: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            let mut field = TextInput::new(window, cx).placeholder(placeholder.into(), window, cx);
            if !initial.is_empty() {
                field.set_text(initial, window, cx);
            }
            field
        });
        let extra_input = if target == QuickEditTarget::NewMilestone {
            Some(cx.new(|cx| TextInput::new(window, cx).placeholder("Due YYYY-MM-DD", window, cx)))
        } else {
            None
        };
        let mut subs = vec![cx.subscribe_in(
            &input,
            window,
            move |view, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Submit) {
                    view.submit_native_quick_edit(slot, window, cx);
                }
            },
        )];
        if let Some(extra) = &extra_input {
            subs.push(cx.subscribe_in(
                extra,
                window,
                move |view, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Submit) {
                        view.submit_native_quick_edit(slot, window, cx);
                    }
                },
            ));
        }
        window.focus(&input.read(cx).focus().clone(), cx);
        self.native_kanban[slot].quick_edit = Some(QuickEdit {
            target,
            input,
            extra_input,
            label_color: 0,
            _subs: subs,
        });
        cx.notify();
    }

    pub(super) fn cancel_native_quick_edit(
        &mut self,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.native_kanban[slot].quick_edit = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn submit_native_quick_edit(
        &mut self,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(board_path) = self.native_kanban[slot].board_path.clone() else {
            return;
        };
        let Some(edit) = self.native_kanban[slot].quick_edit.take() else {
            return;
        };
        let text = edit.input.read(cx).text().trim().to_owned();
        let extra = edit
            .extra_input
            .as_ref()
            .map(|e| e.read(cx).text().trim().to_owned());
        let color_name = HUE_NAMES[edit.label_color % HUE_NAMES.len()].to_owned();
        let target = edit.target;

        match target {
            QuickEditTarget::NewCard(col_id) => {
                if text.is_empty() {
                    window.focus(&self.focus, cx);
                    cx.notify();
                    return;
                }
                let card = KanbanCard {
                    meta: KanbanCardMeta {
                        title: text,
                        column: col_id.clone(),
                        ..Default::default()
                    },
                    body: String::new(),
                };
                let col_id_next = col_id.clone();
                self.mutate_board(
                    window,
                    cx,
                    move |vault| vault.create_kanban_card(&board_path, &col_id, card),
                    move |view, _, window, cx| {
                        view.status = None;
                        if view.mobile.is_some() {
                            let pane = &mut view.native_kanban[slot];
                            pane.mobile_lane = Some(col_id_next);
                            if !pane.filter(cx).is_empty() {
                                pane.clear_filters(window, cx);
                            }
                            if pane.view_mode == KanbanViewMode::Board
                                && pane.sort == CardSort::Manual
                            {
                                pane.scroll.scroll_to_bottom();
                            }
                            window.focus(&view.focus, cx);
                            cx.notify();
                            return;
                        }
                        view.begin_native_quick_edit(
                            slot,
                            QuickEditTarget::NewCard(col_id_next),
                            "",
                            "Card title…",
                            window,
                            cx,
                        );
                    },
                );
            }
            QuickEditTarget::NewColumn => {
                if !text.is_empty() {
                    self.mutate_kanban_board(slot, board_path, window, cx, move |board| {
                        board.add_column(&text)?;
                        Ok(())
                    });
                }
                window.focus(&self.focus, cx);
                cx.notify();
            }
            QuickEditTarget::RenameColumn(col_id) => {
                if !text.is_empty() {
                    self.mutate_kanban_board(slot, board_path, window, cx, move |board| {
                        board.rename_column(&col_id, &text)
                    });
                }
                window.focus(&self.focus, cx);
                cx.notify();
            }
            QuickEditTarget::ColumnWip(col_id) => {
                let wip = if text.is_empty() {
                    0
                } else {
                    match text.parse::<usize>() {
                        Ok(n) => n,
                        Err(_) => {
                            self.set_notice("WIP limit must be a whole number (0 = none).", cx);
                            return;
                        }
                    }
                };
                self.mutate_kanban_board(slot, board_path, window, cx, move |board| {
                    board.set_column_wip(&col_id, wip)
                });
                window.focus(&self.focus, cx);
                cx.notify();
            }
            QuickEditTarget::NewLabel => {
                if !text.is_empty() {
                    self.mutate_kanban_board(slot, board_path, window, cx, move |board| {
                        board.upsert_label(&text, &color_name)?;
                        Ok(())
                    });
                }
                window.focus(&self.focus, cx);
                cx.notify();
            }
            QuickEditTarget::NewMilestone => {
                if !text.is_empty() {
                    self.mutate_kanban_board(slot, board_path, window, cx, move |board| {
                        board.upsert_milestone(&text, extra)?;
                        Ok(())
                    });
                }
                window.focus(&self.focus, cx);
                cx.notify();
            }
        }
    }

    pub(super) fn mutate_kanban_board(
        &mut self,
        _slot: usize,
        board_path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
        op: impl FnOnce(&mut KanbanBoard) -> anyhow::Result<()> + 'static,
    ) {
        self.mutate_board(
            window,
            cx,
            move |vault| {
                let mut board = vault
                    .kanbans
                    .get(&board_path)
                    .map(|(b, _)| b.clone())
                    .ok_or_else(|| anyhow::anyhow!("The kanban board is missing"))?;
                op(&mut board)?;
                vault.save_kanban(&board_path, board)
            },
            |view, (), _, cx| {
                view.status = None;
                cx.notify();
            },
        );
    }

    pub(super) fn open_kanban_card_drawer(
        &mut self,
        slot: usize,
        board_path: PathBuf,
        card_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.flush_kanban_drawer(slot, cx) {
            return;
        }
        let card_path = Vault::kanban_card_path(&board_path, &card_id);
        let Some(entry) = self
            .vault
            .as_ref()
            .and_then(|v| v.entries.get(&card_path))
        else {
            return;
        };
        let loaded_source = entry.text.clone();
        let card = KanbanCard::parse(&loaded_source, &card_id).unwrap_or_else(|_| KanbanCard {
            meta: KanbanCardMeta {
                id: card_id.clone(),
                title: entry.title.clone(),
                ..Default::default()
            },
            body: loaded_source.clone(),
        });

        let title_input = cx.new(|cx| {
            let mut field = TextInput::new(window, cx).placeholder("Card title", window, cx);
            field.set_text(&card.meta.title, window, cx);
            field
        });
        let body_input = cx.new(|cx| {
            let mut field = TextInput::new(window, cx)
                .multi_line(6, 14, window, cx)
                .placeholder("Description, acceptance criteria, or - [ ] checklist…", window, cx);
            field.set_text(&card.body, window, cx);
            field
        });
        let due_input = cx.new(|cx| {
            let mut field = TextInput::new(window, cx).placeholder("YYYY-MM-DD", window, cx);
            if let Some(due) = &card.meta.due {
                field.set_text(due, window, cx);
            }
            field
        });
        let estimate_input = cx.new(|cx| {
            let mut field = TextInput::new(window, cx).placeholder("Points", window, cx);
            if let Some(est) = card.meta.estimate {
                field.set_text(est.to_string(), window, cx);
            }
            field
        });
        let link_query =
            cx.new(|cx| TextInput::new(window, cx).placeholder("Search vault items…", window, cx));

        let mut subs = Vec::new();
        for field in [&title_input, &body_input, &due_input, &estimate_input] {
            subs.push(cx.subscribe_in(
                field,
                window,
                move |view, _, event: &InputEvent, _, cx| match event {
                    InputEvent::Changed => {
                        if let Some(d) = view.native_kanban[slot].drawer.as_mut() {
                            d.dirty = true;
                        }
                        cx.notify();
                    }
                    InputEvent::Submit => {
                        let _ = view.flush_kanban_drawer(slot, cx);
                        cx.notify();
                    }
                    InputEvent::Blur => {
                        let _ = view.flush_kanban_drawer(slot, cx);
                        cx.notify();
                    }
                    _ => {}
                },
            ));
        }
        subs.push(cx.subscribe_in(
            &link_query,
            window,
            move |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Changed) {
                    cx.notify();
                }
            },
        ));

        let editing_body = card.body.trim().is_empty();
        self.native_kanban[slot].board_path = Some(board_path);
        self.native_kanban[slot].drawer = Some(CardDrawerState {
            card_path,
            card_id,
            title_input,
            body_input,
            due_input,
            estimate_input,
            editing_body,
            link_picker_open: false,
            link_query,
            loaded_source,
            dirty: false,
            _subs: subs,
        });
        cx.notify();
    }

    pub(super) fn close_kanban_drawer(
        &mut self,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.flush_kanban_drawer(slot, cx) {
            self.native_kanban[slot].drawer = None;
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    pub(super) fn mutate_drawer_card(
        &mut self,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
        op: impl FnOnce(&mut KanbanCard) + 'static,
    ) {
        if !self.flush_kanban_drawer(slot, cx) {
            return;
        }
        let Some(board_path) = self.native_kanban[slot].board_path.clone() else {
            return;
        };
        let Some(drawer) = self.native_kanban[slot].drawer.as_ref() else {
            return;
        };
        let card_path = drawer.card_path.clone();
        let card_id = drawer.card_id.clone();
        let sync_path = card_path.clone();
        self.mutate_board(
            window,
            cx,
            move |vault| {
                let text = vault
                    .entries
                    .get(&card_path)
                    .ok_or_else(|| anyhow::anyhow!("The kanban card is missing"))?
                    .text
                    .clone();
                let mut card = KanbanCard::parse(&text, &card_id)?;
                op(&mut card);
                vault.update_kanban_card(&board_path, &card_path, card)
            },
            move |view, (), window, cx| {
                let next_source = view
                    .vault
                    .as_ref()
                    .and_then(|v| v.entries.get(&sync_path))
                    .map(|e| e.text.clone());
                if let (Some(src), Some(d)) = (next_source, view.native_kanban[slot].drawer.as_mut())
                {
                    let parsed = KanbanCard::parse(&src, &d.card_id).ok();
                    d.loaded_source = src;
                    d.dirty = false;
                    if let Some(card) = parsed {
                        d.body_input.update(cx, |input, cx| {
                            if input.text() != card.body {
                                input.set_text(&card.body, window, cx);
                            }
                        });
                    }
                }
                cx.notify();
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn track_native_card_drag(
        &mut self,
        slot: usize,
        board_path: &Path,
        layout: &NativeLayout,
        phase: DragPhase,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(drag) = self
            .native_kanban_drag
            .as_mut()
            .filter(|d| d.slot == slot && d.board_path == board_path)
        else {
            return false;
        };
        let moved = (position.x - drag.start.x)
            .abs()
            .max((position.y - drag.start.y).abs())
            >= px(5.);
        drag.moving |= moved;
        drag.position = position;
        if phase == DragPhase::Moved {
            if drag.moving {
                cx.notify();
            }
            return true;
        }
        let drag = self.native_kanban_drag.take().unwrap();
        cx.notify();
        if phase != DragPhase::Ended {
            return true;
        }
        if !drag.moving {
            return false;
        }
        let view = self.native_kanban[slot].scroll.bounds();
        if trash_bounds(view).contains(&position) {
            let bp = drag.board_path.clone();
            let cid = drag.card_id.clone();
            self.mutate_board(
                window,
                cx,
                move |vault| vault.delete_kanban_card(&bp, &cid),
                move |view, (), _, cx| {
                    if view.native_kanban[slot]
                        .drawer
                        .as_ref()
                        .is_some_and(|d| d.card_id == drag.card_id)
                    {
                        view.native_kanban[slot].drawer = None;
                    }
                    view.set_notice("Card removed", cx);
                    cx.notify();
                },
            );
            return true;
        }
        if let Some(spot) = layout.destination(&drag, view) {
            let unfiltered_manual = self.native_kanban[slot].sort == CardSort::Manual
                && self.native_kanban[slot].filter(cx).is_empty();
            let to_column = spot.column.to_owned();
            let index = unfiltered_manual.then_some(spot.index);
            if drag.from_column != to_column || index.is_some_and(|i| i != drag.from_index) {
                let bp = drag.board_path.clone();
                let cid = drag.card_id.clone();
                let dest = to_column.clone();
                self.mutate_board(
                    window,
                    cx,
                    move |vault| vault.move_kanban_card(&bp, &cid, &dest, index),
                    |view, (), _, cx| {
                        view.status = None;
                        cx.notify();
                    },
                );
            }
        }
        true
    }

    fn drop_vault_item_on_kanban_column(
        &mut self,
        board_path: PathBuf,
        column_id: String,
        drag: &VaultItemDrag,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match drag.kind {
            VaultDragKind::WikiFolder => {
                let folder = drag.path.clone();
                let title = drag.title.clone();
                self.mutate_board(
                    window,
                    cx,
                    move |vault| {
                        vault.create_kanban_card_from_wiki_category(&board_path, &column_id, &folder)
                    },
                    move |view, _, _, cx| {
                        view.set_notice(format!("Imported {title} as checklist card"), cx);
                    },
                );
            }
            VaultDragKind::Document | VaultDragKind::Moodboard | VaultDragKind::Kanban => {
                if drag.kind == VaultDragKind::Kanban && drag.path == board_path {
                    return;
                }
                let target = drag.path.clone();
                let title = drag.title.clone();
                let card_title = title.clone();
                self.mutate_board(
                    window,
                    cx,
                    move |vault| {
                        let board_dir = board_path
                            .parent()
                            .unwrap_or_else(|| Path::new(""));
                        let rel = portable_path(&relative_path(
                            &board_dir
                                .join(crate::kanban::KANBAN_CARDS_DIR)
                                .join("card.md"),
                            &target,
                        ))
                        .into_owned();
                        let card = KanbanCard {
                            meta: KanbanCardMeta {
                                title: card_title,
                                column: column_id.clone(),
                                links: vec![rel],
                                ..Default::default()
                            },
                            body: String::new(),
                        };
                        vault.create_kanban_card(&board_path, &column_id, card)
                    },
                    move |view, _, _, cx| {
                        view.set_notice(format!("Added card for {title}"), cx);
                    },
                );
            }
        }
    }

    pub(super) fn render_native_kanban(
        &self,
        slot: usize,
        board_path: &Path,
        vault: &Vault,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = &cx.theme().colors;
        let Some((board, _)) = vault.kanbans.get(board_path) else {
            return div()
                .p_6()
                .text_color(colors.fg_muted)
                .child("Kanban board not found.")
                .into_any_element();
        };

        let state = &self.native_kanban[slot];
        let cards = vault.kanban_cards(board_path);
        let filter = state.filter(cx);
        let total_cards = board.total_cards();
        let filtered_cards = board.filter_cards(&cards, &filter).len();

        let body = match state.view_mode {
            KanbanViewMode::Board => {
                self.native_kanban_board(slot, board_path, board, &cards, &filter, vault, cx)
            }
            KanbanViewMode::List => {
                self.native_kanban_list(slot, board_path, board, &cards, &filter, vault, cx)
            }
        };

        let drawer = state
            .drawer
            .as_ref()
            .filter(|d| vault.entries.contains_key(&d.card_path))
            .map(|d| self.native_kanban_drawer(slot, board_path, board, d, vault, cx));

        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(self.native_kanban_toolbar(
                slot,
                board_path,
                board,
                total_cards,
                filtered_cards,
                !filter.is_empty(),
                cx,
            ))
            .when(state.filter_open, |col| {
                col.child(self.native_kanban_filter_bar(slot, board, cx))
            })
            .when(state.manage_taxonomy, |col| {
                col.child(self.native_kanban_taxonomy(slot, board_path, board, cx))
            })
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(body),
            )
            .when_some(drawer, |root, sheet| {
                let scrim = cx.theme().colors.bg.opacity(0.52);
                root.child(
                    div()
                        .id(("kanban-card-backdrop", slot))
                        .absolute()
                        .inset_0()
                        .occlude()
                        .bg(scrim)
                        .flex()
                        .items_center()
                        .justify_center()
                        .p_6()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |view, _, window, cx| {
                                view.close_kanban_drawer(slot, window, cx);
                            }),
                        )
                        .child(
                            div()
                                .w(px(640.))
                                .max_w(relative(0.92))
                                .max_h(relative(0.88))
                                .flex()
                                .flex_col()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .child(Cutout::floating(("kanban-card-cutout", slot), sheet)),
                        ),
                )
            })
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn native_kanban_toolbar(
        &self,
        slot: usize,
        _board_path: &Path,
        _board: &KanbanBoard,
        total_cards: usize,
        filtered_cards: usize,
        has_filter: bool,
        cx: &Context<Self>,
    ) -> Div {
        let colors = &cx.theme().colors;
        let state = &self.native_kanban[slot];
        let active_filters = state.active_filter_count();
        let filter_label = if active_filters > 0 {
            format!("Filter ({active_filters})")
        } else {
            "Filter".to_owned()
        };
        let count_label = if has_filter {
            format!("{filtered_cards}/{total_cards}")
        } else if total_cards == 1 {
            "1 card".to_owned()
        } else {
            format!("{total_cards} cards")
        };
        let cur_sort = state.sort;
        let manage_tax = state.manage_taxonomy;

        row()
            .debug_selector(|| "native-kanban-toolbar".into())
            .items_center()
            .gap_2()
            .px_4()
            .py_2()
            .border_b_1()
            .border_color(colors.border)
            .child(
                row()
                    .gap_0p5()
                    .p_0p5()
                    .rounded(corner_radius(cx))
                    .bg(colors.surface)
                    .child(
                        div().debug_selector(|| "kanban-mode-board".into()).child(
                            Button::new("kanban-mode-board-btn", "Board")
                                .icon(IconName::Columns2)
                                .size(ControlSize::Sm)
                                .variant(if state.view_mode == KanbanViewMode::Board {
                                    ButtonVariant::Subtle
                                } else {
                                    ButtonVariant::Ghost
                                })
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.native_kanban[slot].view_mode = KanbanViewMode::Board;
                                    cx.notify();
                                })),
                        ),
                    )
                    .child(
                        div().debug_selector(|| "kanban-mode-list".into()).child(
                            Button::new("kanban-mode-list-btn", "List")
                                .icon(IconName::List)
                                .size(ControlSize::Sm)
                                .variant(if state.view_mode == KanbanViewMode::List {
                                    ButtonVariant::Subtle
                                } else {
                                    ButtonVariant::Ghost
                                })
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.native_kanban[slot].view_mode = KanbanViewMode::List;
                                    cx.notify();
                                })),
                        ),
                    ),
            )
            .when_some(state.search.as_ref(), |bar, search| {
                bar.child(
                    div()
                        .debug_selector(|| "kanban-search".into())
                        .w(px(200.))
                        .min_w(px(120.))
                        .child(Field::new(search).compact().clearable()),
                )
            })
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.fg_muted)
                    .child(count_label),
            )
            .child(div().flex_1())
            .child(
                Button::new("kanban-filter-toggle", filter_label)
                    .icon(IconName::Search)
                    .size(ControlSize::Sm)
                    .variant(if state.filter_open || active_filters > 0 {
                        ButtonVariant::Subtle
                    } else {
                        ButtonVariant::Ghost
                    })
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.native_kanban[slot].filter_open = !view.native_kanban[slot].filter_open;
                        cx.notify();
                    })),
            )
            .child(
                IconButton::new("kanban-board-menu", IconName::Ellipsis)
                    .size(ControlSize::Sm)
                    .tooltip("Board options")
                    .on_click(cx.listener(move |view, ev: &ClickEvent, window, cx| {
                        let mut actions: Vec<Action> = CardSort::ALL
                            .into_iter()
                            .map(|sort| {
                                let label = if cur_sort == sort {
                                    format!("✓ Sort: {}", sort.label())
                                } else {
                                    format!("Sort: {}", sort.label())
                                };
                                Action::new(label, IconName::List, move |v, _, cx| {
                                    v.native_kanban[slot].sort = sort;
                                    cx.notify();
                                })
                            })
                            .collect();
                        actions.push(Action::new(
                            if manage_tax {
                                "Hide labels & milestones"
                            } else {
                                "Manage labels & milestones"
                            },
                            IconName::Tag,
                            move |v, _, cx| {
                                v.native_kanban[slot].manage_taxonomy =
                                    !v.native_kanban[slot].manage_taxonomy;
                                cx.notify();
                            },
                        ));
                        if has_filter {
                            actions.push(Action::new("Clear filters", IconName::X, move |v, w, cx| {
                                v.native_kanban[slot].clear_filters(w, cx);
                                cx.notify();
                            }));
                        }
                        view.open_actions_at(ev.position(), window, actions, cx);
                    })),
            )
    }

    pub(super) fn native_kanban_filter_bar(
        &self,
        slot: usize,
        board: &KanbanBoard,
        cx: &Context<Self>,
    ) -> Div {
        let colors = &cx.theme().colors;
        let state = &self.native_kanban[slot];
        let has_any = state.active_filter_count() > 0;
        row()
            .flex_wrap()
            .items_center()
            .gap_3()
            .px_4()
            .py_2()
            .bg(colors.surface.opacity(0.6))
            .border_b_1()
            .border_color(colors.border)
            .child(
                row()
                    .flex_wrap()
                    .gap_1()
                    .items_center()
                    .child(small_label("Priority", colors.fg_muted))
                    .children(CardPriority::ALL.into_iter().map(|prio| {
                        let active = state.filter_priority == Some(prio);
                        Button::new(format!("flt-prio-{}", prio.label()), prio.label())
                            .size(ControlSize::Sm)
                            .variant(if active {
                                ButtonVariant::Subtle
                            } else {
                                ButtonVariant::Ghost
                            })
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.native_kanban[slot].filter_priority =
                                    if active { None } else { Some(prio) };
                                cx.notify();
                            }))
                    })),
            )
            .child(
                row()
                    .flex_wrap()
                    .gap_1()
                    .items_center()
                    .child(small_label("Type", colors.fg_muted))
                    .children(CardKind::ALL.into_iter().map(|kind| {
                        let active = state.filter_kind == Some(kind);
                        Button::new(format!("flt-kind-{}", kind.label()), kind.label())
                            .size(ControlSize::Sm)
                            .variant(if active {
                                ButtonVariant::Subtle
                            } else {
                                ButtonVariant::Ghost
                            })
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.native_kanban[slot].filter_kind =
                                    if active { None } else { Some(kind) };
                                cx.notify();
                            }))
                    })),
            )
            .when(!board.labels.is_empty(), |bar| {
                bar.child(
                    row()
                        .flex_wrap()
                        .gap_1()
                        .items_center()
                        .child(small_label("Label", colors.fg_muted))
                        .children(board.labels.iter().map(|label| {
                            let active = state.filter_label.as_deref() == Some(label.id.as_str());
                            let lid = label.id.clone();
                            Button::new(format!("flt-lbl-{}", label.id), label.name.clone())
                                .size(ControlSize::Sm)
                                .variant(if active {
                                    ButtonVariant::Subtle
                                } else {
                                    ButtonVariant::Ghost
                                })
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.native_kanban[slot].filter_label =
                                        if active { None } else { Some(lid.clone()) };
                                    cx.notify();
                                }))
                        })),
                )
            })
            .when(!board.milestones.is_empty(), |bar| {
                bar.child(
                    row()
                        .flex_wrap()
                        .gap_1()
                        .items_center()
                        .child(small_label("Milestone", colors.fg_muted))
                        .children(board.milestones.iter().map(|ms| {
                            let active = state.filter_milestone.as_deref() == Some(ms.id.as_str());
                            let mid = ms.id.clone();
                            Button::new(format!("flt-ms-{}", ms.id), ms.name.clone())
                                .size(ControlSize::Sm)
                                .variant(if active {
                                    ButtonVariant::Subtle
                                } else {
                                    ButtonVariant::Ghost
                                })
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.native_kanban[slot].filter_milestone =
                                        if active { None } else { Some(mid.clone()) };
                                    cx.notify();
                                }))
                        })),
                )
            })
            .when(has_any, |bar| {
                bar.child(
                    Button::new("flt-clear", "Clear")
                        .icon(IconName::X)
                        .size(ControlSize::Sm)
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.native_kanban[slot].clear_filters(window, cx);
                            cx.notify();
                        })),
                )
            })
    }

    pub(super) fn native_kanban_taxonomy(
        &self,
        slot: usize,
        board_path: &Path,
        board: &KanbanBoard,
        cx: &Context<Self>,
    ) -> Div {
        let colors = &cx.theme().colors;
        let state = &self.native_kanban[slot];
        let bp_rm_label = board_path.to_owned();
        let bp_rm_ms = board_path.to_owned();
        let edit_label = state
            .quick_edit
            .as_ref()
            .filter(|e| e.target == QuickEditTarget::NewLabel);
        let edit_ms = state
            .quick_edit
            .as_ref()
            .filter(|e| e.target == QuickEditTarget::NewMilestone);

        column()
            .debug_selector(|| "kanban-taxonomy-panel".into())
            .gap_2()
            .px_4()
            .py_2p5()
            .bg(colors.surface)
            .border_b_1()
            .border_color(colors.border)
            .child(
                row()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(small_label("Labels", colors.fg_muted))
                    .children(board.labels.iter().map(|label| {
                        let tint = colors.hue(label_hue_index(&label.color), "kanban-label");
                        let lid = label.id.clone();
                        let bp = bp_rm_label.clone();
                        row()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .py_0p5()
                            .rounded_full()
                            .bg(tint.opacity(0.18))
                            .text_size(px(12.))
                            .child(div().size(px(7.)).rounded_full().bg(tint))
                            .child(label.name.clone())
                            .child(
                                IconButton::new(format!("rm-label-{}", label.id), IconName::X)
                                    .size(ControlSize::Sm)
                                    .tooltip("Remove label")
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        let id = lid.clone();
                                        if view.native_kanban[slot].filter_label.as_deref()
                                            == Some(id.as_str())
                                        {
                                            view.native_kanban[slot].filter_label = None;
                                        }
                                        view.mutate_kanban_board(
                                            slot,
                                            bp.clone(),
                                            window,
                                            cx,
                                            move |b| {
                                                b.remove_label(&id);
                                                Ok(())
                                            },
                                        );
                                    })),
                            )
                    }))
                    .when_some(edit_label, |r, edit| {
                        r.child(
                            row()
                                .flex_wrap()
                                .gap_1()
                                .items_center()
                                .child(div().w(px(130.)).child(Field::new(&edit.input).compact()))
                                .children(HUE_NAMES.iter().enumerate().map(|(i, name)| {
                                    let hue = colors.hue(i, "kanban-label-pick");
                                    let selected = edit.label_color == i;
                                    div()
                                        .id(format!("label-hue-{i}"))
                                        .cursor_pointer()
                                        .tooltip(contwr::overlays::Tooltip::text(*name))
                                        .child(
                                            ColorSwatch::new(format!("label-swatch-{i}"), hue)
                                                .size(ControlSize::Sm)
                                                .selected(selected),
                                        )
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            if let Some(e) =
                                                view.native_kanban[slot].quick_edit.as_mut()
                                            {
                                                e.label_color = i;
                                            }
                                            cx.notify();
                                        }))
                                }))
                                .child(
                                    Button::new("save-new-label", "Add")
                                        .size(ControlSize::Sm)
                                        .variant(ButtonVariant::Primary)
                                        .on_click(cx.listener(move |view, _, window, cx| {
                                            view.submit_native_quick_edit(slot, window, cx);
                                        })),
                                ),
                        )
                    })
                    .when(edit_label.is_none(), |r| {
                        r.child(
                            Button::new("add-kanban-label", "Add label")
                                .icon(IconName::Plus)
                                .size(ControlSize::Sm)
                                .variant(ButtonVariant::Ghost)
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.begin_native_quick_edit(
                                        slot,
                                        QuickEditTarget::NewLabel,
                                        "",
                                        "Label name",
                                        window,
                                        cx,
                                    );
                                })),
                        )
                    }),
            )
            .child(
                row()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(small_label("Milestones", colors.fg_muted))
                    .children(board.milestones.iter().map(|ms| {
                        let mid = ms.id.clone();
                        let bp = bp_rm_ms.clone();
                        let text = match &ms.due {
                            Some(d) => format!("{} · {d}", ms.name),
                            None => ms.name.clone(),
                        };
                        row()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .py_0p5()
                            .rounded(corner_radius(cx))
                            .bg(colors.bg)
                            .border_1()
                            .border_color(colors.border)
                            .text_size(px(12.))
                            .child(icon(IconName::Flag, colors.fg_muted).size(IconSize::Sm))
                            .child(text)
                            .child(
                                IconButton::new(format!("rm-ms-{}", ms.id), IconName::X)
                                    .size(ControlSize::Sm)
                                    .tooltip("Remove milestone")
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        let id = mid.clone();
                                        if view.native_kanban[slot].filter_milestone.as_deref()
                                            == Some(id.as_str())
                                        {
                                            view.native_kanban[slot].filter_milestone = None;
                                        }
                                        view.mutate_kanban_board(
                                            slot,
                                            bp.clone(),
                                            window,
                                            cx,
                                            move |b| {
                                                b.remove_milestone(&id);
                                                Ok(())
                                            },
                                        );
                                    })),
                            )
                    }))
                    .when_some(edit_ms, |r, edit| {
                        r.child(
                            row()
                                .flex_wrap()
                                .gap_1()
                                .items_center()
                                .child(div().w(px(140.)).child(Field::new(&edit.input).compact()))
                                .when_some(edit.extra_input.as_ref(), |r, extra| {
                                    r.child(div().w(px(130.)).child(Field::new(extra).compact()))
                                })
                                .child(
                                    Button::new("save-new-ms", "Add")
                                        .size(ControlSize::Sm)
                                        .variant(ButtonVariant::Primary)
                                        .on_click(cx.listener(move |view, _, window, cx| {
                                            view.submit_native_quick_edit(slot, window, cx);
                                        })),
                                ),
                        )
                    })
                    .when(edit_ms.is_none(), |r| {
                        r.child(
                            Button::new("add-kanban-ms", "Add milestone")
                                .icon(IconName::Plus)
                                .size(ControlSize::Sm)
                                .variant(ButtonVariant::Ghost)
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.begin_native_quick_edit(
                                        slot,
                                        QuickEditTarget::NewMilestone,
                                        "",
                                        "Milestone name",
                                        window,
                                        cx,
                                    );
                                })),
                        )
                    }),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn native_kanban_board(
        &self,
        slot: usize,
        board_path: &Path,
        board: &KanbanBoard,
        cards: &BTreeMap<String, KanbanCard>,
        filter: &CardFilter,
        vault: &Vault,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = &cx.theme().colors;
        let state = &self.native_kanban[slot];
        let scroll = &state.scroll;
        let layout = Rc::new(RefCell::new(NativeLayout::default()));

        let col_count = board.columns.len();
        let columns: Vec<AnyElement> = board
            .columns
            .iter()
            .enumerate()
            .map(|(col_idx, col)| {
                self.native_kanban_column(
                    slot, board_path, board, col_idx, col_count, col, cards, filter, vault,
                    &layout, cx,
                )
            })
            .collect();

        let add_column: AnyElement = if let Some(edit) = state
            .quick_edit
            .as_ref()
            .filter(|e| e.target == QuickEditTarget::NewColumn)
        {
            div()
                .w(px(264.))
                .flex_none()
                .p_2()
                .rounded(corner_radius(cx) * 1.25)
                .bg(colors.surface)
                .capture_key_down(cx.listener(move |view, ev: &gpui::KeyDownEvent, window, cx| {
                    if ev.keystroke.key == "escape" {
                        cx.stop_propagation();
                        view.cancel_native_quick_edit(slot, window, cx);
                    }
                }))
                .child(Field::new(&edit.input).compact())
                .into_any_element()
        } else {
            row()
                .id("kanban-add-column")
                .debug_selector(|| "kanban-add-column".into())
                .flex_none()
                .gap_2()
                .px_3()
                .py_2p5()
                .rounded(corner_radius(cx) * 1.25)
                .cursor_pointer()
                .text_color(colors.fg_muted)
                .hover(|s| s.bg(colors.hover).text_color(colors.fg))
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.begin_native_quick_edit(
                        slot,
                        QuickEditTarget::NewColumn,
                        "",
                        "Column title…",
                        window,
                        cx,
                    );
                }))
                .child(icon(IconName::Plus, colors.fg_muted))
                .child("Add column")
                .into_any_element()
        };

        let dragging = self
            .native_kanban_drag
            .as_ref()
            .filter(|d| d.slot == slot && d.board_path == board_path && d.moving);

        let event_layer = {
            let ws = cx.weak_entity();
            let bp = board_path.to_owned();
            let l = layout.clone();
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    let (w1, b1, l1) = (ws.clone(), bp.clone(), l.clone());
                    window.on_mouse_event(move |ev: &MouseMoveEvent, phase, win, cx| {
                        if phase != DispatchPhase::Capture {
                            return;
                        }
                        let _ = w1.update(cx, |view, cx| {
                            let phase = if ev.pressed_button == Some(MouseButton::Left) {
                                DragPhase::Moved
                            } else {
                                DragPhase::Cancelled
                            };
                            view.track_native_card_drag(
                                slot,
                                &b1,
                                &l1.borrow(),
                                phase,
                                ev.position,
                                win,
                                cx,
                            );
                        });
                    });
                    let (w2, b2, l2) = (ws.clone(), bp.clone(), l.clone());
                    window.on_mouse_event(move |ev: &MouseUpEvent, phase, win, cx| {
                        if phase != DispatchPhase::Capture || ev.button != MouseButton::Left {
                            return;
                        }
                        let _ = w2.update(cx, |view, cx| {
                            if view.track_native_card_drag(
                                slot,
                                &b2,
                                &l2.borrow(),
                                DragPhase::Ended,
                                ev.position,
                                win,
                                cx,
                            ) {
                                cx.stop_propagation();
                            }
                        });
                    });
                },
            )
            .absolute()
            .inset_0()
        };

        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(
                div()
                    .id(("native-kanban-board", slot))
                    .debug_selector(|| "native-kanban-board".into())
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .w_full()
                    .items_start()
                    .gap_3()
                    .p_4()
                    .overflow_x_scroll()
                    .track_scroll(scroll)
                    .children(columns)
                    .child(add_column),
            )
            .child(scroll_edges(scroll, colors.sunken).horizontal())
            .child(Scrollbar::new(
                ("native-kanban-hscroll", slot),
                scroll,
                Axis::Horizontal,
            ))
            .child(event_layer)
            .when_some(dragging, |panel, drag| {
                let view = scroll.bounds();
                let rect = drag.bounds;
                let origin = rect.origin + (drag.position - drag.start) - view.origin;
                let trash = trash_bounds(view);
                let hot = trash.contains(&drag.position);
                let pos = drag.position;
                let accent = colors.accent;
                let scroll_handle = scroll.clone();
                let ws = cx.weak_entity();
                let marker_drag = drag.clone();
                panel
                    .overflow_hidden()
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |_, _, window, _| {
                                let frame = layout.borrow();
                                if let Some(spot) = frame.destination(&marker_drag, view) {
                                    window.paint_quad(gpui::fill(spot.marker, accent));
                                }
                                let Some((target_scroll, delta)) =
                                    frame.edge_scroll(&scroll_handle, pos)
                                else {
                                    return;
                                };
                                window.on_next_frame(move |_, cx| {
                                    let _ = ws.update(cx, |view, cx| {
                                        if view
                                            .native_kanban_drag
                                            .as_ref()
                                            .is_some_and(|d| d.moving && d.position == pos)
                                        {
                                            let mut offset = target_scroll.offset();
                                            let max = target_scroll.max_offset();
                                            offset.x = (offset.x + delta.x).clamp(-max.x, px(0.));
                                            offset.y = (offset.y + delta.y).clamp(-max.y, px(0.));
                                            if offset != target_scroll.offset() {
                                                target_scroll.set_offset(offset);
                                                cx.notify();
                                            }
                                        }
                                    });
                                });
                            },
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(origin.x)
                            .top(origin.y)
                            .w(rect.size.width)
                            .px_3()
                            .py_2()
                            .rounded(corner_radius(cx))
                            .bg(colors.surface)
                            .border_1()
                            .border_color(colors.accent)
                            .shadow(cx.theme().elevation(Elevation::Floating))
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(drag.title.clone()),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(trash.left() - view.left())
                            .top(trash.top() - view.top())
                            .debug_selector(|| "native-kanban-trash".into())
                            .size(trash.size.width)
                            .rounded(corner_radius(cx) * 1.5)
                            .bg(if hot { colors.danger } else { colors.surface })
                            .shadow(cx.theme().elevation(Elevation::Floating))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(
                                IconName::Trash,
                                if hot { colors.surface } else { colors.danger },
                            )),
                    )
            })
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn native_kanban_column(
        &self,
        slot: usize,
        board_path: &Path,
        board: &KanbanBoard,
        col_idx: usize,
        col_count: usize,
        col: &KanbanColumn,
        cards: &BTreeMap<String, KanbanCard>,
        filter: &CardFilter,
        vault: &Vault,
        layout: &Rc<RefCell<NativeLayout>>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = &cx.theme().colors;
        let state = &self.native_kanban[slot];
        let col_id = col.id.clone();
        let drop_bp = board_path.to_owned();
        let drop_col = col.id.clone();
        let visible_cards = board.column_cards(&col.id, cards, filter, state.sort);

        if col.collapsed {
            let toggle_bp = board_path.to_owned();
            let toggle_id = col.id.clone();
            return column()
                .id(SharedString::from(format!("native-col-collapsed-{}", col.id)))
                .debug_selector(move || format!("native-kanban-col/{col_id}"))
                .flex_none()
                .w(px(44.))
                .min_h(px(160.))
                .p_2()
                .gap_2()
                .items_center()
                .rounded(corner_radius(cx) * 1.25)
                .bg(colors.fg.opacity(0.045))
                .cursor_pointer()
                .hover(|s| s.bg(colors.hover))
                .drag_over::<VaultItemDrag>(|s, _, _, cx| {
                    s.border_2().border_color(cx.theme().colors.accent)
                })
                .on_drop(cx.listener(move |view, drag: &VaultItemDrag, window, cx| {
                    view.drop_vault_item_on_kanban_column(
                        drop_bp.clone(),
                        drop_col.clone(),
                        drag,
                        window,
                        cx,
                    );
                }))
                .on_click(cx.listener(move |view, _, window, cx| {
                    let id = toggle_id.clone();
                    view.mutate_kanban_board(slot, toggle_bp.clone(), window, cx, move |b| {
                        b.toggle_column_collapsed(&id)?;
                        Ok(())
                    });
                }))
                .child(icon(IconName::ChevronRight, colors.fg_muted))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.fg_muted)
                        .child(col.cards.len().to_string()),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .truncate()
                        .max_w(px(36.))
                        .child(col.title.clone()),
                )
                .into_any_element();
        }

        let wip_color = if col.wip_limit > 0 && col.cards.len() > col.wip_limit {
            colors.danger
        } else if col.wip_limit > 0 && col.cards.len() == col.wip_limit {
            colors.warning
        } else {
            colors.fg_muted
        };
        let wip_text = if col.wip_limit > 0 {
            format!("{}/{}", col.cards.len(), col.wip_limit)
        } else {
            format!("{}", col.cards.len())
        };

        let renaming = state
            .quick_edit
            .as_ref()
            .filter(|e| e.target == QuickEditTarget::RenameColumn(col.id.clone()));
        let editing_wip = state
            .quick_edit
            .as_ref()
            .filter(|e| e.target == QuickEditTarget::ColumnWip(col.id.clone()));
        let adding_card = state
            .quick_edit
            .as_ref()
            .filter(|e| e.target == QuickEditTarget::NewCard(col.id.clone()));

        let menu_bp = board_path.to_owned();
        let menu_col_id = col.id.clone();
        let menu_col_title = col.title.clone();
        let menu_wip = col.wip_limit;
        let menu_col_empty = col.cards.is_empty();
        let fallback_col = board
            .columns
            .iter()
            .find(|c| c.id != col.id)
            .map(|c| c.id.clone());
        let has_wiki_folders = !vault.wiki_folders.is_empty();

        let header: AnyElement = if let Some(edit) = renaming {
            div()
                .capture_key_down(cx.listener(move |view, ev: &gpui::KeyDownEvent, window, cx| {
                    if ev.keystroke.key == "escape" {
                        cx.stop_propagation();
                        view.cancel_native_quick_edit(slot, window, cx);
                    }
                }))
                .child(Field::new(&edit.input).compact())
                .into_any_element()
        } else {
            let collapse_bp = board_path.to_owned();
            let collapse_id = col.id.clone();
            let rename_id = col.id.clone();
            let rename_title = col.title.clone();
            let wip_selector = col.id.clone();
            row()
                .items_center()
                .gap_1()
                .child(
                    IconButton::new(format!("col-collapse-{}", col.id), IconName::ChevronDown)
                        .size(ControlSize::Sm)
                        .tooltip("Collapse column")
                        .on_click(cx.listener(move |view, _, window, cx| {
                            let id = collapse_id.clone();
                            view.mutate_kanban_board(
                                slot,
                                collapse_bp.clone(),
                                window,
                                cx,
                                move |b| {
                                    b.toggle_column_collapsed(&id)?;
                                    Ok(())
                                },
                            );
                        })),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("col-title-{}", col.id)))
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(14.))
                        .cursor_pointer()
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.begin_native_quick_edit(
                                slot,
                                QuickEditTarget::RenameColumn(rename_id.clone()),
                                &rename_title,
                                "Column title",
                                window,
                                cx,
                            );
                        }))
                        .child(col.title.clone()),
                )
                .child(
                    div()
                        .debug_selector(move || format!("kanban-wip/{wip_selector}"))
                        .px_1p5()
                        .py_0p5()
                        .rounded(corner_radius(cx))
                        .bg(colors.surface)
                        .text_size(px(11.))
                        .text_color(wip_color)
                        .child(wip_text),
                )
                .child(
                    IconButton::new(format!("col-menu-{}", col.id), IconName::Ellipsis)
                        .size(ControlSize::Sm)
                        .tooltip("Column actions")
                        .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                            let mut actions = Vec::new();
                            let r_id = menu_col_id.clone();
                            let r_title = menu_col_title.clone();
                            actions.push(Action::new(
                                "Rename column",
                                IconName::Pencil,
                                move |v, w, cx| {
                                    v.begin_native_quick_edit(
                                        slot,
                                        QuickEditTarget::RenameColumn(r_id.clone()),
                                        &r_title,
                                        "Column title",
                                        w,
                                        cx,
                                    );
                                },
                            ));
                            let w_id = menu_col_id.clone();
                            let w_val = menu_wip.to_string();
                            actions.push(Action::new(
                                "Set WIP limit",
                                IconName::Target,
                                move |v, w, cx| {
                                    v.begin_native_quick_edit(
                                        slot,
                                        QuickEditTarget::ColumnWip(w_id.clone()),
                                        &w_val,
                                        "0 = unlimited",
                                        w,
                                        cx,
                                    );
                                },
                            ));
                            if col_idx > 0 {
                                let bp = menu_bp.clone();
                                let id = menu_col_id.clone();
                                actions.push(Action::new(
                                    "Move left",
                                    IconName::ArrowLeft,
                                    move |v, w, cx| {
                                        let id = id.clone();
                                        v.mutate_kanban_board(slot, bp.clone(), w, cx, move |b| {
                                            b.reorder_column(&id, col_idx - 1)
                                        });
                                    },
                                ));
                            }
                            if col_idx + 1 < col_count {
                                let bp = menu_bp.clone();
                                let id = menu_col_id.clone();
                                actions.push(Action::new(
                                    "Move right",
                                    IconName::ArrowRight,
                                    move |v, w, cx| {
                                        let id = id.clone();
                                        v.mutate_kanban_board(slot, bp.clone(), w, cx, move |b| {
                                            b.reorder_column(&id, col_idx + 1)
                                        });
                                    },
                                ));
                            }
                            if has_wiki_folders {
                                let id = menu_col_id.clone();
                                actions.push(Action::new(
                                    "Import wiki category…",
                                    IconName::Globe,
                                    move |v, _, cx| {
                                        v.native_kanban[slot].category_import_column =
                                            Some(id.clone());
                                        cx.notify();
                                    },
                                ));
                            }
                            if menu_col_empty || fallback_col.is_some() {
                                let bp = menu_bp.clone();
                                let id = menu_col_id.clone();
                                let dest = (!menu_col_empty).then(|| fallback_col.clone()).flatten();
                                actions.push(Action::new(
                                    "Delete column",
                                    IconName::Trash,
                                    move |v, w, cx| {
                                        let bp = bp.clone();
                                        let id = id.clone();
                                        let dest = dest.clone();
                                        v.mutate_board(
                                            w,
                                            cx,
                                            move |vault| {
                                                vault.delete_kanban_column(
                                                    &bp,
                                                    &id,
                                                    dest.as_deref(),
                                                )
                                            },
                                            |v, (), _, cx| {
                                                v.set_notice("Column deleted", cx);
                                            },
                                        );
                                    },
                                ));
                            }
                            view.open_actions_at(event.position(), window, actions, cx);
                        })),
                )
                .into_any_element()
        };

        let import_picker = (state.category_import_column.as_deref() == Some(col.id.as_str()))
            .then(|| {
                let folders: Vec<PathBuf> = vault.wiki_folders.iter().cloned().collect();
                column()
                    .gap_1()
                    .p_2()
                    .rounded(corner_radius(cx))
                    .bg(colors.surface)
                    .border_1()
                    .border_color(colors.border)
                    .child(
                        row()
                            .justify_between()
                            .items_center()
                            .child(small_label("Import wiki category", colors.fg_muted))
                            .child(
                                IconButton::new("close-cat-import", IconName::X)
                                    .size(ControlSize::Sm)
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.native_kanban[slot].category_import_column = None;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .children(folders.into_iter().map(|folder| {
                        let count = vault
                            .entries
                            .iter()
                            .filter(|(p, e)| e.kind == Kind::Wiki && p.starts_with(&folder))
                            .count();
                        let name = display_name(&folder);
                        let bp = board_path.to_owned();
                        let cid = col.id.clone();
                        let label = format!("{name} ({count})");
                        Button::new(format!("import-cat-{}", portable_path(&folder)), label)
                            .icon(IconName::Folder)
                            .size(ControlSize::Sm)
                            .variant(ButtonVariant::Ghost)
                            .full_width()
                            .on_click(cx.listener(move |view, _, window, cx| {
                                let bp = bp.clone();
                                let cid = cid.clone();
                                let folder = folder.clone();
                                let name = name.clone();
                                view.native_kanban[slot].category_import_column = None;
                                view.mutate_board(
                                    window,
                                    cx,
                                    move |vault| {
                                        vault.create_kanban_card_from_wiki_category(
                                            &bp, &cid, &folder,
                                        )
                                    },
                                    move |view, _, _, cx| {
                                        view.set_notice(
                                            format!("Imported {name} as checklist card"),
                                            cx,
                                        );
                                    },
                                );
                            }))
                    }))
            });

        let lane_cards: Vec<AnyElement> = visible_cards
            .iter()
            .enumerate()
            .map(|(index, card)| {
                self.native_kanban_card(
                    slot, board_path, board, &col.id, index, card, vault, layout, cx,
                )
            })
            .collect();

        let footer: AnyElement = if let Some(edit) = adding_card {
            column()
                .gap_1()
                .capture_key_down(cx.listener(move |view, ev: &gpui::KeyDownEvent, window, cx| {
                    if ev.keystroke.key == "escape" {
                        cx.stop_propagation();
                        view.cancel_native_quick_edit(slot, window, cx);
                    }
                }))
                .child(Field::new(&edit.input).compact())
                .child(
                    row()
                        .gap_1()
                        .child(
                            Button::new("submit-new-card", "Add")
                                .size(ControlSize::Sm)
                                .variant(ButtonVariant::Primary)
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.submit_native_quick_edit(slot, window, cx);
                                })),
                        )
                        .child(
                            Button::new("cancel-new-card", "Cancel")
                                .size(ControlSize::Sm)
                                .variant(ButtonVariant::Ghost)
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.cancel_native_quick_edit(slot, window, cx);
                                })),
                        ),
                )
                .into_any_element()
        } else {
            let add_id = col.id.clone();
            let add_selector = col.id.clone();
            row()
                .id(SharedString::from(format!("kanban-add-card-{}", col.id)))
                .debug_selector(move || format!("kanban-add-card/{add_selector}"))
                .gap_2()
                .p_2()
                .rounded(corner_radius(cx))
                .cursor_pointer()
                .text_color(colors.fg_muted)
                .text_size(px(13.))
                .hover(|s| s.bg(colors.hover).text_color(colors.fg))
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.begin_native_quick_edit(
                        slot,
                        QuickEditTarget::NewCard(add_id.clone()),
                        "",
                        "Card title…",
                        window,
                        cx,
                    );
                }))
                .child(icon(IconName::Plus, colors.fg_muted))
                .child("Add a card")
                .into_any_element()
        };

        let lane_key = col.id.clone();
        let frame = layout.clone();

        column()
            .relative()
            .id(SharedString::from(format!("native-kanban-col-{}", col.id)))
            .debug_selector(move || format!("native-kanban-col/{col_id}"))
            .w(px(276.))
            .flex_shrink_0()
            .max_h_full()
            .min_h_0()
            .gap_2()
            .p_2p5()
            .rounded(corner_radius(cx) * 1.25)
            .bg(colors.fg.opacity(0.045))
            .drag_over::<VaultItemDrag>(|s, _, _, cx| {
                s.border_2().border_color(cx.theme().colors.accent)
            })
            .on_drop(cx.listener(move |view, drag: &VaultItemDrag, window, cx| {
                view.drop_vault_item_on_kanban_column(
                    drop_bp.clone(),
                    drop_col.clone(),
                    drag,
                    window,
                    cx,
                );
            }))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, _, _| frame.borrow_mut().lanes.push((lane_key, bounds)),
                )
                .absolute()
                .inset_0(),
            )
            .child(div().flex_none().child(header))
            .when_some(editing_wip, |c, edit| {
                c.child(
                    row()
                        .gap_1()
                        .items_center()
                        .capture_key_down(cx.listener(
                            move |view, ev: &gpui::KeyDownEvent, window, cx| {
                                if ev.keystroke.key == "escape" {
                                    cx.stop_propagation();
                                    view.cancel_native_quick_edit(slot, window, cx);
                                }
                            },
                        ))
                        .child(div().flex_1().child(Field::new(&edit.input).compact()))
                        .child(
                            Button::new("save-wip", "Save")
                                .size(ControlSize::Sm)
                                .variant(ButtonVariant::Primary)
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.submit_native_quick_edit(slot, window, cx);
                                })),
                        ),
                )
            })
            .when_some(import_picker, |c, picker| c.child(picker))
            .when(!lane_cards.is_empty(), |c| {
                c.child(NativeCardStack {
                    layout: layout.clone(),
                    id: format!("native-stack-{slot}-{}", col.id).into(),
                    cards: lane_cards,
                })
            })
            .child(div().flex_none().child(footer))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn native_kanban_card(
        &self,
        slot: usize,
        board_path: &Path,
        board: &KanbanBoard,
        column_id: &str,
        index: usize,
        card: &KanbanCard,
        vault: &Vault,
        layout: &Rc<RefCell<NativeLayout>>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = &cx.theme().colors;
        let card_path = Vault::kanban_card_path(board_path, &card.meta.id);
        let cover = vault.card_cover(&card_path);
        let checklist = card.checklist_items();
        let (done, total) = card.checklist_progress();
        let check_bp = board_path.to_owned();
        let check_cp = card_path.clone();
        let card_uid = card.meta.id.clone();
        let milestone_name = card.meta.milestone.as_deref().and_then(|mid| {
            board
                .milestones
                .iter()
                .find(|m| m.id == mid)
                .map(|m| m.name.clone())
        });
        let label_chips: Vec<(String, Hsla)> = card
            .meta
            .labels
            .iter()
            .filter_map(|lid| {
                board.labels.iter().find(|l| &l.id == lid).map(|l| {
                    (
                        l.name.clone(),
                        colors.hue(label_hue_index(&l.color), "kanban-card-label"),
                    )
                })
            })
            .collect();
        let has_meta = card.meta.priority != CardPriority::Normal
            || card.meta.kind != CardKind::Feature
            || total > 0
            || card.meta.due.is_some()
            || milestone_name.is_some()
            || !card.meta.links.is_empty()
            || card.meta.estimate.is_some();

        let dragging_this = self.native_kanban_drag.as_ref().is_some_and(|d| {
            d.slot == slot && d.board_path == board_path && d.card_id == card.meta.id && d.moving
        });

        let drag_bp = board_path.to_owned();
        let drag_id = card.meta.id.clone();
        let drag_col = column_id.to_owned();
        let drag_title = card.meta.title.clone();
        let layout_capture = layout.clone();

        let click_bp = board_path.to_owned();
        let click_id = card.meta.id.clone();
        let click_path = card_path.clone();

        let ctx_bp = board_path.to_owned();
        let ctx_id = card.meta.id.clone();
        let ctx_path = card_path.clone();
        let move_targets: Vec<(String, String)> = board
            .columns
            .iter()
            .filter(|c| c.id != column_id)
            .map(|c| (c.id.clone(), c.title.clone()))
            .collect();

        let selector = card.meta.id.clone();
        let track_id = card.meta.id.clone();
        let track_col = column_id.to_owned();
        let track_layout = layout.clone();
        let bounds_cell = Rc::new(RefCell::new(Bounds::default()));
        let bounds_for_down = bounds_cell.clone();

        column()
            .id(SharedString::from(format!("native-card-{}", card.meta.id)))
            .debug_selector(move || format!("native-kanban-card/{selector}"))
            .relative()
            .overflow_hidden()
            .rounded(corner_radius(cx))
            .bg(colors.surface)
            .shadow(paper_shadows(cx))
            .cursor_pointer()
            .when(dragging_this, |c| c.opacity(0.35))
            .hover(|s| s.bg(colors.hover))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, _, _| {
                        *bounds_cell.borrow_mut() = bounds;
                        track_layout.borrow_mut().cards.push(LayoutCard {
                            id: track_id,
                            column: track_col,
                            index,
                            bounds,
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &MouseDownEvent, _, _| {
                    let bounds = *bounds_for_down.borrow();
                    if view.native_kanban_drag.is_none()
                        && layout_capture
                            .borrow()
                            .cards
                            .iter()
                            .any(|c| c.id == drag_id)
                    {
                        view.native_kanban_drag = Some(NativeCardDrag {
                            slot,
                            board_path: drag_bp.clone(),
                            card_id: drag_id.clone(),
                            from_column: drag_col.clone(),
                            from_index: index,
                            title: drag_title.clone(),
                            bounds,
                            start: event.position,
                            position: event.position,
                            moving: false,
                        });
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    let mut actions = Vec::new();
                    let bp1 = ctx_bp.clone();
                    let id1 = ctx_id.clone();
                    actions.push(Action::new("Open details", IconName::FileText, move |v, w, cx| {
                        v.open_kanban_card_drawer(slot, bp1.clone(), id1.clone(), w, cx);
                    }));
                    let p_open = ctx_path.clone();
                    actions.push(Action::new(
                        "Open Markdown file",
                        IconName::ExternalLink,
                        move |v, w, cx| {
                            v.open_link(slot, p_open.clone(), false, w, cx);
                        },
                    ));
                    for (dest_id, dest_title) in &move_targets {
                        let bp_m = ctx_bp.clone();
                        let id_m = ctx_id.clone();
                        let d_id = dest_id.clone();
                        actions.push(Action::new(
                            format!("Move to {dest_title}"),
                            IconName::ArrowRight,
                            move |v, w, cx| {
                                let bp_m = bp_m.clone();
                                let id_m = id_m.clone();
                                let d_id = d_id.clone();
                                v.mutate_board(
                                    w,
                                    cx,
                                    move |vault| vault.move_kanban_card(&bp_m, &id_m, &d_id, None),
                                    |v, (), _, cx| {
                                        v.status = None;
                                        cx.notify();
                                    },
                                );
                            },
                        ));
                    }
                    let bp_d = ctx_bp.clone();
                    let id_d = ctx_id.clone();
                    actions.push(Action::new(
                        "Delete card",
                        IconName::Trash,
                        move |v, w, cx| {
                            let bp_d = bp_d.clone();
                            let id_d = id_d.clone();
                            let match_id = id_d.clone();
                            v.mutate_board(
                                w,
                                cx,
                                move |vault| vault.delete_kanban_card(&bp_d, &id_d),
                                move |v, (), _, cx| {
                                    if v.native_kanban[slot]
                                        .drawer
                                        .as_ref()
                                        .is_some_and(|d| d.card_id == match_id)
                                    {
                                        v.native_kanban[slot].drawer = None;
                                    }
                                    v.set_notice("Card removed", cx);
                                },
                            );
                        },
                    ));
                    view.show_context_actions(event, window, actions, cx);
                }),
            )
            .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                if event.modifiers().secondary(cx) {
                    view.open_link(slot, click_path.clone(), false, window, cx);
                } else {
                    view.open_kanban_card_drawer(
                        slot,
                        click_bp.clone(),
                        click_id.clone(),
                        window,
                        cx,
                    );
                }
            }))
            .when_some(cover, |c, image| {
                c.child(
                    img(image)
                        .w_full()
                        .h(px(112.))
                        .object_fit(ObjectFit::Cover),
                )
            })
            .child(
                column()
                    .p_2p5()
                    .gap_1p5()
                    .when(!label_chips.is_empty(), |body| {
                        body.child(row().flex_wrap().gap_1().children(label_chips.into_iter().map(
                            |(name, tint)| {
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded_full()
                                    .bg(tint.opacity(0.18))
                                    .text_size(px(10.))
                                    .text_color(tint)
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(name)
                            },
                        )))
                    })
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(card.meta.title.clone()),
                    )
                    .when(!checklist.is_empty(), |body| {
                        let collapsed = self.native_kanban[slot]
                            .collapsed_checklists
                            .contains(&card.meta.id);
                        let toggle_id = card.meta.id.clone();
                        let toggle_sel = card.meta.id.clone();
                        let toggle_icon = if collapsed {
                            IconName::ChevronRight
                        } else {
                            IconName::ChevronDown
                        };
                        body.child(
                            column()
                                .gap_1()
                                .pt_0p5()
                                .child(
                                    row()
                                        .id(SharedString::from(format!(
                                            "card-chk-toggle-{card_uid}"
                                        )))
                                        .debug_selector(move || {
                                            format!("kanban-card-checklist-toggle/{toggle_sel}")
                                        })
                                        .gap_1()
                                        .items_center()
                                        .rounded(corner_radius(cx))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(colors.hover))
                                        .tooltip(contwr::overlays::Tooltip::text(if collapsed {
                                            "Expand checklist"
                                        } else {
                                            "Collapse checklist"
                                        }))
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation();
                                        })
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            cx.stop_propagation();
                                            let set =
                                                &mut view.native_kanban[slot].collapsed_checklists;
                                            if !set.remove(&toggle_id) {
                                                set.insert(toggle_id.clone());
                                            }
                                            cx.notify();
                                        }))
                                        .child(
                                            icon(toggle_icon, colors.fg_muted).size(IconSize::Sm),
                                        )
                                        .child(div().flex_1().min_w_0().child(progress_bar(
                                            done as f32,
                                            total as f32,
                                            Some(SharedString::from(format!("{done}/{total}"))),
                                            if done == total {
                                                Tone::Success
                                            } else {
                                                Tone::Accent
                                            },
                                            cx,
                                        ))),
                                )
                                .when(!collapsed, |c| {
                                    c.children(checklist.into_iter().map(|item| {
                                        let bp = check_bp.clone();
                                        let cp = check_cp.clone();
                                        let idx = item.index;
                                        let ws = cx.weak_entity();
                                        let label = item.display_text();
                                        let chk_sel_card = card_uid.clone();
                                        div()
                                            .debug_selector(move || {
                                                format!("kanban-card-chk/{chk_sel_card}/{idx}")
                                            })
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation();
                                            })
                                            .child(
                                                Checkbox::new(
                                                    SharedString::from(format!(
                                                        "card-chk-{card_uid}-{idx}"
                                                    )),
                                                    item.checked,
                                                )
                                                .label(label)
                                                .on_change(move |_, window, cx| {
                                                    let bp = bp.clone();
                                                    let cp = cp.clone();
                                                    let _ = ws.update(cx, |view, cx| {
                                                        view.mutate_board(
                                                            window,
                                                            cx,
                                                            move |vault| {
                                                                vault.toggle_kanban_card_checkbox(
                                                                    &bp, &cp, idx,
                                                                )
                                                            },
                                                            |_, (), _, cx| cx.notify(),
                                                        );
                                                    });
                                                }),
                                            )
                                    }))
                                }),
                        )
                    })
                    .when(has_meta, |body| {
                        body.child(
                            row()
                                .flex_wrap()
                                .gap_1()
                                .items_center()
                                .text_size(px(11.))
                                .text_color(colors.fg_muted)
                                .when(card.meta.priority != CardPriority::Normal, |r| {
                                    let tone = match card.meta.priority {
                                        CardPriority::Urgent => Tone::Danger,
                                        CardPriority::High => Tone::Warning,
                                        _ => Tone::Muted,
                                    };
                                    r.child(badge(card.meta.priority.label(), tone, cx))
                                })
                                .when(card.meta.kind != CardKind::Feature, |r| {
                                    r.child(badge(card.meta.kind.label(), Tone::Neutral, cx))
                                })
                                .when_some(card.meta.due.as_ref(), |r, due| {
                                    r.child(
                                        row()
                                            .gap_0p5()
                                            .items_center()
                                            .child(icon(IconName::Calendar, colors.fg_muted).size(IconSize::Sm))
                                            .child(due.clone()),
                                    )
                                })
                                .when_some(milestone_name, |r, ms| {
                                    r.child(badge(ms, Tone::Accent, cx))
                                })
                                .when(!card.meta.links.is_empty(), |r| {
                                    r.child(
                                        row()
                                            .gap_0p5()
                                            .items_center()
                                            .child(icon(IconName::Link, colors.fg_muted).size(IconSize::Sm))
                                            .child(card.meta.links.len().to_string()),
                                    )
                                })
                                .when_some(card.meta.estimate, |r, est| {
                                    r.child(badge(format!("{est}pt"), Tone::Muted, cx))
                                }),
                        )
                    }),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn native_kanban_list(
        &self,
        slot: usize,
        board_path: &Path,
        board: &KanbanBoard,
        cards: &BTreeMap<String, KanbanCard>,
        filter: &CardFilter,
        _vault: &Vault,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = &cx.theme().colors;
        let sort = self.native_kanban[slot].sort;
        let mut rows: Vec<(String, String, &KanbanCard)> = Vec::new();
        if sort == CardSort::Manual {
            for col in &board.columns {
                for card in board.column_cards(&col.id, cards, filter, sort) {
                    rows.push((col.id.clone(), col.title.clone(), card));
                }
            }
        } else {
            let mut flat = board.filter_cards(cards, filter);
            crate::kanban::sort_cards(&mut flat, sort);
            for card in flat {
                let (col_id, col_title) = board
                    .columns
                    .iter()
                    .find(|c| c.cards.contains(&card.meta.id))
                    .map_or_else(
                        || (card.meta.column.clone(), card.meta.column.clone()),
                        |c| (c.id.clone(), c.title.clone()),
                    );
                rows.push((col_id, col_title, card));
            }
        }

        div()
            .debug_selector(|| "native-kanban-list".into())
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(
                ScrollArea::new(("native-kanban-list", slot))
                    .vertical()
                    .flex_1()
                    .min_h_0()
            .child(
                column()
                    .w_full()
                    .p_4()
                    .gap_1()
                    .child(
                        row()
                            .px_3()
                            .py_1p5()
                            .gap_2()
                            .text_size(px(11.))
                            .text_color(colors.fg_muted)
                            .border_b_1()
                            .border_color(colors.border)
                            .child(div().flex_1().min_w(px(180.)).child("Title"))
                            .child(div().w(px(120.)).child("Column"))
                            .child(div().w(px(80.)).child("Priority"))
                            .child(div().w(px(76.)).child("Type"))
                            .child(div().w(px(76.)).child("Checklist"))
                            .child(div().w(px(110.)).child("Milestone"))
                            .child(div().w(px(96.)).child("Due")),
                    )
                    .when(rows.is_empty(), |col| {
                        col.child(
                            div()
                                .p_6()
                                .text_color(colors.fg_muted)
                                .child("No matching cards."),
                        )
                    })
                    .children(rows.into_iter().map(|(_col_id, col_title, card)| {
                        let (done, total) = card.checklist_progress();
                        let ms_name = card
                            .meta
                            .milestone
                            .as_deref()
                            .and_then(|mid| board.milestones.iter().find(|m| m.id == mid))
                            .map(|m| m.name.clone())
                            .unwrap_or_default();
                        let due = card.meta.due.clone().unwrap_or_default();
                        let p_color = priority_color(card.meta.priority, colors);
                        let bp = board_path.to_owned();
                        let cid = card.meta.id.clone();
                        row()
                            .id(SharedString::from(format!("list-card-{}", card.meta.id)))
                            .px_3()
                            .py_2()
                            .gap_2()
                            .items_center()
                            .rounded(corner_radius(cx))
                            .cursor_pointer()
                            .border_b_1()
                            .border_color(colors.border.opacity(0.5))
                            .hover(|s| s.bg(colors.hover))
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.open_kanban_card_drawer(slot, bp.clone(), cid.clone(), window, cx);
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(180.))
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(card.meta.title.clone()),
                            )
                            .child(
                                div()
                                    .w(px(120.))
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(colors.fg_muted)
                                    .child(col_title),
                            )
                            .child(
                                div()
                                    .w(px(80.))
                                    .text_size(px(12.))
                                    .text_color(p_color)
                                    .child(card.meta.priority.label()),
                            )
                            .child(
                                div()
                                    .w(px(76.))
                                    .text_size(px(12.))
                                    .text_color(colors.fg_muted)
                                    .child(card.meta.kind.label()),
                            )
                            .child(
                                div()
                                    .w(px(76.))
                                    .text_size(px(12.))
                                    .text_color(colors.fg_muted)
                                    .child(if total > 0 {
                                        format!("{done}/{total}")
                                    } else {
                                        String::new()
                                    }),
                            )
                            .child(
                                div()
                                    .w(px(110.))
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(colors.fg_muted)
                                    .child(ms_name),
                            )
                            .child(
                                div()
                                    .w(px(96.))
                                    .text_size(px(12.))
                                    .text_color(colors.fg_muted)
                                    .child(due),
                            )
                    })),
            ),
            )
            .into_any_element()
    }

    pub(super) fn native_kanban_drawer(
        &self,
        slot: usize,
        board_path: &Path,
        board: &KanbanBoard,
        drawer: &CardDrawerState,
        vault: &Vault,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let colors = &cx.theme().colors;
        let card_path = &drawer.card_path;
        let card_id = &drawer.card_id;
        let card = vault
            .entries
            .get(card_path)
            .and_then(|e| KanbanCard::parse(&e.text, card_id).ok())
            .unwrap_or_default();
        let raw_entry = vault
            .entries
            .get(card_path)
            .map(|e| templates::without_binding(&e.text))
            .unwrap_or("");
        let body_start = if card.body.is_empty() {
            raw_entry.len()
        } else {
            raw_entry.rfind(&card.body).unwrap_or(0)
        };
        let cover = card
            .cover_path(card_path)
            .and_then(|path| self.board_image_path(vault, &path));
        let (done, total) = card.checklist_progress();

        let open_md_path = card_path.clone();
        let del_bp = board_path.to_owned();
        let del_id = card_id.clone();
        let cover_bp = board_path.to_owned();
        let cover_cp = card_path.clone();
        let rm_cover_bp = board_path.to_owned();
        let rm_cover_cp = card_path.clone();
        let edit_sync_body = card.body.clone();
        let link_query = drawer.link_query.read(cx).text().trim().to_lowercase();

        let link_candidates: Vec<(PathBuf, String, IconName)> = if drawer.link_picker_open {
            let mut out = Vec::new();
            for (p, e) in &vault.entries {
                if p == card_path || vault.exported_copies.contains(p) {
                    continue;
                }
                let p_str = portable_path(p);
                if link_query.is_empty()
                    || e.title.to_lowercase().contains(&link_query)
                    || p_str.to_lowercase().contains(&link_query)
                {
                    out.push((p.clone(), e.title.clone(), kind_icon(e.kind)));
                }
            }
            for (p, (b, _)) in &vault.moodboards {
                let title = if b.title.trim().is_empty() {
                    display_name(p.parent().unwrap_or(p))
                } else {
                    b.title.clone()
                };
                if link_query.is_empty() || title.to_lowercase().contains(&link_query) {
                    out.push((p.clone(), title, IconName::LayoutGrid));
                }
            }
            for (p, (b, _)) in &vault.kanbans {
                if p == board_path {
                    continue;
                }
                let title = board_title(p, b);
                if link_query.is_empty() || title.to_lowercase().contains(&link_query) {
                    out.push((p.clone(), title, IconName::Columns2));
                }
            }
            for p in vault.assets.keys() {
                let p_str = portable_path(p);
                if link_query.is_empty() || p_str.to_lowercase().contains(&link_query) {
                    out.push((p.clone(), p_str.into_owned(), IconName::Image));
                }
            }
            out.truncate(12);
            out
        } else {
            Vec::new()
        };

        let link_base = card_path.clone();
        let drop_link_base = card_path.clone();
        let col_title = board
            .columns
            .iter()
            .find(|c| c.id == card.meta.column)
            .map(|c| c.title.clone())
            .unwrap_or_else(|| card.meta.column.clone());
        let all_cols: Vec<(String, String)> = board
            .columns
            .iter()
            .map(|c| (c.id.clone(), c.title.clone()))
            .collect();
        let cur_col_id = card.meta.column.clone();
        let all_labels: Vec<(String, String, bool)> = board
            .labels
            .iter()
            .map(|l| (l.id.clone(), l.name.clone(), card.meta.labels.contains(&l.id)))
            .collect();
        let active_label_chips: Vec<(String, Hsla)> = card
            .meta
            .labels
            .iter()
            .filter_map(|lid| {
                board.labels.iter().find(|l| &l.id == lid).map(|l| {
                    (
                        l.name.clone(),
                        colors.hue(label_hue_index(&l.color), "kanban-drawer-label"),
                    )
                })
            })
            .collect();
        let all_milestones: Vec<(String, String)> = board
            .milestones
            .iter()
            .map(|m| (m.id.clone(), m.name.clone()))
            .collect();
        let cur_ms_name = card.meta.milestone.as_deref().and_then(|mid| {
            board
                .milestones
                .iter()
                .find(|m| m.id == mid)
                .map(|m| m.name.clone())
        });
        let prio_dot = priority_color(card.meta.priority, colors);

        column()
            .id(("kanban-card-drawer", slot))
            .debug_selector(|| "kanban-card-drawer".into())
            .w_full()
            .max_h(relative(1.0))
            .flex_1()
            .min_h_0()
            .drag_over::<VaultItemDrag>(|s, _, _, cx| {
                s.border_2().border_color(cx.theme().colors.accent)
            })
            .on_drop(cx.listener(move |view, drag: &VaultItemDrag, window, cx| {
                let rel = portable_path(&relative_path(&drop_link_base, &drag.path)).into_owned();
                let title = drag.title.clone();
                view.mutate_drawer_card(slot, window, cx, move |c| {
                    if !c.meta.links.contains(&rel) {
                        c.meta.links.push(rel);
                    }
                });
                view.set_notice(format!("Linked {title}"), cx);
            }))
            .capture_key_down(cx.listener(move |view, ev: &gpui::KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" {
                    cx.stop_propagation();
                    view.close_kanban_drawer(slot, window, cx);
                }
            }))
            .child(
                row()
                    .flex_wrap()
                    .px_3()
                    .py_2()
                    .gap_1p5()
                    .items_center()
                    .child(
                        Button::new("drawer-col-picker", col_title)
                            .icon(IconName::Columns2)
                            .size(if self.mobile.is_some() {
                                ControlSize::Md
                            } else {
                                ControlSize::Sm
                            })
                            .variant(ButtonVariant::Subtle)
                            .on_click(cx.listener(move |view, ev: &ClickEvent, window, cx| {
                                let actions = all_cols
                                    .iter()
                                    .map(|(cid, title)| {
                                        let label = if *cid == cur_col_id {
                                            format!("✓ {title}")
                                        } else {
                                            title.clone()
                                        };
                                        let cid = cid.clone();
                                        Action::new(label, IconName::Columns2, move |v, w, cx| {
                                            let cid = cid.clone();
                                            v.mutate_drawer_card(slot, w, cx, move |c| {
                                                c.meta.column = cid;
                                            });
                                        })
                                    })
                                    .collect();
                                view.open_actions_at(ev.position(), window, actions, cx);
                            })),
                    )
                    .child(div().flex_1())
                    .child(icon_button(
                        "drawer-set-cover",
                        if card.meta.cover.is_some() {
                            "Change cover"
                        } else {
                            "Add cover"
                        },
                        IconName::Image,
                        cx,
                        move |view, window, cx| {
                            let bp = cover_bp.clone();
                            let cp = cover_cp.clone();
                            view.pick_image(
                                "Choose card cover image",
                                window,
                                cx,
                                move |view, image, window, cx| {
                                    let ext = image.format.extension().to_owned();
                                    let bytes = image.bytes.clone();
                                    let bp = bp.clone();
                                    let cp = cp.clone();
                                    view.mutate_board(
                                        window,
                                        cx,
                                        move |vault| {
                                            vault.set_kanban_card_cover(
                                                &bp,
                                                &cp,
                                                Some("card-cover"),
                                                &ext,
                                                &bytes,
                                            )
                                        },
                                        |view, (), _, cx| {
                                            view.set_notice("Cover updated", cx);
                                        },
                                    );
                                    Ok(())
                                },
                            );
                        },
                    ))
                    .child(icon_button(
                        "drawer-open-md",
                        "Open full document",
                        IconName::ExternalLink,
                        cx,
                        move |view, window, cx| {
                            let _ = view.flush_kanban_drawer(slot, cx);
                            view.open_link(slot, open_md_path.clone(), false, window, cx);
                        },
                    ))
                    .child(icon_button(
                        "drawer-delete-card",
                        "Delete card",
                        IconName::Trash,
                        cx,
                        move |view, window, cx| {
                            let bp = del_bp.clone();
                            let id = del_id.clone();
                            view.mutate_board(
                                window,
                                cx,
                                move |vault| vault.delete_kanban_card(&bp, &id),
                                move |view, (), window, cx| {
                                    view.native_kanban[slot].drawer = None;
                                    view.set_notice("Card removed", cx);
                                    window.focus(&view.focus, cx);
                                },
                            );
                        },
                    ))
                    .when(self.mobile.is_none(), |bar| {
                        bar.child(icon_button(
                            "drawer-close",
                            "Close",
                            IconName::X,
                            cx,
                            move |view, window, cx| view.close_kanban_drawer(slot, window, cx),
                        ))
                    }),
            )
            .child(divider(cx))
            .child(
                ScrollArea::new(("kanban-drawer-scroll", slot))
                    .vertical()
                    .flex_1()
                    .min_h_0()
                    .child(
                        column()
                            .when_else(self.mobile.is_some(), |c| c.p_3(), |c| c.p_5())
                            .gap_3()
                            .when_some(cover, |col, image| {
                                col.child(
                                    div()
                                        .relative()
                                        .w_full()
                                        .h(px(156.))
                                        .rounded(corner_radius(cx))
                                        .overflow_hidden()
                                        .child(super::markdown_images::BoardPicture(image))
                                        .child(
                                            div()
                                                .absolute()
                                                .top_1p5()
                                                .right_1p5()
                                                .rounded(corner_radius(cx))
                                                .bg(colors.bg.opacity(0.85))
                                                .child(icon_button(
                                                    "drawer-rm-cover",
                                                    "Remove cover",
                                                    IconName::X,
                                                    cx,
                                                    move |view, window, cx| {
                                                        let bp = rm_cover_bp.clone();
                                                        let cp = rm_cover_cp.clone();
                                                        view.mutate_board(
                                                            window,
                                                            cx,
                                                            move |vault| {
                                                                vault.remove_kanban_card_cover(
                                                                    &bp, &cp,
                                                                )
                                                            },
                                                            |view, (), _, cx| {
                                                                view.set_notice(
                                                                    "Cover removed",
                                                                    cx,
                                                                );
                                                            },
                                                        );
                                                    },
                                                )),
                                        ),
                                )
                            })
                            .child(
                                div()
                                    .debug_selector(|| "kanban-drawer-title".into())
                                    .child(Field::new(&drawer.title_input).large()),
                            )
                            // Compact metadata strip using contwr badges & menus
                            .child(
                                row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        row()
                                            .gap_1()
                                            .items_center()
                                            .child(div().size(px(7.)).rounded_full().bg(prio_dot))
                                            .child(
                                                Button::new(
                                                    "drawer-prio-menu",
                                                    card.meta.priority.label(),
                                                )
                                                .size(if self.mobile.is_some() {
                                                    ControlSize::Md
                                                } else {
                                                    ControlSize::Sm
                                                })
                                                .variant(ButtonVariant::Subtle)
                                                .on_click(cx.listener(
                                                    move |view, ev: &ClickEvent, window, cx| {
                                                        let actions = CardPriority::ALL
                                                            .into_iter()
                                                            .map(|p| {
                                                                let label =
                                                                    if p == card.meta.priority {
                                                                        format!("✓ {}", p.label())
                                                                    } else {
                                                                        p.label().to_owned()
                                                                    };
                                                                Action::new(
                                                                    label,
                                                                    IconName::Flag,
                                                                    move |v, w, cx| {
                                                                        v.mutate_drawer_card(
                                                                            slot,
                                                                            w,
                                                                            cx,
                                                                            move |c| {
                                                                                c.meta.priority = p;
                                                                            },
                                                                        );
                                                                    },
                                                                )
                                                            })
                                                            .collect();
                                                        view.open_actions_at(
                                                            ev.position(),
                                                            window,
                                                            actions,
                                                            cx,
                                                        );
                                                    },
                                                )),
                                            ),
                                    )
                                    .child(
                                        Button::new("drawer-kind-menu", card.meta.kind.label())
                                            .size(if self.mobile.is_some() {
                                                ControlSize::Md
                                            } else {
                                                ControlSize::Sm
                                            })
                                            .variant(ButtonVariant::Subtle)
                                            .on_click(cx.listener(
                                                move |view, ev: &ClickEvent, window, cx| {
                                                    let actions = CardKind::ALL
                                                        .into_iter()
                                                        .map(|k| {
                                                            let label = if k == card.meta.kind {
                                                                format!("✓ {}", k.label())
                                                            } else {
                                                                k.label().to_owned()
                                                            };
                                                            Action::new(
                                                                label,
                                                                IconName::Tag,
                                                                move |v, w, cx| {
                                                                    v.mutate_drawer_card(
                                                                        slot,
                                                                        w,
                                                                        cx,
                                                                        move |c| {
                                                                            c.meta.kind = k;
                                                                        },
                                                                    );
                                                                },
                                                            )
                                                        })
                                                        .collect();
                                                    view.open_actions_at(
                                                        ev.position(),
                                                        window,
                                                        actions,
                                                        cx,
                                                    );
                                                },
                                            )),
                                    )
                                    .children(active_label_chips.into_iter().map(|(name, hue)| {
                                        div()
                                            .px_2()
                                            .py_0p5()
                                            .rounded(corner_radius(cx))
                                            .bg(hue.opacity(0.2))
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(name)
                                    }))
                                    .when(!all_labels.is_empty(), |r| {
                                        r.child(
                                            Button::new("drawer-lbl-menu", "+ Label")
                                                .size(if self.mobile.is_some() {
                                                    ControlSize::Md
                                                } else {
                                                    ControlSize::Sm
                                                })
                                                .variant(ButtonVariant::Ghost)
                                                .on_click(cx.listener(
                                                    move |view, ev: &ClickEvent, window, cx| {
                                                        let actions = all_labels
                                                            .iter()
                                                            .map(|(lid, name, on)| {
                                                                let label = if *on {
                                                                    format!("✓ {name}")
                                                                } else {
                                                                    name.clone()
                                                                };
                                                                let lid = lid.clone();
                                                                Action::new(
                                                                    label,
                                                                    IconName::Tag,
                                                                    move |v, w, cx| {
                                                                        let lid = lid.clone();
                                                                        v.mutate_drawer_card(
                                                                            slot,
                                                                            w,
                                                                            cx,
                                                                            move |c| {
                                                                                if let Some(pos) = c
                                                                                    .meta
                                                                                    .labels
                                                                                    .iter()
                                                                                    .position(|x| x == &lid)
                                                                                {
                                                                                    c.meta
                                                                                        .labels
                                                                                        .remove(pos);
                                                                                } else {
                                                                                    c.meta
                                                                                        .labels
                                                                                        .push(lid);
                                                                                }
                                                                            },
                                                                        );
                                                                    },
                                                                )
                                                            })
                                                            .collect();
                                                        view.open_actions_at(
                                                            ev.position(),
                                                            window,
                                                            actions,
                                                            cx,
                                                        );
                                                    },
                                                )),
                                        )
                                    })
                                    .when(!all_milestones.is_empty(), |r| {
                                        r.child(
                                            Button::new(
                                                "drawer-ms-menu",
                                                cur_ms_name.unwrap_or_else(|| "Milestone".to_owned()),
                                            )
                                            .icon(IconName::Target)
                                            .size(if self.mobile.is_some() {
                                                ControlSize::Md
                                            } else {
                                                ControlSize::Sm
                                            })
                                            .variant(ButtonVariant::Ghost)
                                            .on_click(cx.listener(
                                                move |view, ev: &ClickEvent, window, cx| {
                                                    let mut actions = vec![Action::new(
                                                        "None",
                                                        IconName::X,
                                                        move |v, w, cx| {
                                                            v.mutate_drawer_card(
                                                                slot,
                                                                w,
                                                                cx,
                                                                |c| c.meta.milestone = None,
                                                            );
                                                        },
                                                    )];
                                                    for (mid, name) in &all_milestones {
                                                        let mid = mid.clone();
                                                        actions.push(Action::new(
                                                            name.clone(),
                                                            IconName::Target,
                                                            move |v, w, cx| {
                                                                let mid = mid.clone();
                                                                v.mutate_drawer_card(
                                                                    slot,
                                                                    w,
                                                                    cx,
                                                                    move |c| {
                                                                        c.meta.milestone = Some(mid);
                                                                    },
                                                                );
                                                            },
                                                        ));
                                                    }
                                                    view.open_actions_at(
                                                        ev.position(),
                                                        window,
                                                        actions,
                                                        cx,
                                                    );
                                                },
                                            )),
                                        )
                                    })
                                    .child(
                                        div().w(px(120.)).child(Field::new(&drawer.due_input).compact()),
                                    )
                                    .child(
                                        div().w(px(74.)).child(
                                            Field::new(&drawer.estimate_input).compact(),
                                        ),
                                    ),
                            )
                            .when(total > 0, |col| {
                                col.child(progress_bar(
                                    done as f32,
                                    total as f32,
                                    Some(SharedString::from(format!("Progress · {done}/{total}"))),
                                    if done == total {
                                        Tone::Success
                                    } else {
                                        Tone::Accent
                                    },
                                    cx,
                                ))
                            })
                            .child(divider(cx))
                            // Rendered Markdown body (with live clickable checkboxes & links!)
                            // or Markdown editor when editing.
                            .child(
                                column()
                                    .gap_2()
                                    .child(
                                        row()
                                            .justify_between()
                                            .items_center()
                                            .child(small_label("Notes", colors.fg_muted))
                                            .child(if drawer.editing_body {
                                                Button::new("drawer-done-notes", "Done")
                                                    .icon(IconName::Check)
                                                    .size(if self.mobile.is_some() {
                                                        ControlSize::Md
                                                    } else {
                                                        ControlSize::Sm
                                                    })
                                                    .variant(ButtonVariant::Primary)
                                                    .on_click(cx.listener(move |view, _, _, cx| {
                                                        if !view.flush_kanban_drawer(slot, cx) {
                                                            return;
                                                        }
                                                        if let Some(d) =
                                                            view.native_kanban[slot].drawer.as_mut()
                                                        {
                                                            d.editing_body = false;
                                                        }
                                                        cx.notify();
                                                    }))
                                            } else {
                                                let fresh = edit_sync_body.clone();
                                                Button::new("drawer-edit-notes", "Edit")
                                                    .icon(IconName::PenLine)
                                                    .size(if self.mobile.is_some() {
                                                        ControlSize::Md
                                                    } else {
                                                        ControlSize::Sm
                                                    })
                                                    .variant(ButtonVariant::Ghost)
                                                    .on_click(cx.listener(
                                                        move |view, _, window, cx| {
                                                            if let Some(d) =
                                                                view.native_kanban[slot].drawer.as_mut()
                                                            {
                                                                d.body_input.update(cx, |inp, cx| {
                                                                    inp.set_text(&fresh, window, cx);
                                                                });
                                                                d.dirty = false;
                                                                d.editing_body = true;
                                                                window.focus(
                                                                    &d.body_input.read(cx).focus().clone(),
                                                                    cx,
                                                                );
                                                            }
                                                            cx.notify();
                                                        },
                                                    ))
                                            }),
                                    )
                                    .child(if drawer.editing_body {
                                        div()
                                            .debug_selector(|| "kanban-drawer-body".into())
                                            .child(Field::new(&drawer.body_input))
                                            .into_any_element()
                                    } else if card.body.trim().is_empty() {
                                        div()
                                            .id("kanban-body-empty")
                                            .p_3()
                                            .rounded(corner_radius(cx))
                                            .bg(colors.surface)
                                            .text_size(px(13.))
                                            .text_color(colors.fg_muted)
                                            .cursor_pointer()
                                            .child("Click to write notes or checklists…")
                                            .on_click(cx.listener(move |view, _, window, cx| {
                                                if let Some(d) =
                                                    view.native_kanban[slot].drawer.as_mut()
                                                {
                                                    d.editing_body = true;
                                                    window.focus(
                                                        &d.body_input.read(cx).focus().clone(),
                                                        cx,
                                                    );
                                                }
                                                cx.notify();
                                            }))
                                            .into_any_element()
                                    } else {
                                        div()
                                            .debug_selector(|| "kanban-drawer-markdown".into())
                                            .p_3()
                                            .rounded(corner_radius(cx))
                                            .bg(colors.surface)
                                            .child(self.reading_view(
                                                slot,
                                                card_path,
                                                &card.body,
                                                ReadingMode::Plain { start: body_start },
                                                templates::builtin(Kind::Card)
                                                    .style
                                                    .markdown(&DEFAULT_STYLE),
                                                cx,
                                            ))
                                            .into_any_element()
                                    }),
                            )
                            // Links
                            .child(
                                column()
                                    .gap_1p5()
                                    .child(
                                        row()
                                            .justify_between()
                                            .items_center()
                                            .child(small_label("Linked items", colors.fg_muted))
                                            .child(
                                                Button::new(
                                                    "drawer-toggle-link-picker",
                                                    "Link item",
                                                )
                                                .icon(IconName::Plus)
                                                .size(if self.mobile.is_some() {
                                                    ControlSize::Md
                                                } else {
                                                    ControlSize::Sm
                                                })
                                                .variant(ButtonVariant::Ghost)
                                                .on_click(cx.listener(move |view, _, _, cx| {
                                                    if let Some(d) =
                                                        view.native_kanban[slot].drawer.as_mut()
                                                    {
                                                        d.link_picker_open = !d.link_picker_open;
                                                    }
                                                    cx.notify();
                                                })),
                                            ),
                                    )
                                    .when(
                                        self.mobile.is_none()
                                            && card.meta.links.is_empty()
                                            && !drawer.link_picker_open,
                                        |c| {
                                            c.child(
                                                div()
                                                    .text_size(px(11.))
                                                    .text_color(colors.fg_muted)
                                                    .child(
                                                        "Drag any sidebar item here to link it.",
                                                    ),
                                            )
                                        },
                                    )
                                    .children(card.meta.links.iter().enumerate().map(
                                        |(i, raw_link)| {
                                            let target = vault.resolve_any(
                                                card_path, raw_link, false,
                                            );
                                            let unlink_link = raw_link.clone();
                                            let label = target
                                                .as_ref()
                                                .and_then(|p| {
                                                    vault
                                                        .entries
                                                        .get(p)
                                                        .map(|e| e.title.clone())
                                                        .or_else(|| {
                                                            vault.moodboards.get(p).map(|(b, _)| {
                                                                b.title.clone()
                                                            })
                                                        })
                                                        .or_else(|| {
                                                            vault
                                                                .kanbans
                                                                .get(p)
                                                                .map(|(b, _)| board_title(p, b))
                                                        })
                                                })
                                                .unwrap_or_else(|| raw_link.clone());
                                            row()
                                                .gap_1()
                                                .items_center()
                                                .child(
                                                    Button::new(format!("drawer-link-{i}"), label)
                                                        .icon(IconName::Link)
                                                        .size(if self.mobile.is_some() {
                                                            ControlSize::Md
                                                        } else {
                                                            ControlSize::Sm
                                                        })
                                                        .variant(ButtonVariant::Ghost)
                                                        .full_width()
                                                        .on_click(cx.listener(
                                                            move |view, _, window, cx| {
                                                                let Some(target) = target.clone()
                                                                else {
                                                                    return;
                                                                };
                                                                let page = view
                                                                    .vault
                                                                    .as_ref()
                                                                    .and_then(|v| {
                                                                        Self::page_for_path(
                                                                            v, &target,
                                                                        )
                                                                    });
                                                                let _ = view
                                                                    .flush_kanban_drawer(slot, cx);
                                                                match page {
                                                                    Some(Page::Document(doc)) => {
                                                                        view.open_link(
                                                                            slot, doc, false,
                                                                            window, cx,
                                                                        )
                                                                    }
                                                                    Some(other) => view
                                                                        .open_project_page(
                                                                            slot, other, false,
                                                                            window, cx,
                                                                        ),
                                                                    None => {}
                                                                }
                                                            },
                                                        )),
                                                )
                                                .child(
                                                    IconButton::new(
                                                        format!("drawer-unlink-{i}"),
                                                        IconName::X,
                                                    )
                                                    .size(if self.mobile.is_some() {
                                                        ControlSize::Md
                                                    } else {
                                                        ControlSize::Sm
                                                    })
                                                    .tooltip("Remove link")
                                                    .on_click(cx.listener(
                                                        move |view, _, window, cx| {
                                                            let rm = unlink_link.clone();
                                                            view.mutate_drawer_card(
                                                                slot,
                                                                window,
                                                                cx,
                                                                move |c| {
                                                                    c.meta
                                                                        .links
                                                                        .retain(|l| l != &rm);
                                                                },
                                                            );
                                                        },
                                                    )),
                                                )
                                        },
                                    ))
                                    .when(drawer.link_picker_open, |col| {
                                        col.child(
                                            column()
                                                .gap_1()
                                                .p_2()
                                                .rounded(corner_radius(cx))
                                                .bg(colors.surface)
                                                .border_1()
                                                .border_color(colors.border)
                                                .child(Field::new(&drawer.link_query).compact())
                                                .children(link_candidates.into_iter().map(
                                                    |(target, title, glyph)| {
                                                        let base = link_base.clone();
                                                        Button::new(
                                                            format!(
                                                                "pick-link-{}",
                                                                portable_path(&target)
                                                            ),
                                                            title,
                                                        )
                                                        .icon(glyph)
                                                        .size(if self.mobile.is_some() {
                                                            ControlSize::Md
                                                        } else {
                                                            ControlSize::Sm
                                                        })
                                                        .variant(ButtonVariant::Ghost)
                                                        .full_width()
                                                        .on_click(cx.listener(
                                                            move |view, _, window, cx| {
                                                                let rel = portable_path(
                                                                    &relative_path(&base, &target),
                                                                )
                                                                .into_owned();
                                                                if let Some(d) = view.native_kanban
                                                                    [slot]
                                                                    .drawer
                                                                    .as_mut()
                                                                {
                                                                    d.link_picker_open = false;
                                                                }
                                                                view.mutate_drawer_card(
                                                                    slot,
                                                                    window,
                                                                    cx,
                                                                    move |c| {
                                                                        if !c
                                                                            .meta
                                                                            .links
                                                                            .contains(&rel)
                                                                        {
                                                                            c.meta.links.push(rel);
                                                                        }
                                                                    },
                                                                );
                                                            },
                                                        ))
                                                    },
                                                )),
                                        )
                                    }),
                            ),
                    ),
            )
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DragPhase {
    Moved,
    Ended,
    Cancelled,
}

#[derive(IntoElement)]
struct NativeCardStack {
    layout: Rc<RefCell<NativeLayout>>,
    id: SharedString,
    cards: Vec<AnyElement>,
}

impl RenderOnce for NativeCardStack {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id, cx, |_, _| ScrollHandle::new());
        let scroll = state.read(cx).clone();
        self.layout.borrow_mut().stacks.push(scroll.clone());
        column()
            .relative()
            .min_h_0()
            .child(
                column()
                    .id("native-cards")
                    .min_h_0()
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&scroll)
                    .gap_2()
                    .children(self.cards.into_iter().map(|card| div().flex_none().child(card))),
            )
            .child(scroll_edges(&scroll, cx.theme().colors.sunken))
            .child(Scrollbar::new("native-card-scrollbar", &scroll, Axis::Vertical).auto())
    }
}
