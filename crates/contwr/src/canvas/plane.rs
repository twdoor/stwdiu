use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, CursorStyle, ElementId, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, RenderOnce,
    ScrollDelta, ScrollEvent, Styled, Window, canvas, div,
};

use super::{Pinch, Viewport};

type OnViewport = Rc<dyn Fn(Viewport, &mut Window, &mut App)>;

#[derive(Default)]
struct DragState {
    dragging: bool,
    last: Point<Pixels>,
    pinch: Pinch,
}

/// An interactive pan-and-zoom canvas plane hosting arbitrary positioned layers.
#[derive(IntoElement)]
pub struct InfiniteCanvas {
    id: ElementId,
    viewport: Viewport,
    layers: Vec<AnyElement>,
    on_viewport: Option<OnViewport>,
}

impl InfiniteCanvas {
    pub fn new(id: impl Into<ElementId>, viewport: Viewport) -> Self {
        Self {
            id: id.into(),
            viewport,
            layers: Vec::new(),
            on_viewport: None,
        }
    }

    pub fn layer(mut self, element: impl IntoElement) -> Self {
        self.layers.push(element.into_any_element());
        self
    }

    pub fn on_viewport(
        mut self,
        handler: impl Fn(Viewport, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_viewport = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for InfiniteCanvas {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let drag =
            window.use_keyed_state((self.id.clone(), "drag"), cx, |_, _| DragState::default());
        let origin_state = window.use_keyed_state((self.id.clone(), "origin"), cx, |_, _| {
            Bounds::<Pixels>::default()
        });
        let viewport = self.viewport;
        let on_viewport = self.on_viewport;

        let measure = origin_state.clone();
        let down_drag = drag.clone();
        let move_drag = drag.clone();
        let up_drag = drag.clone();
        let move_cb = on_viewport.clone();
        let pinch_drag = drag.clone();
        let pinch_cb = on_viewport.clone();
        let pinch_origin = origin_state.clone();
        let middle_drag = drag.clone();
        let wheel_cb = on_viewport.clone();
        let wheel_origin = origin_state.clone();

        div()
            .id(self.id)
            .relative()
            .size_full()
            .overflow_hidden()
            .cursor(if drag.read(cx).dragging {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::OpenHand
            })
            .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
                down_drag.update(cx, |state, cx| {
                    state.dragging = true;
                    state.last = event.position;
                    cx.notify();
                });
            })
            .on_mouse_down(MouseButton::Middle, move |event: &MouseDownEvent, _, cx| {
                drag.update(cx, |state, cx| {
                    state.dragging = true;
                    state.last = event.position;
                    cx.notify();
                });
            })
            .on_mouse_move(move |event: &MouseMoveEvent, window, cx| {
                let Some(cb) = &move_cb else {
                    return;
                };
                let delta = move_drag.update(cx, |state, _| {
                    if !state.dragging {
                        return None;
                    }
                    let delta = event.position - state.last;
                    state.last = event.position;
                    Some(delta)
                });
                if let Some(delta) = delta
                    && (delta.x != Pixels::ZERO || delta.y != Pixels::ZERO)
                {
                    let next = viewport.panned((f32::from(delta.x), f32::from(delta.y)));
                    cb(next, window, cx);
                }
            })
            .on_mouse_up(MouseButton::Left, move |_: &MouseUpEvent, _, cx| {
                up_drag.update(cx, |state, cx| {
                    if state.dragging {
                        state.dragging = false;
                        cx.notify();
                    }
                });
            })
            .on_mouse_up(MouseButton::Middle, move |_: &MouseUpEvent, _, cx| {
                middle_drag.update(cx, |state, cx| {
                    state.dragging = false;
                    cx.notify();
                });
            })
            .on_pinch(move |event, window, cx| {
                let Some(cb) = &pinch_cb else { return };
                let origin = pinch_origin.read(cx).origin;
                let next = pinch_drag.update(cx, |state, _| {
                    state.dragging = false;
                    state
                        .pinch
                        .apply(viewport, event, origin, Viewport::ZOOMS, window)
                });
                cb(next, window, cx);
                cx.stop_propagation();
            })
            .on_scroll(move |event: &ScrollEvent, window, cx| {
                let Some(cb) = &wheel_cb else {
                    return;
                };
                let bounds = *wheel_origin.read(cx);
                let pixel = match event.delta {
                    ScrollDelta::Lines(lines) => {
                        gpui::point(gpui::px(lines.x * 24.0), gpui::px(lines.y * 24.0))
                    }
                    ScrollDelta::Pixels(px_delta) => px_delta,
                };
                if event.modifiers.control || event.modifiers.platform {
                    let about = event.position - bounds.origin;
                    let factor = (1.0 + f32::from(pixel.y) * 0.005).clamp(0.5, 2.0);
                    let next = viewport.zoomed(factor, (f32::from(about.x), f32::from(about.y)));
                    cb(next, window, cx);
                } else {
                    let next = viewport.panned((f32::from(pixel.x), f32::from(pixel.y)));
                    cb(next, window, cx);
                }
                cx.stop_propagation();
            })
            .child(
                canvas(
                    move |bounds, _, cx| {
                        if *measure.read(cx) != bounds {
                            measure.update(cx, |stored, _| *stored = bounds);
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .children(self.layers)
    }
}
