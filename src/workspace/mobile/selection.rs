use std::{ops::Range, time::Duration};

use stwdiu_ui::theme::ActiveTheme;
use gpui::{
    Bounds, Context, Corners, DispatchPhase, LongPressEvent, Pixels, Point, Task, TouchDragEvent,
    TouchPhase, canvas, fill, point, prelude::*, px, size,
};

use super::Workspace;
use crate::workspace::{editor::Editor, markdown_view::click_selection};

const EDGE_ZONE: f32 = 32.;
const EDGE_MIN_STEP: f32 = 6.;
const EDGE_MAX_STEP: f32 = 18.;

pub(super) struct Drag {
    original: Range<usize>,
    // A held word extends in either direction. A handle keeps the opposite
    // endpoint fixed, even when the finger crosses over it.
    anchor: Range<usize>,
    adjustment: Point<Pixels>,
    position: Point<Pixels>,
    edge_scroll: Option<Task<()>>,
}

impl Drag {
    fn range(&self, at: usize) -> Range<usize> {
        self.anchor.start.min(at)..self.anchor.end.max(at)
    }
}

fn edge_scroll_delta(y: Pixels, viewport: Bounds<Pixels>) -> Pixels {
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
    pub(super) fn selection_layer(
        &self,
        editor: &Editor,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let input = editor.input.clone();
        let visual = editor.visual.clone();
        let live = self
            .templates
            .view(&self.vault.as_ref().unwrap().entries[&editor.path])
            .live();
        let scroll = self.panes[0].scroll.clone();
        let workspace = cx.weak_entity();
        let color = cx.theme().colors.accent;
        let ring = cx.theme().colors.bg;
        canvas(
            |_, _, _| (),
            move |_, (), window, cx| {
                let viewport = scroll.bounds();
                let field = input.read(cx);
                let selection = field.selection();
                let mut handles = Vec::new();
                if field.focus().is_focused(window) && !selection.is_empty() {
                    for (offset, anchor, direction) in [
                        (selection.start, selection.end, -1.),
                        (selection.end, selection.start, 1.),
                    ] {
                        let caret = if live {
                            visual.caret(offset)
                        } else {
                            field.bounds_for(offset, cx)
                        };
                        let Some(caret) = caret else { continue };
                        let center =
                            point(caret.left() + px(7.) * direction, caret.bottom() + px(8.));
                        if !viewport.contains(&center) {
                            continue;
                        }
                        let radii = if direction < 0. {
                            Corners {
                                top_left: px(8.),
                                top_right: px(2.),
                                bottom_right: px(8.),
                                bottom_left: px(8.),
                            }
                        } else {
                            Corners {
                                top_left: px(2.),
                                top_right: px(8.),
                                bottom_right: px(8.),
                                bottom_left: px(8.),
                            }
                        };
                        window.paint_quad(fill(
                            Bounds::new(caret.origin, size(px(2.), caret.size.height + px(5.))),
                            color,
                        ));
                        window.paint_quad(
                            fill(
                                Bounds::new(center - point(px(8.), px(8.)), size(px(16.), px(16.))),
                                color,
                            )
                            .corner_radii(radii)
                            .border_color(ring)
                            .border_widths(px(1.5)),
                        );
                        handles.push((center, anchor, caret.center()));
                    }
                }

                // GPUI offers the contact to controls before committing to a pan.
                // Claim just the handle hit targets so normal swipes still scroll.
                let drag_view = workspace.clone();
                window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let _ = drag_view.update(cx, |view, cx| {
                        if event.phase == TouchPhase::Started {
                            let at = event.start_position;
                            let Some((_, anchor, caret)) = handles
                                .iter()
                                .filter(|(center, _, _)| {
                                    (at.x - center.x).abs() <= px(24.)
                                        && (at.y - center.y).abs() <= px(24.)
                                })
                                .min_by_key(|(center, _, _)| {
                                    (at.x - center.x).abs() + (at.y - center.y).abs()
                                })
                            else {
                                return;
                            };
                            view.phone_mut().drag = Some(Drag {
                                original: selection.clone(),
                                anchor: *anchor..*anchor,
                                adjustment: *caret - at,
                                position: at,
                                edge_scroll: None,
                            });
                            window.prevent_default();
                            cx.stop_propagation();
                        } else if view.phone().drag.is_some() {
                            view.move_selection(event.phase, event.position, cx);
                            cx.stop_propagation();
                        }
                    });
                });
                window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let _ = workspace.update(cx, |view, cx| {
                        if event.phase == TouchPhase::Started {
                            if view.phone().wiki_preview.is_some()
                                || !viewport.contains(&event.start_position)
                            {
                                return;
                            }
                            let Some(at) = view.selection_offset(event.start_position, cx) else {
                                return;
                            };
                            let editor = view.panes[0].editor().unwrap();
                            let field = editor.input.read(cx);
                            // Source-only views use TextInput's own layout.
                            if !live {
                                let text = field.text();
                                let hit = |range| {
                                    field
                                        .bounds_for_range(range, cx)
                                        .iter()
                                        .any(|rect| rect.contains(&event.start_position))
                                };
                                let url = view
                                    .vault
                                    .as_ref()
                                    .unwrap()
                                    .editor_references(&editor.path, text)
                                    .iter()
                                    .find(|mention| hit(mention.span.clone()))
                                    .map(|mention| mention.url())
                                    .or_else(|| {
                                        crate::vault::written_links(text)
                                            .into_iter()
                                            .find(|link| !link.wiki && hit(link.label_span.clone()))
                                            .map(|link| link.target)
                                    });
                                if let Some(url) = url {
                                    view.hold_link(&editor.path.clone(), &url, false, window, cx);
                                    window.prevent_default();
                                    cx.stop_propagation();
                                    return;
                                }
                            }
                            let word = click_selection(field.text(), at, 2);
                            let original = field.selection();
                            window.focus(&field.focus().clone(), cx);
                            editor.visual.reset_navigation();
                            editor
                                .input
                                .update(cx, |input, cx| input.select(word.clone(), cx));
                            let phone = view.phone_mut();
                            phone.drag = Some(Drag {
                                original,
                                anchor: word,
                                adjustment: Point::default(),
                                position: event.start_position,
                                edge_scroll: None,
                            });
                            window.capture_long_press(&view.panes[0].editor().unwrap().input);
                            window.prevent_default();
                            cx.notify();
                        } else if view.panes[0]
                            .editor()
                            .is_some_and(|e| window.has_long_press_capture(&e.input))
                        {
                            view.move_selection(event.phase, event.position, cx);
                        } else {
                            return;
                        }
                        cx.stop_propagation();
                    });
                });
            },
        )
        .absolute()
        .inset_0()
    }

    fn selection_offset(&self, at: Point<Pixels>, cx: &Context<Self>) -> Option<usize> {
        let editor = self.panes[0].editor()?;
        let field = editor.input.read(cx);
        let entry = &self.vault.as_ref()?.entries[&editor.path];
        let offset = if self.templates.view(entry).live() {
            editor.visual.offset(at)?
        } else {
            field.offset_for_point(at, cx)
        };
        let text = field.text();
        Some(text.floor_char_boundary(offset.clamp(self.mobile_body_start(cx), text.len())))
    }

    fn tick_selection_edge_scroll(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(drag) = &self.phone().drag else {
            return false;
        };
        let at = drag.position + drag.adjustment;
        let scroll = &self.panes[0].scroll;
        let viewport = scroll.bounds();
        let delta = edge_scroll_delta(at.y, viewport);
        if delta == px(0.) {
            if let Some(drag) = &mut self.phone_mut().drag {
                drag.edge_scroll = None;
            }
            return false;
        }
        let max_y = scroll.max_offset().y;
        let next_y = (scroll.offset().y + delta).clamp(-max_y, px(0.));
        if next_y == scroll.offset().y {
            return true;
        }
        scroll.set_offset(point(scroll.offset().x, next_y));
        if let Some(offset) = self.selection_offset(at, cx)
            && let Some(editor) = self.panes[0].editor()
            && let Some(drag) = &self.phone().drag
        {
            let range = drag.range(offset);
            editor
                .input
                .update(cx, |input, cx| input.select(range, cx));
        }
        cx.notify();
        true
    }

    fn ensure_edge_scroll(&mut self, cx: &mut Context<Self>) {
        if self
            .phone()
            .drag
            .as_ref()
            .is_none_or(|drag| drag.edge_scroll.is_some())
        {
            return;
        }
        let task = cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let keep_going = view
                    .update(cx, |view, cx| view.tick_selection_edge_scroll(cx))
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        });
        if let Some(drag) = &mut self.phone_mut().drag {
            drag.edge_scroll = Some(task);
        }
    }

    fn move_selection(
        &mut self,
        phase: TouchPhase,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = &mut self.phone_mut().drag else {
            return;
        };
        drag.position = position;
        let adjustment = drag.adjustment;
        let at = position + adjustment;
        let Some(editor) = self.panes[0].editor() else {
            return;
        };
        let selection = match phase {
            TouchPhase::Moved => {
                let Some(offset) = self.selection_offset(at, cx) else {
                    return;
                };
                let scroll = &self.panes[0].scroll;
                let viewport = scroll.bounds();
                let delta = edge_scroll_delta(at.y, viewport);
                if delta != px(0.) {
                    let max_y = scroll.max_offset().y;
                    let next_y = (scroll.offset().y + delta).clamp(-max_y, px(0.));
                    scroll.set_offset(point(scroll.offset().x, next_y));
                    self.ensure_edge_scroll(cx);
                } else if let Some(drag) = &mut self.phone_mut().drag {
                    drag.edge_scroll = None;
                }
                self.phone().drag.as_ref().unwrap().range(offset)
            }
            TouchPhase::Cancelled => self.phone().drag.as_ref().unwrap().original.clone(),
            TouchPhase::Ended => self.selection_offset(at, cx).map_or_else(
                || editor.input.read(cx).selection(),
                |offset| self.phone().drag.as_ref().unwrap().range(offset),
            ),
            TouchPhase::Started => return,
        };
        let selected = !selection.is_empty();
        if let Some(editor) = self.panes[0].editor() {
            editor
                .input
                .update(cx, |input, cx| input.select(selection, cx));
        }
        if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            self.phone_mut().drag = None;
            if phase == TouchPhase::Ended && selected {
                self.phone_mut().edit_tools = true;
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_scroll_ramps_smoothly_near_viewport_edges() {
        let viewport = Bounds::new(point(px(0.), px(100.)), size(px(360.), px(400.)));
        assert_eq!(edge_scroll_delta(px(300.), viewport), px(0.));
        let top_gentle = edge_scroll_delta(px(124.), viewport);
        let top_fast = edge_scroll_delta(px(100.), viewport);
        assert!(top_gentle > px(0.) && top_fast > top_gentle);
        let bottom_gentle = edge_scroll_delta(px(476.), viewport);
        let bottom_fast = edge_scroll_delta(px(500.), viewport);
        assert!(bottom_gentle < px(0.) && bottom_fast < bottom_gentle);
    }
}
