use std::{rc::Rc, sync::Arc};

use gpui::{
    App, Bounds, Context, CursorStyle, FocusHandle, IntoElement, Keystroke, MouseButton,
    MouseDownEvent, MouseMoveEvent, PinchEvent, Pixels, Point, Render, RenderImage, Role,
    ScrollEvent, SharedString, Size, Window, black, div, img, point, prelude::*, px, size,
};

use crate::controls::IconButton;
use crate::icons::IconName;
use crate::layout::row;
use crate::primitives::FocusScope;
use crate::theme::{ActiveTheme, ControlSize, page_radius};

const STEP: f32 = 1.25;
const MAX_ZOOM: f32 = 16.;

/// Returns `None` while loading, `Some(Err(()))` on failure, or the image and its natural size.
pub type ImageLoader =
    Rc<dyn Fn(&mut Window, &mut App) -> Option<Result<(Arc<RenderImage>, Size<Pixels>), ()>>>;

type CloseCallback = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Default)]
struct Transform {
    viewport: Size<Pixels>,
    original: Size<Pixels>,
    scale: Option<f32>,
    offset: Point<Pixels>,
}

impl Transform {
    fn available(&self) -> Size<Pixels> {
        // Leave the whole picture clear of the floating controls when fitted.
        size(
            (self.viewport.width - px(48.)).max(px(1.)),
            (self.viewport.height - px(128.)).max(px(1.)),
        )
    }

    fn fit(&self) -> f32 {
        let available = self.available();
        (available.width / self.original.width)
            .min(available.height / self.original.height)
            .min(1.)
    }

    fn zoom(&self) -> f32 {
        self.scale.unwrap_or_else(|| self.fit())
    }

    fn bounds(&self) -> Bounds<Pixels> {
        Bounds::centered_at(
            self.viewport.center() + self.offset,
            self.original.map(|length| length * self.zoom()),
        )
    }

    fn pan(&mut self, offset: Point<Pixels>) {
        let limit =
            (self.bounds().size.center() - self.available().center()).max(&Point::default());
        self.offset = offset.clamp(&(limit * -1.), &limit);
    }

    fn set_zoom(&mut self, scale: f32, anchor: Point<Pixels>) {
        let old = self.zoom();
        let fit = self.fit();
        let scale = scale.clamp(fit, MAX_ZOOM);
        let cursor = anchor - self.viewport.center();
        self.scale = (scale > fit).then_some(scale);
        // Keep the same point in the picture under the pointer.
        self.pan(cursor + (self.offset - cursor) * (scale / old));
    }

    fn fit_to_window(&mut self) {
        self.scale = None;
        self.offset = Point::default();
    }
}

pub struct ImageViewer {
    focus: FocusHandle,
    alt: SharedString,
    loader: ImageLoader,
    on_close: CloseCallback,
    transform: Transform,
    drag: Option<Point<Pixels>>,
}

impl ImageViewer {
    pub fn new(
        alt: impl Into<SharedString>,
        loader: ImageLoader,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let alt = alt.into();
        Self {
            focus,
            alt: if alt.is_empty() { "Image".into() } else { alt },
            loader,
            on_close: Rc::new(on_close),
            transform: Default::default(),
            drag: None,
        }
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        (self.on_close)(window, cx);
    }

    fn zoom(&mut self, factor: f32, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.drag = None;
        let t = &mut self.transform;
        t.set_zoom(t.zoom() * factor, at);
        cx.notify();
    }

    pub fn key(&mut self, key: &Keystroke, cx: &mut Context<Self>) -> bool {
        let t = &mut self.transform;
        let center = t.viewport.center();
        match key.key.as_str() {
            "tab" | "enter" | "space" => return false,
            "=" | "+" => t.set_zoom(t.zoom() * STEP, center),
            "-" => t.set_zoom(t.zoom() / STEP, center),
            "0" => t.fit_to_window(),
            "1" => t.set_zoom(1., center),
            "left" => t.pan(t.offset + point(px(48.), px(0.))),
            "right" => t.pan(t.offset - point(px(48.), px(0.))),
            "up" => t.pan(t.offset + point(px(0.), px(48.))),
            "down" => t.pan(t.offset - point(px(0.), px(48.))),
            _ => return true,
        }
        self.drag = None;
        cx.notify();
        true
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.prevent_default();
        cx.stop_propagation();
        let t = &mut self.transform;
        if !t.bounds().contains(&event.position) {
            self.close(window, cx);
        } else if event.click_count == 2 {
            self.drag = None;
            if t.scale.is_some() {
                t.fit_to_window();
            } else {
                t.set_zoom((t.fit() * 2.).max(1.), event.position);
            }
            cx.notify();
        } else if t.scale.is_some() {
            self.drag = Some(event.position - t.offset);
            cx.notify();
        }
    }

    fn controls(&self, cx: &Context<Self>) -> impl IntoElement {
        let zoom = self.transform.zoom();
        row()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(14.))
            .justify_center()
            .child(
                row()
                    .occlude()
                    .bg(cx.theme().colors.surface)
                    .rounded(page_radius(cx))
                    .p_1()
                    .gap_1()
                    .child(
                        IconButton::new("zoom-out", IconName::Minus)
                            .tooltip("Zoom out (−)")
                            .disabled(self.transform.scale.is_none())
                            .on_click(cx.listener(|viewer, _, _, cx| {
                                viewer.zoom(1. / STEP, viewer.transform.viewport.center(), cx)
                            })),
                    )
                    .child(
                        div()
                            .w(px(54.))
                            .text_center()
                            .child(format!("{:.0}%", zoom * 100.)),
                    )
                    .child(
                        IconButton::new("zoom-in", IconName::Plus)
                            .tooltip("Zoom in (+)")
                            .disabled(zoom >= MAX_ZOOM)
                            .on_click(cx.listener(|viewer, _, _, cx| {
                                viewer.zoom(STEP, viewer.transform.viewport.center(), cx)
                            })),
                    )
                    .child(div().w(px(1.)).h(px(16.)).bg(cx.theme().colors.border))
                    .child(
                        IconButton::new("fit-image", IconName::Maximize2)
                            .tooltip("Fit to window (0)")
                            .on_click(cx.listener(|viewer, _, _, cx| {
                                viewer.transform.fit_to_window();
                                cx.notify();
                            })),
                    ),
            )
    }
}

impl Render for ImageViewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let picture = (self.loader)(window, cx);
        let layer = div()
            .id("image-preview")
            .debug_selector(|| "image-preview".into())
            .size_full()
            .overflow_hidden()
            .relative()
            .role(Role::Dialog)
            .aria_label(self.alt.clone())
            .occlude()
            .bg(black().opacity(0.88))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_scroll(cx.listener(|viewer, event: &ScrollEvent, _, cx| {
                cx.stop_propagation();
                let steps = event.delta.pixel_delta(px(48.)).y / px(48.);
                viewer.zoom(STEP.powf(steps.clamp(-1., 1.)), event.position, cx);
            }))
            .on_pinch(cx.listener(|viewer, event: &PinchEvent, _, cx| {
                cx.stop_propagation();
                viewer.zoom(1. + event.delta, event.position, cx);
            }))
            .on_mouse_move(cx.listener(|viewer, event: &MouseMoveEvent, _, cx| {
                if let Some(origin) = viewer.drag {
                    if event.dragging() {
                        viewer.transform.pan(event.position - origin);
                    } else {
                        viewer.drag = None;
                    }
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|viewer, _, _, cx| {
                    if viewer.drag.take().is_some() {
                        cx.notify();
                    }
                }),
            );
        let layer = match picture {
            Some(Ok((image, original))) => {
                let t = &mut self.transform;
                let viewport = window.viewport_size();
                if t.viewport != viewport || t.original != original {
                    t.viewport = viewport;
                    t.original = original;
                    self.drag = None;
                    if let Some(scale) = t.scale {
                        t.set_zoom(scale, viewport.center());
                    }
                }
                let bounds = t.bounds();
                layer
                    .child(
                        div()
                            .absolute()
                            .debug_selector(|| "preview-image".into())
                            .left(bounds.left())
                            .top(bounds.top())
                            .w(bounds.size.width)
                            .h(bounds.size.height)
                            .cursor(if self.drag.is_some() {
                                CursorStyle::ClosedHand
                            } else if t.scale.is_some() {
                                CursorStyle::OpenHand
                            } else {
                                CursorStyle::PointingHand
                            })
                            .child(img(image).id("preview-bitmap").size_full()),
                    )
                    .child(self.controls(cx))
            }
            result => layer
                .flex()
                .items_center()
                .justify_center()
                .text_color(gpui::white())
                .child(if result.is_none() {
                    "Loading image…"
                } else {
                    "Could not open image"
                }),
        };
        FocusScope::new(&self.focus)
            .trap()
            .absolute()
            .inset_0()
            .child(
                layer.child(
                    div()
                        .absolute()
                        .top_3()
                        .right_3()
                        .occlude()
                        .rounded(page_radius(cx))
                        .bg(cx.theme().colors.surface)
                        .child(
                            IconButton::new("close-image-preview", IconName::X)
                                .size(ControlSize::Lg)
                                .tooltip("Close image (Esc)")
                                .on_click(
                                    cx.listener(|viewer, _, window, cx| viewer.close(window, cx)),
                                ),
                        ),
                ),
            )
    }
}
