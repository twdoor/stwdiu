use std::rc::Rc;

use gpui::{
    App, Axis, ElementId, FocusHandle, Hsla, IntoElement, MouseButton, ParentElement, Pixels,
    RenderOnce, SharedString, StyleRefinement, Styled, Window, div, prelude::*, px,
};
use gpui_base::slider::{
    Slider as BaseSlider, SliderEvent, SliderIndicator, SliderState, SliderThumb, SliderTrack,
};

use crate::theme::{ActiveTheme, ControlSize, Elevation, IntoPx};

type OnChange = Rc<dyn Fn(f64, &mut Window, &mut App)>;

/// Contwr-styled borderless slider backed by `gpui_base::slider::Slider` and keyed `SliderState`.
#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    label: Option<SharedString>,
    size: ControlSize,
    track_height: Option<Pixels>,
    thumb_size: Option<Pixels>,
    accent: Option<Hsla>,
    track_color: Option<Hsla>,
    focus_handle: Option<FocusHandle>,
    disabled: bool,
    style: StyleRefinement,
    on_change: Option<OnChange>,
}

impl Slider {
    pub fn new(id: impl Into<ElementId>, value: f64) -> Self {
        Self {
            id: id.into(),
            value,
            min: 0.0,
            max: 1.0,
            step: 0.01,
            label: None,
            size: ControlSize::Md,
            track_height: None,
            thumb_size: None,
            accent: None,
            track_color: None,
            focus_handle: None,
            disabled: false,
            style: StyleRefinement::default(),
            on_change: None,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn range(mut self, min: f64, max: f64) -> Self {
        self.min = min;
        self.max = max;
        self
    }

    pub fn step(mut self, step: f64) -> Self {
        self.step = step;
        self
    }

    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }

    pub fn track_height(mut self, height: impl IntoPx) -> Self {
        self.track_height = Some(height.into_px());
        self
    }

    pub fn thumb_size(mut self, size: impl IntoPx) -> Self {
        self.thumb_size = Some(size.into_px());
        self
    }

    pub fn accent(mut self, color: impl Into<Hsla>) -> Self {
        self.accent = Some(color.into());
        self
    }

    pub fn track_color(mut self, color: impl Into<Hsla>) -> Self {
        self.track_color = Some(color.into());
        self
    }

    pub fn focus_handle(mut self, handle: &FocusHandle) -> Self {
        self.focus_handle = Some(handle.clone());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_change(
        mut self,
        handler: impl Fn(f64, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl Styled for Slider {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let min = self.min as f32;
        let max = self.max as f32;
        let step = self.step as f32;
        let value = (self.value as f32).clamp(min, max);
        let id = self.id;
        let on_change = self.on_change;
        let state = window.use_keyed_state((id.clone(), "state"), cx, |_, _| {
            SliderState::new()
                .min(min)
                .max(max)
                .step(step)
                .default_value(value)
        });
        let focus = match self.focus_handle {
            Some(handle) => handle,
            None => window
                .use_keyed_state((id.clone(), "focus"), cx, |_, cx| cx.focus_handle())
                .read(cx)
                .clone(),
        };
        let focus_on_down = focus.clone();
        let handler_slot = window.use_keyed_state((id.clone(), "handler"), cx, |_, _| {
            Rc::new(std::cell::RefCell::new(None::<OnChange>))
        });
        *handler_slot.read(cx).borrow_mut() = on_change;
        let cb_slot = handler_slot.read(cx).clone();
        let _sub = window.use_keyed_state((id.clone(), "sub"), cx, |window, cx| {
            cx.subscribe_in(
                &state,
                window,
                move |_, _, event: &SliderEvent, window, cx| {
                    if let SliderEvent::Change(val) = event
                        && let Some(cb) = cb_slot.borrow().clone()
                    {
                        cb(f64::from(val.end()), window, cx);
                    }
                },
            )
        });

        let current = state.read(cx);
        let needs_sync = (current.min_value() - min).abs() > f32::EPSILON
            || (current.max_value() - max).abs() > f32::EPSILON
            || (current.step_value() - step).abs() > f32::EPSILON
            || (current.value().end() - value).abs() > (step * 0.25).max(1e-4);
        if needs_sync {
            state.update(cx, |s, cx| {
                s.set_min(min, window, cx);
                s.set_max(max, window, cx);
                s.set_step(step, window, cx);
                s.set_value(value, window, cx);
            });
        }

        let pct = state.read(cx).percentage().end.clamp(0.0, 1.0);
        let (default_track_h, default_thumb_sz, default_hit_h) = match self.size {
            ControlSize::Sm => (px(4.0), px(12.0), px(18.0)),
            ControlSize::Md => (px(6.0), px(14.0), px(20.0)),
            ControlSize::Lg => (px(8.0), px(18.0), px(24.0)),
        };
        let track_h = self.track_height.unwrap_or(default_track_h);
        let thumb_sz = self.thumb_size.unwrap_or(default_thumb_sz);
        let hit_h = default_hit_h.max(thumb_sz).max(track_h);

        let theme = cx.theme();
        let colors = &theme.colors;
        let track_bg = self.track_color.unwrap_or_else(|| colors.control_well());
        let fill_bg = self.accent.unwrap_or(colors.accent);
        let focused = !self.disabled && focus.is_focused(window);
        let mut thumb_shadow = theme.elevation(Elevation::Raised);
        if focused {
            thumb_shadow.push(gpui::BoxShadow {
                color: colors.focus,
                offset: gpui::point(px(0.0), px(0.0)),
                blur_radius: px(0.0),
                spread_radius: px(theme.focus_ring_width),
                inset: false,
            });
        }

        let mut slider = BaseSlider::new(&state)
            .horizontal()
            .disabled(self.disabled);
        if let Some(label) = self.label {
            slider = slider.accessibility_label(label);
        }

        let mut wrapper = div()
            .id(id)
            .w_full()
            .py_2()
            .when(!self.disabled, |el| {
                // Capture phase guarantees clicking either the track or thumb focuses the slider,
                // because `gpui_base::SliderThumb` stops propagation in the bubble phase.
                el.capture_any_mouse_down(move |event, window, cx| {
                    if event.button == MouseButton::Left {
                        window.focus(&focus_on_down, cx);
                    }
                })
            })
            .child(
                slider
                    .track_focus(&focus)
                    .relative()
                    .flex()
                    .items_center()
                    .w_full()
                    .h(hit_h)
                    .when(self.disabled, |el| el.opacity(0.45).cursor_not_allowed())
                    .when(!self.disabled, |el| el.cursor_pointer())
                    .child(
                        SliderTrack::new(&state)
                            .axis(Axis::Horizontal)
                            .disabled(self.disabled)
                            .relative()
                            .flex()
                            .items_center()
                            .w_full()
                            .h(hit_h)
                            .px(thumb_sz / 2.0)
                            .child(
                                div()
                                    .relative()
                                    .flex()
                                    .items_center()
                                    .w_full()
                                    .h(hit_h)
                                    .child(
                                        SliderIndicator::new(&state)
                                            .relative()
                                            .w_full()
                                            .h(track_h)
                                            .rounded_full()
                                            .bg(track_bg)
                                            .child(
                                                div()
                                                    .absolute()
                                                    .top_0()
                                                    .bottom_0()
                                                    .left_0()
                                                    .w(gpui::relative(pct))
                                                    .rounded_full()
                                                    .bg(fill_bg),
                                            ),
                                    )
                                    .child(
                                        SliderThumb::new(&state)
                                            .axis(Axis::Horizontal)
                                            .disabled(self.disabled)
                                            .absolute()
                                            .top((hit_h - thumb_sz) / 2.0)
                                            .left(gpui::relative(pct))
                                            .ml(-thumb_sz / 2.0)
                                            .size(thumb_sz)
                                            .rounded_full()
                                            .bg(fill_bg)
                                            .shadow(thumb_shadow),
                                    ),
                            ),
                    ),
            );
        wrapper.style().refine(&self.style);
        wrapper
    }
}
