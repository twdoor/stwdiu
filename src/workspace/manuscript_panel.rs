use stwdiu_ui::surfaces::{Cutout, PanelOrigin, Reveal, content_opacity, page_radius};
use stwdiu_ui::layout::column;
use std::{path::Path, time::Duration};

use gpui::{
    App, Bounds, Context, Div, MouseButton, MouseMoveEvent, Pixels, Point, ScrollHandle, Task,
    Window, canvas, div, prelude::*, px,
};

use super::{
    Form, Workspace,
    documents::SidePanel,
    view::{PAGE_INSET, WRITING_TOOLS_HEIGHT},
};
use crate::vault::{Chapter, Vault};

const EDGE_WIDTH: f32 = 14.;
const OPEN_DELAY: Duration = Duration::from_millis(270);
const EXIT_DELAY: Duration = Duration::from_millis(160);
const ADD_PANEL_WIDTH: f32 = 268.;
const ADD_PANEL_HEIGHT: f32 = 62.;
const ADD_HOVER_HEIGHT: f32 = 36.;

struct ChapterAnchor {
    y: f32,
    below_header: bool,
}

fn at_manuscript_end(scroll: &ScrollHandle) -> bool {
    scroll.bounds().size.height > px(0.) && scroll.max_offset().y + scroll.offset().y <= px(0.5)
}

// Schedule only the panel's next frame. The manuscript itself stays cached.
pub(super) struct PanelFrame;

impl gpui::Render for PanelFrame {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity_id();
        canvas(
            |_, _, _| (),
            move |_, _, window, _| window.on_next_frame(move |_, cx| cx.notify(entity)),
        )
        .absolute()
        .size_0()
    }
}

#[derive(Default)]
pub(super) struct ManuscriptPanel {
    edge: PanelOrigin,
    reveal: Reveal,
    add_hovered: bool,
    anchor: Option<ChapterAnchor>,
    pending: Option<(Point<Pixels>, Task<()>)>,
    leave: Option<Task<()>>,
    pub(super) scroll: ScrollHandle,
    pub(super) selected: usize,
    pub(super) return_to_list: bool,
    closing: Option<Form>,
}

impl ManuscriptPanel {
    pub(super) fn dismiss(&mut self, closing: Option<Form>, cx: &App) {
        self.pending = None;
        self.leave = None;
        self.add_hovered = false;
        if self.reveal.set(false, cx) {
            self.closing = closing;
        }
    }

    fn enter(&mut self, edge: PanelOrigin, anchor: Option<ChapterAnchor>, cx: &App) -> bool {
        self.leave = None;
        self.pending = None;
        self.closing = None;
        if self.edge != edge {
            *self = Self {
                edge,
                add_hovered: edge == PanelOrigin::Bottom && self.add_hovered,
                ..Self::default()
            };
        }
        if !self.reveal.open && !self.reveal.position(cx).1 {
            self.anchor = anchor;
        }
        self.reveal.set(true, cx)
    }

    pub(super) fn select(&mut self, index: usize) {
        self.selected = index;
        if index == 0 {
            self.scroll.set_offset(Default::default());
        } else {
            self.scroll.scroll_to_item(index);
        }
    }
}

impl Form {
    pub(super) fn manuscript_action(self) -> bool {
        matches!(
            self,
            Self::Contents
                | Self::NewChapter
                | Self::Attach(None)
                | Self::RelinkChapter(_)
                | Self::LinkOutline
                | Self::AssignOutlineRow(_)
        )
    }
}

impl Workspace {
    pub(super) fn manuscript_document(&self, slot: usize) -> Option<&Path> {
        let path = self.panes[slot].document()?;
        let entry = self.vault.as_ref()?.entries.get(path)?;
        (self.templates.view(entry) == crate::templates::DocumentView::Manuscript).then_some(path)
    }

    pub(super) fn is_manuscript(&self, slot: usize) -> bool {
        self.manuscript_document(slot)
            .is_some_and(|path| !self.panes[slot].editors.contains_key(path))
    }

    pub(super) fn is_chapter_form(&self, slot: usize, form: Form) -> bool {
        form.manuscript_action()
            && (self.mobile.is_none() || matches!(form, Form::Contents | Form::AssignOutlineRow(_)))
            && self.is_manuscript(slot)
    }

    pub(super) fn chapter_form(&self) -> Option<(usize, Form)> {
        self.form
            .filter(|&(slot, form)| self.is_chapter_form(slot, form))
    }

    // Keep painting the current step while the cutout shrinks. Showing the
    // chapter list here would change both its contents and height on dismissal.
    pub(super) fn visible_chapter_form(&self, slot: usize) -> Option<Form> {
        self.chapter_form()
            .filter(|(owner, _)| *owner == slot)
            .map(|(_, form)| form)
            .or_else(|| {
                self.panes[slot]
                    .manuscript_panel
                    .closing
                    .filter(|_| self.mobile.is_none())
            })
    }

    fn current_chapter_index(&self, slot: usize) -> usize {
        let pane = &self.panes[slot];
        pane.selected_editor
            .as_ref()
            .and_then(|path| {
                self.vault
                    .as_ref()?
                    .chapters(pane.document()?)
                    .iter()
                    .position(|chapter| chapter.path.as_ref() == Some(path))
            })
            .unwrap_or(0)
    }

    fn reveal_chapters(&mut self, slot: usize, anchor: Option<f32>, cx: &App) {
        let index = self.current_chapter_index(slot);
        let motion = &mut self.panes[slot].manuscript_panel;
        let anchor = anchor.map(|y| ChapterAnchor {
            y,
            below_header: self.tools.visible(),
        });
        if motion.enter(PanelOrigin::Left, anchor, cx) {
            // Before the first layout the scroll handle has no viewport yet.
            // Start two rows above the active chapter and let layout clamp at the end.
            motion.selected = index;
            let offset = index.saturating_sub(2) as f32 * super::chapter_navigator::ROW;
            motion.scroll.set_offset(gpui::point(px(0.), -px(offset)));
        }
    }

    pub(super) fn pin_chapters(&mut self, slot: usize, cx: &mut Context<Self>) {
        self.active = slot;
        self.sidebar.drawer = false;
        self.panes[slot].set_panel(Some(SidePanel::Chapters));
        self.reveal_chapters(slot, None, cx);
        cx.notify();
    }

    pub(super) fn hide_chapters(&mut self, slot: usize, cx: &mut Context<Self>) {
        let closing = self.chapter_form().filter(|(owner, _)| *owner == slot);
        let pane = &mut self.panes[slot];
        if pane.panel == Some(SidePanel::Chapters) {
            pane.panel = None;
        }
        pane.manuscript_panel
            .dismiss(closing.map(|(_, form)| form), cx);
        cx.notify();
    }

    pub(super) fn close_chapters(
        &mut self,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.chapter_form().is_some_and(|(owner, _)| owner == slot) {
            self.close_form(window, cx);
        } else {
            self.hide_chapters(slot, cx);
            self.focus_pane(slot, window, cx);
        }
    }

    pub(super) fn dismiss_chapter_hover(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let hovered = self
            .visible_slots()
            .find(|&slot| self.panes[slot].manuscript_panel.reveal.open);
        if let Some(slot) = hovered {
            if self.panes[slot].panel == Some(SidePanel::Chapters) {
                self.close_chapters(slot, window, cx);
            } else {
                self.hide_chapters(slot, cx);
            }
        }
        hovered.is_some()
    }

    fn can_hover_chapters(&self, slot: usize) -> bool {
        self.form.is_none()
            && self.closing_form.is_none()
            && self.context_menu.is_none()
            && self.image_preview.is_none()
            && !self.sidebar.drawer
            && self.panes[slot].panel.is_none()
            && self.is_manuscript(slot)
            && self.visible_slots().contains(&slot)
    }

    fn wait_for_chapters(
        &mut self,
        slot: usize,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.pressed_button.is_some() || cx.has_active_drag() || !self.can_hover_chapters(slot)
        {
            self.panes[slot].manuscript_panel.pending = None;
            return;
        }
        let position = event.position;
        let panel = &mut self.panes[slot].manuscript_panel;
        panel.leave = None;
        if panel.reveal.open
            || panel
                .pending
                .as_ref()
                .is_some_and(|(old, _)| (*old - position).magnitude() < 5.)
        {
            return;
        }
        let timer = cx.spawn_in(window, async move |view, cx| {
            cx.background_executor().timer(OPEN_DELAY).await;
            let _ = view.update_in(cx, |view, window, cx| {
                let pane = &mut view.panes[slot];
                pane.manuscript_panel.pending = None;
                let here = window.mouse_position();
                let bounds = pane.scroll.bounds();
                if !cx.has_active_drag()
                    && view.can_hover_chapters(slot)
                    && here.y >= bounds.top()
                    && here.y <= bounds.bottom()
                    && here.x
                        >= bounds.left()
                            - px(if slot == view.visible_slots().start {
                                PAGE_INSET
                            } else {
                                0.
                            })
                    && here.x <= bounds.left() + px(EDGE_WIDTH)
                    && (here - position).magnitude() < 5.
                {
                    view.reveal_chapters(slot, Some(f32::from(here.y - bounds.top())), cx);
                    cx.notify();
                }
            });
        });
        panel.pending = Some((position, timer));
    }

    fn leave_chapters(&mut self, slot: usize, window: &mut Window, cx: &mut Context<Self>) {
        let pane = &mut self.panes[slot];
        let motion = &mut pane.manuscript_panel;
        motion.pending = None;
        if !motion.reveal.open
            || motion.edge != PanelOrigin::Left
            || pane.panel.is_some()
            || cx.has_active_drag()
        {
            return;
        }
        motion.leave = Some(cx.spawn_in(window, async move |view, cx| {
            cx.background_executor().timer(EXIT_DELAY).await;
            let _ = view.update(cx, |view, cx| {
                if view.can_hover_chapters(slot)
                    && !cx.has_active_drag()
                    && view.panes[slot].manuscript_panel.edge == PanelOrigin::Left
                {
                    view.hide_chapters(slot, cx);
                }
            });
        }));
    }

    pub(super) fn manuscript_panel(
        &self,
        slot: usize,
        book: &Path,
        chapters: &[Chapter],
        vault: &Vault,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let pane = &self.panes[slot];
        let motion = &pane.manuscript_panel;
        let (position, animating) = motion.reveal.position(cx);
        let visible = motion.edge == PanelOrigin::Left && (motion.reveal.open || animating);
        let pinned = pane.panel == Some(SidePanel::Chapters);
        let gutter = if slot == self.visible_slots().start {
            PAGE_INSET
        } else {
            0.
        };
        let edge = column()
            .id(("chapter-edge", slot))
            .absolute()
            .left(-px(gutter))
            .debug_selector(move || format!("manuscript-panel-edge-left-{slot}"))
            .on_hover(cx.listener(move |view, inside: &bool, window, cx| {
                if *inside {
                    view.panes[slot].manuscript_panel.leave = None;
                } else {
                    view.leave_chapters(slot, window, cx);
                }
            }))
            .on_mouse_exit(
                cx.listener(move |view, _, window, cx| view.leave_chapters(slot, window, cx)),
            );
        if !visible {
            return edge
                .top_0()
                .bottom_0()
                .w(px(EDGE_WIDTH + gutter))
                .on_mouse_move(cx.listener(move |view, event, window, cx| {
                    view.wait_for_chapters(slot, event, window, cx);
                }))
                .into_any_element();
        }
        let viewport = pane.scroll.bounds().size;
        let inset = if self.tools.writing
            && motion
                .anchor
                .as_ref()
                .is_none_or(|anchor| anchor.below_header)
        {
            WRITING_TOOLS_HEIGHT
        } else {
            0.
        };
        let available = (f32::from(viewport.height) - inset).max(1.);
        let measure = self.appearance.layout.writing_width;
        let margin = (f32::from(viewport.width) - measure) / 2. + 4.;
        let width = if margin >= 240. {
            margin.min(316.)
        } else {
            296.
        };
        let width = width.min((f32::from(viewport.width) - 12.).max(1.));
        let outlines = vault.outlines(book);
        let writable = !vault.is_export(book);
        // Keep the entry point fixed as the user filters the list or opens a form.
        // The layout engine sizes the actual cutout to its contents.
        let rows = (chapters.len().max(1) + outlines.len()).min(10) as f32;
        let footer = if !writable {
            0.
        } else if width < 238. {
            78.
        } else {
            46.
        };
        let list_height = 54.
            + rows * super::chapter_navigator::ROW
            + footer
            + self.appearance.layout.corner_radius * 4.;
        let room = if self
            .visible_chapter_form(slot)
            .is_some_and(|form| form != Form::Contents)
        {
            list_height.max(345.)
        } else {
            list_height
        };
        let top = motion
            .anchor
            .as_ref()
            .map_or(inset, |anchor| anchor.y - list_height / 2.)
            .clamp(inset, (inset + available - room).max(inset));
        let panel = self.chapter_navigator(slot, chapters, outlines, width, writable, cx);
        edge.top(px(top))
            .w(px(width + gutter))
            .pl(px(gutter))
            .occlude()
            .on_mouse_move(cx.listener(move |view, _, _, _| {
                view.panes[slot].manuscript_panel.leave = None;
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |view, _, window, cx| {
                    // Dismiss on release so clicking the header toggle cannot reopen
                    // a panel that was already closed on mouse-down.
                    if pinned && view.context_menu.is_none() {
                        view.close_chapters(slot, window, cx);
                    } else {
                        view.leave_chapters(slot, window, cx);
                    }
                }),
            )
            .when(animating, |edge| {
                edge.child(self.panel_frames[slot].clone())
            })
            .child(
                Cutout::tracked(
                    PanelOrigin::Left,
                    position,
                    !motion.reveal.open,
                    column()
                        .w_full()
                        .max_h(px(inset + available - top))
                        .relative()
                        .overflow_hidden()
                        .debug_selector(move || format!("manuscript-panel-{slot}"))
                        .py(page_radius(cx))
                        .child(panel.opacity(content_opacity(position))),
                )
                .in_pane(slot, self.show_split()),
            )
            .into_any_element()
    }

    fn can_open_manuscript_add(&self, slot: usize) -> bool {
        self.can_hover_chapters(slot) && at_manuscript_end(&self.panes[slot].scroll)
    }

    pub(super) fn manuscript_add_edge(&self, slot: usize, cx: &Context<Self>) -> Div {
        let motion = &self.panes[slot].manuscript_panel;
        let (position, animating) = motion.reveal.position(cx);
        let bottom = motion.edge == PanelOrigin::Bottom;
        let open = bottom && motion.reveal.open;
        let visible = bottom && self.can_open_manuscript_add(slot) && (open || animating);
        let edge = column()
            .id(("manuscript-add-edge", slot))
            .debug_selector(move || format!("manuscript-add-edge-{slot}"))
            .relative()
            .w(px(ADD_PANEL_WIDTH))
            .max_w(gpui::relative(0.94))
            .h(px(if visible {
                if self.panes[slot].scroll.bounds().size.width * 0.94 < px(238.) {
                    ADD_PANEL_HEIGHT + 32.
                } else {
                    ADD_PANEL_HEIGHT
                }
            } else {
                ADD_HOVER_HEIGHT
            }))
            .on_hover(cx.listener(move |view, hovered: &bool, _, cx| {
                let allowed = !cx.has_active_drag() && view.can_open_manuscript_add(slot);
                let motion = &mut view.panes[slot].manuscript_panel;
                motion.add_hovered = *hovered;
                if *hovered && allowed {
                    motion.enter(PanelOrigin::Bottom, None, cx);
                } else if !hovered && motion.edge == PanelOrigin::Bottom {
                    motion.reveal.set(false, cx);
                }
                cx.notify();
            }))
            .on_mouse_exit(cx.listener(move |view, _, _, cx| {
                let panel = &mut view.panes[slot].manuscript_panel;
                panel.add_hovered = false;
                if panel.edge == PanelOrigin::Bottom && panel.reveal.set(false, cx) {
                    cx.notify();
                }
            }))
            .child(self.watch_manuscript_add(slot, open, cx))
            .when(visible && animating, |edge| {
                edge.child(self.panel_frames[slot].clone())
            })
            .when(visible, |edge| {
                edge.block_mouse_except_scroll().child(Cutout::tracked(
                    PanelOrigin::Bottom,
                    position,
                    !open,
                    column()
                        .size_full()
                        .justify_center()
                        .px_3()
                        .pt_2()
                        .debug_selector(move || format!("manuscript-add-popup-{slot}"))
                        .child(
                            self.chapter_buttons(
                                slot,
                                super::chapter_navigator::ChapterButtons::Bottom,
                                cx,
                            )
                            .opacity(content_opacity(position)),
                        ),
                ))
            });
        div()
            .absolute()
            .bottom_0()
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(edge)
    }

    fn watch_manuscript_add(
        &self,
        slot: usize,
        open: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let workspace = cx.weak_entity();
        let scroll = self.panes[slot].scroll.clone();
        let book = self.panes[slot].document().map(Path::to_owned);
        let blocked = !self.can_hover_chapters(slot);
        let hovered = self.panes[slot].manuscript_panel.add_hovered;
        canvas(
            move |bounds, window, cx| {
                // The scroll offset is current after the writing pane's layout.
                // Recheck it even when the pointer has not moved.
                let allowed = !blocked && at_manuscript_end(&scroll);
                let hover = Bounds::new(
                    gpui::point(bounds.left(), bounds.bottom() - px(ADD_HOVER_HEIGHT)),
                    gpui::size(bounds.size.width, px(ADD_HOVER_HEIGHT)),
                );
                let close = open && !allowed;
                let reveal = !open
                    && allowed
                    && hovered
                    && !cx.has_active_drag()
                    && hover.contains(&window.mouse_position());
                if close || reveal {
                    let workspace = workspace.clone();
                    let book = book.clone();
                    window.on_next_frame(move |window, cx| {
                        let _ = workspace.update(cx, |view, cx| {
                            let pane = &view.panes[slot];
                            if pane.document() != book.as_deref()
                                || pane
                                    .document()
                                    .is_some_and(|path| pane.editors.contains_key(path))
                            {
                                return;
                            }
                            let allowed = view.can_open_manuscript_add(slot);
                            let panel = &mut view.panes[slot].manuscript_panel;
                            let changed = if close {
                                !allowed
                                    && panel.edge == PanelOrigin::Bottom
                                    && panel.reveal.set(false, cx)
                            } else {
                                allowed
                                    && panel.add_hovered
                                    && !cx.has_active_drag()
                                    && hover.contains(&window.mouse_position())
                                    && panel.enter(PanelOrigin::Bottom, None, cx)
                            };
                            if changed {
                                cx.notify();
                            }
                        });
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }
}
