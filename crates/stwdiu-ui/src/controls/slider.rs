use std::rc::Rc;

use gpui::{
    App, ElementId, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, div,
    prelude::*, px,
};
use gpui_base::slider::{
    Slider as BaseSlider, SliderEvent, SliderIndicator, SliderState, SliderThumb, SliderTrack,
};

use crate::theme::ActiveTheme;

type OnChange = Rc<dyn Fn(f64, &mut Window, &mut App)>;

/// Stwdiu-styled slider backed by `gpui_base::slider::Slider` and keyed `SliderState`.
#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    label: Option<SharedString>,
    disabled: bool,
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
            disabled: false,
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
        let focus = window
            .use_keyed_state((id.clone(), "focus"), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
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

        let colors = cx.theme().colors.clone();
        let track_bg = colors.sunken;
        let track_border = colors.border;
        let fill_bg = colors.accent;
        let thumb_bg = colors.fg;
        let thumb_ring = colors.accent;

        let mut slider = BaseSlider::new(&state)
            .horizontal()
            .disabled(self.disabled);
        if let Some(label) = self.label {
            slider = slider.accessibility_label(label);
        }

        div()
            .id(id)
            .w_full()
            .py_2()
            .when(!self.disabled, |el| {
                el.on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                    window.focus(&focus_on_down, cx);
                })
            })
            .child(
                slider
                    .track_focus(&focus)
                    .relative()
                    .flex()
                    .items_center()
                    .w_full()
                    .h(px(20.0))
                    .when(self.disabled, |el| el.opacity(0.45).cursor_not_allowed())
                    .when(!self.disabled, |el| el.cursor_pointer())
                    .child(
                        SliderTrack::new(&state)
                            .axis(gpui::Axis::Horizontal)
                            .disabled(self.disabled)
                            .w_full()
                            .h(px(4.0))
                            .rounded_full()
                            .bg(track_bg)
                            .border_1()
                            .border_color(track_border)
                            .child(
                                SliderIndicator::new(&state)
                                    .rounded_full()
                                    .bg(fill_bg),
                            ),
                    )
                    .child(
                        SliderThumb::new(&state)
                            .size(px(14.0))
                            .rounded_full()
                            .bg(thumb_bg)
                            .border_2()
                            .border_color(thumb_ring),
                    ),
            )
    }
}
