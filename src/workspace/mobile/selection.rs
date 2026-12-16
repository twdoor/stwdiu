use std::ops::Range;

use ely_core::theme::ActiveTheme;
use gpui::{
    Bounds, Context, DispatchPhase, LongPressEvent, Pixels, Point, TouchDragEvent, TouchPhase,
    canvas, fill, point, prelude::*, px, size,
};

use super::Workspace;
use crate::workspace::{editor::Editor, markdown_view::click_selection};

pub(super) struct Drag {
    original: Range<usize>,
    // A held word extends in either direction. A handle keeps the opposite
    // endpoint fixed, even when the finger crosses over it.
    anchor: Range<usize>,
    adjustment: Point<Pixels>,
}

impl Drag {
    fn range(&self, at: usize) -> Range<usize> {
        self.anchor.start.min(at)..self.anchor.end.max(at)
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
                            field.bounds_for(offset)
                        };
                        let Some(caret) = caret else { continue };
                        let center =
                            point(caret.left() + px(6.) * direction, caret.bottom() + px(7.));
                        if !viewport.contains(&center) {
                            continue;
                        }
                        window.paint_quad(fill(
                            Bounds::new(caret.origin, size(px(1.5), caret.size.height + px(6.))),
                            color,
                        ));
                        window.paint_quad(
                            fill(
                                Bounds::new(center - point(px(7.), px(7.)), size(px(14.), px(14.))),
                                color,
                            )
                            .corner_radii(px(7.)),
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
                                    (at.x - center.x).abs() <= px(20.)
                                        && (at.y - center.y).abs() <= px(20.)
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
                            if !viewport.contains(&event.start_position) {
                                return;
                            }
                            let Some(at) = view.selection_offset(event.start_position, cx) else {
                                return;
                            };
                            let editor = view.panes[0].editor().unwrap();
                            let field = editor.input.read(cx);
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
            field.offset_for_point(at)
        };
        let text = field.text();
        Some(text.floor_char_boundary(offset.clamp(self.mobile_body_start(cx), text.len())))
    }

    fn move_selection(
        &mut self,
        phase: TouchPhase,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = &self.phone().drag else {
            return;
        };
        let Some(editor) = self.panes[0].editor() else {
            return;
        };
        let at = position + drag.adjustment;
        let selection = match phase {
            TouchPhase::Moved => {
                let Some(offset) = self.selection_offset(at, cx) else {
                    return;
                };
                let scroll = &self.panes[0].scroll;
                let viewport = scroll.bounds();
                let delta = if at.y < viewport.top() + px(16.) {
                    px(12.)
                } else if at.y > viewport.bottom() - px(16.) {
                    px(-12.)
                } else {
                    px(0.)
                };
                if delta != px(0.) {
                    scroll.set_offset(scroll.offset() + point(px(0.), delta));
                }
                drag.range(offset)
            }
            TouchPhase::Cancelled => drag.original.clone(),
            TouchPhase::Ended => self.selection_offset(at, cx).map_or_else(
                || editor.input.read(cx).selection(),
                |offset| drag.range(offset),
            ),
            TouchPhase::Started => return,
        };
        let selected = !selection.is_empty();
        editor
            .input
            .update(cx, |input, cx| input.select(selection, cx));
        if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            self.phone_mut().drag = None;
            if phase == TouchPhase::Ended && selected {
                self.phone_mut().edit_tools = true;
            }
        }
        cx.notify();
    }
}
