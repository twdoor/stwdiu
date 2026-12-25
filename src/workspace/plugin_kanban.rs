use contwr::layout::column;
use contwr::layout::icon;
use contwr::layout::row;
use std::{cell::RefCell, rc::Rc};

use contwr::controls::{InputEvent, Scrollbar, TextInput};
use contwr::icons::IconName;
use contwr::theme::{ActiveTheme, Elevation};
use gpui::{
    AnyElement, App, Axis, Bounds, Context, DispatchPhase, Div, Entity, FontWeight, LongPressEvent,
    MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollHandle, SharedString,
    Subscription, TouchPhase, Window, canvas, div, point, prelude::*, px, size,
};
use serde_json::json;

use super::{
    Workspace,
    plugin_links::{LinkMode, PluginLinks},
    view::icon_button,
};
use crate::{
    plugins::ui::{KanbanCardSpec, KanbanColumnSpec, StwdiuNode, UiTone},
};
use contwr::theme::corner_radius;

struct Board {
    links: PluginLinks,
    slot: usize,
    key: String,
    plugin: String,
    action: String,
    lists: Vec<String>,
    scroll: ScrollHandle,
}

impl PartialEq for Board {
    fn eq(&self, other: &Self) -> bool {
        self.slot == other.slot
            && self.key == other.key
            && self.plugin == other.plugin
            && self.action == other.action
    }
}

#[derive(Clone, PartialEq)]
enum Target {
    NewList,
    List(String),
    NewCard(String),
    Card(String, String),
}

pub(super) struct Edit {
    board: Rc<Board>,
    target: Target,
    title: Entity<TextInput>,
    detail: Option<Entity<TextInput>>,
    source: Option<String>,
    _subscriptions: Vec<Subscription>,
}

type Rect = Bounds<Pixels>;

struct Card {
    data: KanbanCardSpec,
    lane: String,
    index: usize,
    bounds: Rect,
    visible: Rect,
}

#[derive(Default)]
struct Layout {
    lanes: Vec<(String, Rect)>,
    cards: Vec<Rc<Card>>,
    stacks: Vec<ScrollHandle>,
}

#[derive(Clone)]
pub(super) struct CardDrag {
    board: Rc<Board>,
    card: Rc<Card>,
    start: Point<Pixels>,
    position: Point<Pixels>,
    touch: bool,
    moving: bool,
}

fn trash_bounds(view: Rect) -> Rect {
    Bounds::new(
        point(view.right() - px(68.), view.bottom() - px(68.)),
        size(px(56.), px(56.)),
    )
}

struct DropTarget<'a> {
    lane: &'a str,
    index: usize,
    marker: Rect,
}

impl Layout {
    // The marker and the action always use the same insertion point. Indices
    // are relative to the list after removing the moving card.
    fn destination(&self, drag: &CardDrag, view: Rect) -> Option<DropTarget<'_>> {
        let pos = drag.position;
        if !view.contains(&pos) || trash_bounds(view).contains(&pos) {
            return None;
        }
        let (lane, bounds) = self
            .lanes
            .iter()
            .find(|(_, b)| pos.x >= b.left() && pos.x < b.right())?;
        let mut y = bounds.top() + px(46.);
        let mut index = 0;
        for card in self
            .cards
            .iter()
            .filter(|c| &c.lane == lane && c.data.id != drag.card.data.id)
        {
            let removed = usize::from(drag.card.lane == *lane && drag.card.index < card.index);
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
        Some(DropTarget {
            lane,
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
                px(6.)
            } else if position > end - px(32.) {
                -px(6.)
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

// Keep the heading and add button in place while the cards scroll. A new
// card is appended at the bottom, which can be outside the visible stack.
#[derive(IntoElement)]
struct CardStack {
    layout: Rc<RefCell<Layout>>,
    id: SharedString,
    cards: Vec<AnyElement>,
    editing: Option<usize>,
}

impl RenderOnce for CardStack {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let count = self.cards.len();
        let state = window.use_keyed_state(self.id, cx, |_, _| (ScrollHandle::new(), count, None));
        let scroll = state.update(cx, |(scroll, previous, editing), _| {
            if let Some(index) = self.editing
                && *editing != self.editing
            {
                scroll.scroll_to_item(index);
            } else if count > *previous {
                scroll.scroll_to_bottom();
            }
            *previous = count;
            *editing = self.editing;
            scroll.clone()
        });
        self.layout.borrow_mut().stacks.push(scroll.clone());
        column()
            .relative()
            .min_h_0()
            .child(
                column()
                    .id("cards")
                    .min_h_0()
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&scroll)
                    .on_scroll({
                        let scroll = scroll.clone();
                        move |event, window, cx| {
                            let delta = event.delta.pixel_delta(window.line_height());
                            if delta.y.abs() > delta.x.abs() && scroll.max_offset().y > Pixels::ZERO
                            {
                                cx.stop_propagation();
                            }
                        }
                    })
                    .gap_2()
                    .children(
                        self.cards
                            .into_iter()
                            .map(|card| div().flex_none().child(card)),
                    ),
            )
            .child(Scrollbar::new("card-scrollbar", &scroll, Axis::Vertical).auto())
    }
}

impl Board {
    fn send(
        &self,
        change: serde_json::Value,
        view: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        view.kanban_edit[self.slot] = None;
        view.dispatch_plugin_action(
            self.slot,
            &self.plugin,
            &self.action,
            Some(change.to_string()),
            window,
            cx,
        );
    }

    fn key(&self, part: &str) -> SharedString {
        format!("{}-{part}", self.key).into()
    }
}

impl Workspace {
    #[allow(clippy::too_many_arguments)]
    fn track_card(
        &mut self,
        board: &Board,
        layout: &Layout,
        phase: TouchPhase,
        position: Point<Pixels>,
        touch: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(drag) = self
            .kanban_drag
            .as_mut()
            .filter(|d| d.board.as_ref() == board && d.touch == touch)
        else {
            return false;
        };
        let moved = (position.x - drag.start.x)
            .abs()
            .max((position.y - drag.start.y).abs())
            >= px(5.);
        drag.moving |= moved;
        drag.position = position;
        if phase == TouchPhase::Moved {
            if drag.moving {
                cx.notify();
            }
            return true;
        }
        let drag = self.kanban_drag.take().unwrap();
        cx.notify();
        if phase != TouchPhase::Ended {
            return true;
        }
        let card = &drag.card.data;
        let view = board.scroll.bounds();
        if !drag.moving {
            // Let the link (or the rest of the card) receive the click.
            return false;
        }
        if moved && trash_bounds(view).contains(&position) {
            board.send(
                json!({"kind":"delete_card","card":card.id}),
                self,
                window,
                cx,
            );
        } else if moved
            && let Some(DropTarget { lane, index, .. }) = layout.destination(&drag, view)
            && (drag.card.lane != lane || drag.card.index != index)
        {
            board.send(
                json!({"kind":"move_card","card":card.id,"column":lane,"index":index}),
                self,
                window,
                cx,
            );
        }
        true
    }

    fn board_events(
        &self,
        board: Rc<Board>,
        layout: Rc<RefCell<Layout>>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let workspace = cx.weak_entity();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let (view, b, l) = (workspace.clone(), board.clone(), layout.clone());
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, win, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let _ = view.update(cx, |ws, cx| {
                        let phase = if ev.pressed_button == Some(MouseButton::Left) {
                            TouchPhase::Moved
                        } else {
                            TouchPhase::Cancelled
                        };
                        ws.track_card(&b, &l.borrow(), phase, ev.position, false, win, cx);
                    });
                });
                let (view, b, l) = (workspace.clone(), board.clone(), layout.clone());
                window.on_mouse_event(move |ev: &MouseUpEvent, phase, win, cx| {
                    if phase != DispatchPhase::Capture || ev.button != MouseButton::Left {
                        return;
                    }
                    let _ = view.update(cx, |ws, cx| {
                        if ws.track_card(
                            &b,
                            &l.borrow(),
                            TouchPhase::Ended,
                            ev.position,
                            false,
                            win,
                            cx,
                        ) {
                            cx.stop_propagation();
                        }
                    });
                });
                window.on_mouse_event(move |ev: &LongPressEvent, phase, win, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let _ = workspace.update(cx, |ws, cx| {
                        let frame = layout.borrow();
                        if ev.phase == TouchPhase::Started {
                            if win.default_prevented()
                                || ws
                                    .mobile
                                    .as_ref()
                                    .is_some_and(|phone| phone.wiki_preview.is_some())
                                || ws.over_link_menu(ev.start_position)
                                || ws.form.is_some()
                                || ws.kanban_drag.is_some()
                            {
                                return;
                            }
                            let Some(card) = frame
                                .cards
                                .iter()
                                .find(|c| c.visible.contains(&ev.start_position))
                            else {
                                return;
                            };
                            if ws.kanban_edit[board.slot].is_some() {
                                ws.submit_kanban_edit(board.slot, false, win, cx);
                                return;
                            }
                            ws.active = board.slot;
                            ws.kanban_drag = Some(CardDrag {
                                board: board.clone(),
                                card: card.clone(),
                                start: ev.start_position,
                                position: ev.position,
                                touch: true,
                                moving: true,
                            });
                            cx.notify();
                        } else if !ws.track_card(
                            &board,
                            &frame,
                            ev.phase,
                            ev.position,
                            true,
                            win,
                            cx,
                        ) {
                            return;
                        }
                        win.prevent_default();
                        cx.stop_propagation();
                    });
                });
            },
        )
        .absolute()
        .inset_0()
    }

    fn begin_kanban_edit(
        &mut self,
        board: Rc<Board>,
        target: Target,
        title: &str,
        detail: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if board.action.is_empty() {
            return;
        }
        let slot = board.slot;
        self.active = slot;
        let lane = match &target {
            Target::NewList => Some(board.lists.len()),
            Target::List(key) | Target::NewCard(key) | Target::Card(_, key) => {
                board.lists.iter().position(|id| id == key)
            }
        };
        if let Some(index) = lane {
            board.scroll.scroll_to_item(index);
        }
        let mut subscriptions = Vec::new();
        let mut field = |value: &str, hint: &'static str| {
            let input = board.links.input(value, hint, false, window, cx);
            subscriptions.push(cx.subscribe_in(
                &input,
                window,
                move |view, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Submit) {
                        view.submit_kanban_edit(slot, false, window, cx);
                    }
                },
            ));
            input
        };
        let list = matches!(target, Target::NewList | Target::List(_));
        let title = field(
            title,
            if list {
                "List name"
            } else {
                "Title, #tag or [[document]]"
            },
        );
        let detail = detail.map(|s| field(s, "Add a note"));
        window.focus(&title.read(cx).focus().clone(), cx);
        self.kanban_edit[slot] = Some(Edit {
            board,
            target,
            title,
            detail,
            source: self.build_document_snapshot(slot, None, cx).map(|d| d.text),
            _subscriptions: subscriptions,
        });
        cx.notify();
    }

    pub(super) fn cancel_kanban_edit(
        &mut self,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.kanban_edit[slot] = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn submit_kanban_edit(
        &mut self,
        slot: usize,
        remove_list: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(edit) = &self.kanban_edit[slot] else {
            return;
        };
        // An edit in a second pane can change the task at a given line.
        if self.build_document_snapshot(slot, None, cx).map(|d| d.text) != edit.source {
            self.cancel_kanban_edit(slot, window, cx);
            self.set_notice("The board changed. Open the card again to edit it.", cx);
            return;
        }
        let title = edit.title.read(cx).text().trim();
        if title.is_empty() && !remove_list {
            self.cancel_kanban_edit(slot, window, cx);
            return;
        }
        let change = match &edit.target {
            Target::NewList => json!({"kind":"add_column","title":title}),
            Target::List(id) if remove_list => json!({"kind":"delete_column","column":id}),
            Target::List(id) => json!({"kind":"edit_column","column":id,"title":title}),
            Target::NewCard(id) => json!({"kind":"add_card","column":id,"title":title}),
            Target::Card(id, _) => {
                json!({"kind":"edit_card","card":id,"title":title,
                "detail":edit.detail.as_ref().map(|input| input.read(cx).text().trim())})
            }
        };
        let board = edit.board.clone();
        window.focus(&self.focus, cx);
        board.send(change, self, window, cx);
    }

    fn kanban_editor(&self, edit: &Edit, removable: bool, cx: &Context<Self>) -> AnyElement {
        let slot = edit.board.slot;
        let list = matches!(edit.target, Target::NewList | Target::List(_));
        let input = edit.title.clone();
        row()
            .id(edit.board.key("editor"))
            .debug_selector(|| "kanban-editor".into())
            .when(list, |r| r.px_2().py_1().font_weight(FontWeight::SEMIBOLD))
            .when(!list, |r| {
                r.p_2p5()
                    .rounded(corner_radius(cx))
                    .bg(cx.theme().colors.surface)
            })
            .when(edit.detail.is_some(), |r| r.pl(px(38.)))
            .text_size(px(14.))
            .capture_key_down(
                cx.listener(move |view, ev: &gpui::KeyDownEvent, window, cx| {
                    if ev.keystroke.key == "escape" {
                        cx.stop_propagation();
                        view.cancel_kanban_edit(slot, window, cx);
                    }
                }),
            )
            .on_mouse_down_out(
                cx.listener(move |view, ev: &gpui::MouseDownEvent, window, cx| {
                    if !view.over_link_menu(ev.position)
                        && view.kanban_edit[slot]
                            .as_ref()
                            .is_some_and(|e| e.title == input)
                    {
                        view.submit_kanban_edit(slot, false, window, cx);
                    }
                }),
            )
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .on_key_down(super::plugin_ui::plugin_typing(edit.title.clone()))
                            .child(edit.title.clone()),
                    )
                    .when_some(edit.detail.clone(), |d, input| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(cx.theme().colors.fg_muted)
                                .on_key_down(super::plugin_ui::plugin_typing(input.clone()))
                                .child(input),
                        )
                    }),
            )
            .when(removable, |r| {
                r.child(icon_button(
                    edit.board.key("remove"),
                    "Delete empty list",
                    IconName::Trash,
                    cx,
                    move |view, window, cx| view.submit_kanban_edit(slot, true, window, cx),
                ))
            })
            .into_any_element()
    }

    fn card_face(
        board: &Rc<Board>,
        card: &KanbanCardSpec,
        preview: bool,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let slot = board.slot;
        let colors = &cx.theme().colors;
        let tint = match card.tone {
            UiTone::Danger => colors.danger,
            UiTone::Warning => colors.warning,
            UiTone::Success => colors.success,
            UiTone::Neutral | UiTone::Muted => colors.fg_muted,
            UiTone::Accent => colors.accent,
        };
        let id = card.id.clone();
        let check_board = board.clone();
        let check_id = id.clone();
        let check_selector = id.clone();
        let selector = id.clone();
        let mode = if preview {
            LinkMode::Display
        } else {
            LinkMode::Card
        };
        let content = column()
            .flex_1()
            .min_w_0()
            .gap_1()
            .when_some(card.badge.clone(), |c, badge| {
                c.child(
                    div().flex().child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded_sm()
                            .bg(tint.opacity(0.13))
                            .text_color(tint)
                            .text_size(px(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(badge),
                    ),
                )
            })
            .child(
                div()
                    .text_size(px(14.))
                    .text_color(colors.fg)
                    .when(card.checked, |s| {
                        s.line_through().text_color(colors.fg_muted)
                    })
                    .child(board.links.label("card-title", &card.title, mode, cx)),
            )
            .when_some(card.detail.clone(), |c, note| {
                c.child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.fg_muted)
                        .child(board.links.label("card-detail", &note, mode, cx)),
                )
            });
        row()
            .id(board.key(&format!("card-{id}-{preview}")))
            .items_start()
            .gap_2()
            .p_2p5()
            .debug_selector(move || {
                if preview {
                    "kanban-preview".into()
                } else {
                    format!("kanban-card/{selector}")
                }
            })
            .rounded(corner_radius(cx))
            .bg(colors.surface)
            .cursor_pointer()
            .hover(|s| s.bg(colors.surface.blend(colors.hover)))
            .child(
                div()
                    .id("check")
                    .debug_selector(move || {
                        if preview {
                            "preview-check".into()
                        } else {
                            format!("kanban-check/{check_selector}")
                        }
                    })
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .p_0p5()
                    .cursor_pointer()
                    .on_click(cx.listener(move |view, _, window, cx| {
                        cx.stop_propagation();
                        check_board.send(
                            json!({"kind":"toggle_card","card":check_id}),
                            view,
                            window,
                            cx,
                        );
                    }))
                    .child(
                        div()
                            .id("check-dot")
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(16.))
                            .rounded_full()
                            .bg(colors.fg.opacity(0.09))
                            .hover(|s| s.bg(colors.accent.opacity(0.24)))
                            .when(card.checked, |s| {
                                s.bg(colors.success)
                                    .child(icon(IconName::Check, colors.surface))
                            }),
                    ),
            )
            .child(content)
            .when_some(card.path.clone(), |r, path| {
                r.child(
                    div()
                        .id("open")
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .cursor_pointer()
                        .on_click(cx.listener(move |view, _, window, cx| {
                            cx.stop_propagation();
                            if view.mobile.is_some() {
                                view.follow_mobile(path.clone().into(), window, cx);
                            } else {
                                view.open_link(slot, path.clone().into(), false, window, cx);
                            }
                        }))
                        .child(icon(IconName::FileText, colors.accent)),
                )
            })
    }

    fn kanban_card(
        &self,
        board: &Rc<Board>,
        lane: &KanbanColumnSpec,
        index: usize,
        card: &KanbanCardSpec,
        layout: &Rc<RefCell<Layout>>,
        cx: &Context<Self>,
    ) -> AnyElement {
        if let Some(edit) = &self.kanban_edit[board.slot]
            && &edit.board == board
            && edit.target == Target::Card(card.id.clone(), lane.id.clone())
        {
            return self.kanban_editor(edit, false, cx);
        }
        let data = card.clone();
        let lane = lane.id.clone();
        let frame = layout.clone();
        let cards = layout.clone();
        let id = card.id.clone();
        let b = board.clone();
        let edit_board = board.clone();
        let edit_lane = lane.clone();
        let edit_card = data.clone();
        let dragging = self
            .kanban_drag
            .as_ref()
            .is_some_and(|d| &d.board == board && d.card.data.id == id && d.moving);
        Self::card_face(board, card, false, cx)
            .relative()
            .when(dragging, |r| r.opacity(0.28))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let visible = bounds.intersect(&window.content_mask().bounds);
                        frame.borrow_mut().cards.push(Rc::new(Card {
                            data,
                            lane,
                            index,
                            bounds,
                            visible,
                        }));
                    },
                )
                .absolute()
                .inset_0(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |ws, ev: &gpui::MouseDownEvent, _, _| {
                    if b.action.is_empty() {
                        return;
                    }
                    if let Some(card) = cards.borrow().cards.iter().find(|c| c.data.id == id) {
                        ws.active = b.slot;
                        ws.kanban_drag = Some(CardDrag {
                            board: b.clone(),
                            card: card.clone(),
                            start: ev.position,
                            position: ev.position,
                            touch: false,
                            moving: false,
                        });
                    }
                }),
            )
            .on_click(cx.listener(move |ws, _, window, cx| {
                ws.begin_kanban_edit(
                    edit_board.clone(),
                    Target::Card(edit_card.id.clone(), edit_lane.clone()),
                    edit_card.edit_text.as_deref().unwrap_or(&edit_card.title),
                    Some(edit_card.detail.as_deref().unwrap_or_default()),
                    window,
                    cx,
                );
            }))
            .into_any_element()
    }

    fn kanban_list(
        &self,
        board: &Rc<Board>,
        lane: &KanbanColumnSpec,
        layout: &Rc<RefCell<Layout>>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = &cx.theme().colors;
        let edit = self.kanban_edit[board.slot]
            .as_ref()
            .filter(|e| &e.board == board);
        let header = if let Some(edit) = edit.filter(|e| e.target == Target::List(lane.id.clone()))
        {
            self.kanban_editor(edit, lane.cards.is_empty(), cx)
        } else {
            let links = board.links.clone();
            let board = board.clone();
            let id = lane.id.clone();
            let title = lane.title.clone();
            row()
                .id("title")
                .debug_selector({
                    let key = id.clone();
                    move || format!("kanban-title/{key}")
                })
                .gap_2()
                .px_2()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .hover(|s| s.bg(colors.hover))
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.begin_kanban_edit(
                        board.clone(),
                        Target::List(id.clone()),
                        &title,
                        None,
                        window,
                        cx,
                    )
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(14.))
                        .child(links.label("list-title", &lane.title, LinkMode::Card, cx)),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.fg_muted)
                        .child(lane.cards.len().to_string()),
                )
                .into_any_element()
        };
        let footer =
            if let Some(edit) = edit.filter(|e| e.target == Target::NewCard(lane.id.clone())) {
                self.kanban_editor(edit, false, cx)
            } else {
                let board = board.clone();
                let id = lane.id.clone();
                let selector = id.clone();
                row()
                    .id("add")
                    .gap_2()
                    .p_2()
                    .rounded_md()
                    .cursor_pointer()
                    .debug_selector(move || format!("kanban-add/{selector}"))
                    .text_color(colors.fg_muted)
                    .hover(|s| s.bg(colors.hover).text_color(colors.fg))
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.begin_kanban_edit(
                            board.clone(),
                            Target::NewCard(id.clone()),
                            "",
                            None,
                            window,
                            cx,
                        )
                    }))
                    .child(icon(IconName::Plus, colors.fg_muted))
                    .child("Add a card")
                    .into_any_element()
            };
        let selector = lane.id.clone();
        let lane_key = lane.id.clone();
        let frame = layout.clone();
        column()
            .relative()
            .id(board.key(&format!("list-{}", lane.id)))
            .debug_selector(move || format!("kanban-list/{selector}"))
            .w(px(256.))
            .flex_shrink_0()
            .max_h_full()
            .min_h_0()
            .gap_2()
            .p_2p5()
            .rounded(corner_radius(cx) * 1.5)
            .bg(colors.fg.opacity(0.045))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, _, _| frame.borrow_mut().lanes.push((lane_key, bounds)),
                )
                .absolute()
                .inset_0(),
            )
            .child(div().flex_none().child(header))
            .when(!lane.cards.is_empty(), |c| {
                c.child(CardStack {
                    layout: layout.clone(),
                    id: board.key(&format!("stack-{}", lane.id)),
                    cards: lane
                        .cards
                        .iter()
                        .enumerate()
                        .map(|(i, card)| self.kanban_card(board, lane, i, card, layout, cx))
                        .collect(),
                    editing: edit.and_then(|e| {
                        lane.cards.iter().position(
                            |card| matches!(&e.target, Target::Card(id, _) if *id == card.id),
                        )
                    }),
                })
            })
            .child(div().flex_none().child(footer))
            .into_any_element()
    }

    pub(super) fn render_kanban(
        &self,
        slot: usize,
        plugin: &str,
        prefix: &str,
        node: &StwdiuNode,
        cx: &Context<Self>,
    ) -> AnyElement {
        let StwdiuNode::Kanban {
            id,
            columns,
            on_change,
            height,
        } = node
        else {
            unreachable!()
        };
        let board_key = format!("{prefix}-{id}");
        let scroll = if height.is_none() && !prefix.starts_with("pblock-") {
            self.panes[slot].scroll.clone()
        } else {
            let mut scrolls = self.plugin_kanban_scrolls.borrow_mut();
            if scrolls.len() > 64 {
                scrolls.clear();
            }
            scrolls
                .entry(board_key.clone())
                .or_default()
                .clone()
        };
        let board = Rc::new(Board {
            links: PluginLinks::new(slot, cx),
            slot,
            key: board_key,
            plugin: plugin.into(),
            action: on_change.clone(),
            lists: columns.iter().map(|lane| lane.id.clone()).collect(),
            scroll,
        });
        let colors = &cx.theme().colors;
        let add = if on_change.is_empty() {
            div().into_any_element()
        } else if let Some(edit) = self.kanban_edit[slot]
            .as_ref()
            .filter(|e| e.board == board && e.target == Target::NewList)
        {
            div()
                .w(px(252.))
                .flex_none()
                .child(self.kanban_editor(edit, false, cx))
                .into_any_element()
        } else {
            let board = board.clone();
            row()
                .id("new-list")
                .flex_none()
                .gap_2()
                .p_3()
                .rounded_lg()
                .cursor_pointer()
                .debug_selector(|| "kanban-new-list".into())
                .text_color(colors.fg_muted)
                .hover(|s| s.bg(colors.hover).text_color(colors.fg))
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.begin_kanban_edit(board.clone(), Target::NewList, "", None, window, cx)
                }))
                .child(icon(IconName::Plus, colors.fg_muted))
                .child("Add a list")
                .into_any_element()
        };
        let selector = id.clone();
        let scroll = &board.scroll;
        let layout = Rc::new(RefCell::new(Layout::default()));
        let dragging = self
            .kanban_drag
            .as_ref()
            .filter(|d| d.board == board && d.moving);
        column()
            .relative()
            .min_h_0()
            .min_w_0()
            .w_full()
            .when_else(
                height.is_some(),
                |s| s.h(px(height.unwrap())),
                |s| s.flex_1(),
            )
            .child(
                div()
                    .id(board.key("scroll"))
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .gap_3()
                    .px_4()
                    .pt_1()
                    .pb_3()
                    .debug_selector(move || format!("plugin-kanban/{selector}"))
                    .w_full()
                    .min_w_0()
                    .overflow_x_scroll()
                    .track_scroll(scroll)
                    .text_size(px(13.))
                    .children(
                        columns
                            .iter()
                            .map(|lane| self.kanban_list(&board, lane, &layout, cx)),
                    )
                    .child(add),
            )
            .child(Scrollbar::new(
                board.key("scrollbar"),
                scroll,
                Axis::Horizontal,
            ))
            .child(self.board_events(board.clone(), layout.clone(), cx))
            .when_some(dragging, |panel, drag| {
                let view = scroll.bounds();
                let rect = drag.card.bounds;
                let origin = rect.origin + (drag.position - drag.start) - view.origin;
                let trash = trash_bounds(view);
                let hot = trash.contains(&drag.position);
                let scroll = scroll.clone();
                let pos = drag.position;
                let workspace = cx.weak_entity();
                let marker_drag = drag.clone();
                let accent = colors.accent;
                panel
                    .overflow_hidden()
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |_, _, window, _| {
                                let frame = layout.borrow();
                                if let Some(target) = frame.destination(&marker_drag, view) {
                                    window.paint_quad(gpui::fill(target.marker, accent));
                                }
                                let Some((scroll, delta)) = frame.edge_scroll(&scroll, pos) else {
                                    return;
                                };
                                window.on_next_frame(move |_, cx| {
                                    let _ = workspace.update(cx, |ws, cx| {
                                        if ws
                                            .kanban_drag
                                            .as_ref()
                                            .is_some_and(|d| d.moving && d.position == pos)
                                        {
                                            let mut offset = scroll.offset();
                                            let max = scroll.max_offset();
                                            offset.x = (offset.x + delta.x).clamp(-max.x, px(0.));
                                            offset.y = (offset.y + delta.y).clamp(-max.y, px(0.));
                                            if offset != scroll.offset() {
                                                scroll.set_offset(offset);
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
                        Self::card_face(&board, &drag.card.data, true, cx)
                            .absolute()
                            .left(origin.x)
                            .top(origin.y)
                            .flex_none()
                            .w(rect.size.width)
                            .h(rect.size.height)
                            .text_size(px(13.))
                            .shadow(cx.theme().elevation(Elevation::Floating)),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(trash.left() - view.left())
                            .top(trash.top() - view.top())
                            .debug_selector(|| "kanban-trash".into())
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
}
