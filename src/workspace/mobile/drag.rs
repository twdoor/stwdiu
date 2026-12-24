use stwdiu_ui::surfaces::{page_radius, paper_shadows};
use stwdiu_ui::layout::column;
use stwdiu_ui::layout::icon;
use stwdiu_ui::layout::row;
use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

use stwdiu_ui::icons::IconName;
use stwdiu_ui::theme::ActiveTheme;
use gpui::{
    AnyElement, Bounds, Context, DispatchPhase, LongPressEvent, Pixels, Point, ScrollEvent,
    ScrollHandle, Task, TouchDragEvent, TouchPhase, Window, canvas, div, point, prelude::*, px,
};

use super::Workspace;
use crate::{
    outline::OutlineDrop,
    workspace::{
        library::LibraryMenu,
        outline_view::outline_drop_placement,
    },
};

const EDGE_ZONE: f32 = 44.;
const EDGE_MIN_STEP: f32 = 6.;
const EDGE_MAX_STEP: f32 = 18.;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum TouchDragItem {
    OutlineSection {
        slot: usize,
        path: PathBuf,
        index: usize,
        label: String,
    },
    Chapter {
        slot: usize,
        book: PathBuf,
        index: usize,
        title: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum TouchDropTarget {
    OutlineRow {
        slot: usize,
        path: PathBuf,
        index: usize,
        placement: OutlineDrop,
        label: String,
    },
    ChapterRow {
        slot: usize,
        book: PathBuf,
        index: usize,
    },
}

struct DragSource {
    bounds: Bounds<Pixels>,
    item: TouchDragItem,
    immediate: bool,
    scroll: ScrollHandle,
}

struct DropSlot {
    bounds: Bounds<Pixels>,
    target: TouchDropTarget,
}

struct BookHoldTarget {
    bounds: Bounds<Pixels>,
    path: PathBuf,
    scroll: ScrollHandle,
}

#[derive(Default)]
struct TouchDragFrame {
    sources: Vec<DragSource>,
    targets: Vec<DropSlot>,
    book_holds: Vec<BookHoldTarget>,
}

struct ActiveTouchDrag {
    item: TouchDragItem,
    position: Point<Pixels>,
    from_long_press: bool,
    hovered: Option<TouchDropTarget>,
    scroll: ScrollHandle,
    edge_scroll: Option<Task<()>>,
}

#[derive(Default)]
pub(in crate::workspace) struct TouchDragState {
    frame: Rc<RefCell<TouchDragFrame>>,
    active: Option<ActiveTouchDrag>,
}

impl TouchDragState {
    pub(super) fn begin_frame(&self) {
        let mut frame = self.frame.borrow_mut();
        frame.sources.clear();
        frame.targets.clear();
        frame.book_holds.clear();
    }

    pub(super) fn cancel(&mut self) {
        self.active = None;
    }

    fn hit_target(&self, item: &TouchDragItem, at: Point<Pixels>) -> Option<TouchDropTarget> {
        let frame = self.frame.borrow();
        match item {
            TouchDragItem::OutlineSection {
                slot: dragged_slot,
                path: dragged_path,
                index: dragged_index,
                ..
            } => {
                let direct = frame.targets.iter().rev().find_map(|slot| {
                    if let TouchDropTarget::OutlineRow {
                        slot: s,
                        path,
                        index,
                        label,
                        ..
                    } = &slot.target
                        && s == dragged_slot
                        && path == dragged_path
                        && index != dragged_index
                        && slot.bounds.contains(&at)
                    {
                        let placement = outline_drop_placement(at, slot.bounds);
                        Some(TouchDropTarget::OutlineRow {
                            slot: *s,
                            path: path.clone(),
                            index: *index,
                            placement,
                            label: label.clone(),
                        })
                    } else {
                        None
                    }
                });
                if direct.is_some() {
                    return direct;
                }
                // Dragging below the last row snaps cleanly to "After" the final section.
                frame.targets.iter().rev().find_map(|slot| {
                    if let TouchDropTarget::OutlineRow {
                        slot: s,
                        path,
                        index,
                        label,
                        ..
                    } = &slot.target
                        && s == dragged_slot
                        && path == dragged_path
                        && index != dragged_index
                        && at.y >= slot.bounds.bottom()
                    {
                        Some(TouchDropTarget::OutlineRow {
                            slot: *s,
                            path: path.clone(),
                            index: *index,
                            placement: OutlineDrop::After,
                            label: label.clone(),
                        })
                    } else {
                        None
                    }
                })
            }
            TouchDragItem::Chapter {
                slot: dragged_slot,
                book: dragged_book,
                index: dragged_index,
                ..
            } => frame.targets.iter().rev().find_map(|slot| {
                if let TouchDropTarget::ChapterRow {
                    slot: s,
                    book,
                    index,
                } = &slot.target
                    && s == dragged_slot
                    && book == dragged_book
                    && index != dragged_index
                    && slot.bounds.contains(&at)
                {
                    Some(slot.target.clone())
                } else {
                    None
                }
            }),
        }
    }
}

fn edge_scroll_delta(y: Pixels, viewport: Bounds<Pixels>) -> Pixels {
    if viewport.size.height <= px(0.) {
        return px(0.);
    }
    let top_dist = f32::from(y - viewport.top());
    let bottom_dist = f32::from(viewport.bottom() - y);
    if top_dist < EDGE_ZONE {
        let ratio = ((EDGE_ZONE - top_dist) / EDGE_ZONE).clamp(0., 1.);
        px(EDGE_MIN_STEP + (EDGE_MAX_STEP - EDGE_MIN_STEP) * ratio)
    } else if bottom_dist < EDGE_ZONE {
        let ratio = ((EDGE_ZONE - bottom_dist) / EDGE_ZONE).clamp(0., 1.);
        px(-(EDGE_MIN_STEP + (EDGE_MAX_STEP - EDGE_MIN_STEP) * ratio))
    } else {
        px(0.)
    }
}

impl Workspace {
    pub(in crate::workspace) fn touch_book_hold(
        &self,
        path: PathBuf,
        scroll: ScrollHandle,
    ) -> Option<AnyElement> {
        let frame = self.mobile.as_ref()?.touch_drag.frame.clone();
        Some(
            canvas(
                |_, _, _| (),
                move |bounds, (), _, _| {
                    if bounds.size.width > px(0.) && bounds.size.height > px(0.) {
                        frame.borrow_mut().book_holds.push(BookHoldTarget {
                            bounds,
                            path: path.clone(),
                            scroll: scroll.clone(),
                        });
                    }
                },
            )
            .absolute()
            .inset_0()
            .into_any_element(),
        )
    }

    pub(in crate::workspace) fn touch_drag_source(
        &self,
        item: TouchDragItem,
        immediate: bool,
        scroll: ScrollHandle,
    ) -> Option<AnyElement> {
        let frame = self.mobile.as_ref()?.touch_drag.frame.clone();
        Some(
            canvas(
                |_, _, _| (),
                move |bounds, (), _, _| {
                    if bounds.size.width > px(0.) && bounds.size.height > px(0.) {
                        frame.borrow_mut().sources.push(DragSource {
                            bounds,
                            item: item.clone(),
                            immediate,
                            scroll: scroll.clone(),
                        });
                    }
                },
            )
            .absolute()
            .inset_0()
            .into_any_element(),
        )
    }

    pub(in crate::workspace) fn touch_drop_target(
        &self,
        target: TouchDropTarget,
    ) -> Option<AnyElement> {
        let frame = self.mobile.as_ref()?.touch_drag.frame.clone();
        Some(
            canvas(
                |_, _, _| (),
                move |bounds, (), _, _| {
                    if bounds.size.width > px(0.) && bounds.size.height > px(0.) {
                        frame.borrow_mut().targets.push(DropSlot {
                            bounds,
                            target: target.clone(),
                        });
                    }
                },
            )
            .absolute()
            .inset_0()
            .into_any_element(),
        )
    }

    pub(in crate::workspace) fn active_touch_outline_from(
        &self,
        slot: usize,
        path: &std::path::Path,
    ) -> Option<usize> {
        let active = self.mobile.as_ref()?.touch_drag.active.as_ref()?;
        match &active.item {
            TouchDragItem::OutlineSection {
                slot: s,
                path: p,
                index,
                ..
            } if *s == slot && p.as_path() == path => Some(*index),
            _ => None,
        }
    }

    pub(in crate::workspace) fn is_touch_dragging(
        &self,
        matches: impl FnOnce(&TouchDragItem) -> bool,
    ) -> bool {
        self.mobile
            .as_ref()
            .and_then(|phone| phone.touch_drag.active.as_ref())
            .is_some_and(|drag| matches(&drag.item))
    }

    fn touch_drag_blocked(&self) -> bool {
        self.context_menu.is_some()
            || self.image_preview.is_some()
            || self.creation_fields.picker.is_some()
            || self.settings_picker.is_some()
            || self.phone().loading
    }

    fn open_held_book_menu(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.touch_drag_blocked() {
            return false;
        }
        let path = {
            let frame = self.phone().touch_drag.frame.borrow();
            frame.book_holds.iter().rev().find_map(|target| {
                if !target.bounds.contains(&at) {
                    return None;
                }
                let viewport = target.scroll.bounds();
                if viewport.size.height > px(0.) && !viewport.contains(&at) {
                    return None;
                }
                Some(target.path.clone())
            })
        };
        let Some(path) = path else {
            return false;
        };
        if self.session.vaults.iter().any(|h| h.path == path) {
            self.show_library_menu(LibraryMenu::Book(path), at, window, cx);
        } else {
            self.confirm_mobile_forget(&path);
            cx.notify();
        }
        true
    }

    fn start_touch_drag(
        &mut self,
        at: Point<Pixels>,
        from_long_press: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.touch_drag_blocked() {
            return false;
        }
        let found = {
            let frame = self.phone().touch_drag.frame.borrow();
            frame.sources.iter().rev().find_map(|source| {
                let matches_mode = if from_long_press {
                    !source.immediate
                } else {
                    source.immediate
                };
                if !matches_mode || !source.bounds.contains(&at) {
                    return None;
                }
                let viewport = source.scroll.bounds();
                if viewport.size.height > px(0.) && !viewport.contains(&at) {
                    return None;
                }
                Some((source.item.clone(), source.scroll.clone()))
            })
        };
        let Some((item, scroll)) = found else {
            return false;
        };
        if from_long_press {
            window.capture_long_press(&cx.entity());
        }
        self.phone_mut().touch_drag.active = Some(ActiveTouchDrag {
            item,
            position: at,
            from_long_press,
            hovered: None,
            scroll,
            edge_scroll: None,
        });
        cx.notify();
        true
    }

    fn sync_touch_drop_preview(
        &mut self,
        item: &TouchDragItem,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        match item {
            TouchDragItem::OutlineSection {
                slot,
                path,
                index: from,
                label,
            } => {
                // Keep the live ghost rock-steady while the finger sits over the ghost itself.
                if self
                    .outline_ghost_bounds
                    .borrow()
                    .is_some_and(|bounds| bounds.contains(&at))
                    && self.outline_drop.is_some()
                {
                    return;
                }
                if let Some(TouchDropTarget::OutlineRow {
                    slot: s,
                    path: p,
                    index: to,
                    placement,
                    label: target_label,
                }) = self.phone().touch_drag.hit_target(item, at)
                    && s == *slot
                    && p == *path
                {
                    if self.preview_outline_drop(
                        s,
                        &p,
                        *from,
                        to,
                        placement,
                        label.clone(),
                        target_label.clone(),
                        cx,
                    ) {
                        if let Some(active) = &mut self.phone_mut().touch_drag.active {
                            active.hovered = Some(TouchDropTarget::OutlineRow {
                                slot: s,
                                path: p,
                                index: to,
                                placement,
                                label: target_label,
                            });
                        }
                    }
                }
            }
            TouchDragItem::Chapter {
                slot,
                book,
                index: from,
                title,
            } => {
                if self
                    .chapter_ghost_bounds
                    .borrow()
                    .is_some_and(|bounds| bounds.contains(&at))
                    && self.chapter_drop.is_some()
                {
                    return;
                }
                if let Some(TouchDropTarget::ChapterRow {
                    slot: s,
                    book: b,
                    index: to,
                }) = self.phone().touch_drag.hit_target(item, at)
                    && s == *slot
                    && b == *book
                {
                    self.preview_chapter_drop(s, &b, *from, to, title.clone(), cx);
                    if let Some(active) = &mut self.phone_mut().touch_drag.active {
                        active.hovered = Some(TouchDropTarget::ChapterRow {
                            slot: s,
                            book: b,
                            index: to,
                        });
                    }
                }
            }
        }
    }

    fn move_touch_drag(
        &mut self,
        phase: TouchPhase,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match phase {
            TouchPhase::Started | TouchPhase::Moved => {
                let item = match &self.phone().touch_drag.active {
                    Some(active) => active.item.clone(),
                    None => return,
                };
                if let Some(active) = &mut self.phone_mut().touch_drag.active {
                    active.position = at;
                }
                self.sync_touch_drop_preview(&item, at, cx);
                self.ensure_drag_edge_scroll(cx);
                cx.notify();
            }
            TouchPhase::Ended => {
                let active = self.phone_mut().touch_drag.active.take();
                let outline_preview = self.outline_drop.take();
                let chapter_preview = self.chapter_drop.take();
                *self.outline_ghost_bounds.borrow_mut() = None;
                *self.chapter_ghost_bounds.borrow_mut() = None;
                if let Some(active) = active {
                    match active.item {
                        TouchDragItem::OutlineSection {
                            slot,
                            path,
                            index: from,
                            ..
                        } => {
                            if let Some(preview) = outline_preview
                                && preview.slot == slot
                                && preview.path == path
                                && preview.from == from
                                && self.panes[slot].document() == Some(path.as_path())
                                && self.flush_inline(cx)
                            {
                                self.move_outline_branch(
                                    slot,
                                    from,
                                    preview.to,
                                    preview.placement,
                                    cx,
                                );
                            }
                        }
                        TouchDragItem::Chapter {
                            slot,
                            book,
                            index: from,
                            ..
                        } => {
                            if let Some(preview) = chapter_preview
                                && preview.slot == slot
                                && preview.book == book
                                && preview.from == from
                                && from != preview.to
                                && self.panes[slot].document() == Some(book.as_path())
                            {
                                self.reorder_chapter(slot, from, preview.to, window, cx);
                            }
                        }
                    }
                }
                cx.notify();
            }
            TouchPhase::Cancelled => {
                self.phone_mut().touch_drag.cancel();
                self.clear_outline_drop(cx);
                self.clear_chapter_drop(cx);
                cx.notify();
            }
        }
    }

    fn tick_drag_edge_scroll(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(active) = &self.phone().touch_drag.active else {
            return false;
        };
        let viewport = active.scroll.bounds();
        let delta = edge_scroll_delta(active.position.y, viewport);
        if delta == px(0.) {
            if let Some(active) = &mut self.phone_mut().touch_drag.active {
                active.edge_scroll = None;
            }
            return false;
        }
        let max_y = active.scroll.max_offset().y;
        let next_y = (active.scroll.offset().y + delta).clamp(-max_y, px(0.));
        if next_y == active.scroll.offset().y {
            return true;
        }
        active
            .scroll
            .set_offset(point(active.scroll.offset().x, next_y));
        let item = active.item.clone();
        let pos = active.position;
        self.sync_touch_drop_preview(&item, pos, cx);
        cx.notify();
        true
    }

    fn ensure_drag_edge_scroll(&mut self, cx: &mut Context<Self>) {
        if self
            .phone()
            .touch_drag
            .active
            .as_ref()
            .is_none_or(|drag| drag.edge_scroll.is_some())
        {
            return;
        }
        if !self.tick_drag_edge_scroll(cx) {
            return;
        }
        let task = cx.spawn(async move |view, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(16))
                .await;
            let keep = view
                .update(cx, |view, cx| view.tick_drag_edge_scroll(cx))
                .unwrap_or(false);
            if !keep {
                break;
            }
        });
        if let Some(active) = &mut self.phone_mut().touch_drag.active {
            active.edge_scroll = Some(task);
        }
    }

    pub(super) fn touch_drag_layer(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let workspace = cx.weak_entity();
        let listeners = canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                let drag_view = workspace.clone();
                window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let _ = drag_view.update(cx, |view, cx| {
                        if event.phase == TouchPhase::Started {
                            if !window.default_prevented()
                                && view.start_touch_drag(event.start_position, false, window, cx)
                            {
                                window.prevent_default();
                                cx.stop_propagation();
                            }
                        } else if view
                            .phone()
                            .touch_drag
                            .active
                            .as_ref()
                            .is_some_and(|drag| !drag.from_long_press)
                        {
                            view.move_touch_drag(event.phase, event.position, window, cx);
                            window.prevent_default();
                            cx.stop_propagation();
                        }
                    });
                });
                let scroll_view = workspace.clone();
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let _ = scroll_view.update(cx, |view, cx| {
                        view.handle_mobile_scroll(event, window, cx);
                    });
                });
                let hold_view = workspace.clone();
                window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let _ = hold_view.update(cx, |view, cx| {
                        if event.phase == TouchPhase::Started {
                            if !window.default_prevented()
                                && (view.open_held_book_menu(event.start_position, window, cx)
                                    || view.start_touch_drag(
                                        event.start_position,
                                        true,
                                        window,
                                        cx,
                                    ))
                            {
                                window.prevent_default();
                                cx.stop_propagation();
                            }
                        } else if view
                            .phone()
                            .touch_drag
                            .active
                            .as_ref()
                            .is_some_and(|drag| drag.from_long_press)
                        {
                            view.move_touch_drag(event.phase, event.position, window, cx);
                            window.prevent_default();
                            cx.stop_propagation();
                        }
                    });
                });
            },
        )
        .absolute()
        .inset_0();

        let preview = self.phone().touch_drag.active.as_ref().map(|drag| {
            let viewport = window.viewport_size();
            let colors = &cx.theme().colors;
            let (TouchDragItem::OutlineSection { label, .. }
            | TouchDragItem::Chapter { title: label, .. }) = &drag.item;
            let hint = match &drag.hovered {
                Some(TouchDropTarget::OutlineRow {
                    placement,
                    label: target,
                    ..
                }) => Some(match placement {
                    OutlineDrop::Before => format!("Before {target}"),
                    OutlineDrop::Inside => format!("Nest inside {target}"),
                    OutlineDrop::After => format!("After {target}"),
                }),
                _ => None,
            };
            let pill_width = px(260.).min((viewport.width - px(32.)).max(px(120.)));
            let left = (drag.position.x - pill_width / 2.)
                .clamp(px(16.), (viewport.width - pill_width - px(16.)).max(px(16.)));
            let top = (drag.position.y - px(if hint.is_some() { 68. } else { 52. }))
                .clamp(px(16.), (viewport.height - px(76.)).max(px(16.)));
            row()
                .absolute()
                .left(left)
                .top(top)
                .w(pill_width)
                .px_3()
                .py_2()
                .gap_2()
                .rounded(page_radius(cx))
                .bg(colors.sunken)
                .shadow(paper_shadows(cx).into())
                .child(icon(IconName::GripVertical, colors.accent))
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(colors.fg)
                                .child(label.clone()),
                        )
                        .children(hint.map(|hint| {
                            div()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(colors.accent)
                                .child(hint)
                        })),
                )
        });

        div()
            .absolute()
            .inset_0()
            .child(listeners)
            .children(preview)
    }
}
