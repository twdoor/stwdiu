use std::{cell::RefCell, rc::Rc};

use gpui::{
    App, ElementId, Hsla, IntoElement, ParentElement, RenderOnce, Styled, Window, div,
    prelude::*, px,
};
use gpui_base::{
    ColorPickerEvent, ColorPickerState, ColorSwatch as BaseColorSwatch,
    slider::{Slider, SliderIndicator, SliderState, SliderThumb, SliderTrack},
};

use crate::{
    icons::{Icon, IconName},
    theme::{ActiveTheme, ControlSize, IconSize, TextSize},
};

type OnChange = Rc<dyn Fn(Hsla, &mut Window, &mut App)>;

/// Displays a single colored swatch tile.
#[derive(IntoElement)]
pub struct ColorSwatch {
    id: ElementId,
    color: Hsla,
    size: ControlSize,
    selected: bool,
}

impl ColorSwatch {
    pub fn new(id: impl Into<ElementId>, color: impl Into<Hsla>) -> Self {
        Self {
            id: id.into(),
            color: color.into(),
            size: ControlSize::Md,
            selected: false,
        }
    }

    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

impl RenderOnce for ColorSwatch {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let dim = match self.size {
            ControlSize::Sm => px(20.0),
            ControlSize::Md => px(24.0),
            ControlSize::Lg => px(28.0),
        };
        BaseColorSwatch::new(self.id, self.color)
            .selected(self.selected)
            .flex()
            .items_center()
            .justify_center()
            .size(dim)
            .rounded(theme.radius())
            .bg(self.color)
            .border_1()
            .border_color(if self.selected {
                colors.focus
            } else {
                colors.border_strong
            })
            .when(self.selected, |s| {
                s.child(
                    Icon::new(IconName::Check)
                        .size(IconSize::Xs)
                        .color(if self.color.l > 0.55 {
                            Hsla::from(gpui::rgb(0x17181e))
                        } else {
                            Hsla::from(gpui::rgb(0xf7f4ee))
                        }),
                )
            })
    }
}

/// Stwdiu-styled color picker backed by `gpui_base::ColorPickerState` (HSL sliders + hex input).
#[derive(IntoElement)]
pub struct ColorPicker {
    id: ElementId,
    value: Hsla,
    opaque: bool,
    on_change: Option<OnChange>,
}

impl ColorPicker {
    pub fn new(id: impl Into<ElementId>, value: impl Into<Hsla>) -> Self {
        Self {
            id: id.into(),
            value: value.into(),
            opaque: false,
            on_change: None,
        }
    }

    pub fn opaque(mut self) -> Self {
        self.opaque = true;
        self
    }

    pub fn on_change(
        mut self,
        handler: impl Fn(Hsla, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

fn channel_slider(
    label: &'static str,
    slider: &gpui::Entity<SliderState>,
    fill: Hsla,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let colors = &theme.colors;
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_size(theme.text_size(TextSize::Sm))
                .text_color(colors.fg_muted)
                .child(label),
        )
        .child(
            div()
                .debug_selector(move || format!("color-picker-{}", label.to_lowercase()))
                .child(
                    Slider::new(slider)
                        .horizontal()
                        .accessibility_label(label)
                        .relative()
                        .flex()
                        .items_center()
                        .w_full()
                        .h(px(18.0))
                        .cursor_pointer()
                        .child(
                            SliderTrack::new(slider)
                                .axis(gpui::Axis::Horizontal)
                                .w_full()
                                .h(px(6.0))
                                .rounded_full()
                                .bg(colors.sunken)
                                .border_1()
                                .border_color(colors.border)
                                .child(SliderIndicator::new(slider).rounded_full().bg(fill)),
                        )
                        .child(
                            SliderThumb::new(slider)
                                .size(px(14.0))
                                .rounded_full()
                                .bg(colors.fg)
                                .border_2()
                                .border_color(colors.accent),
                        ),
                ),
        )
}

impl RenderOnce for ColorPicker {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let value = self.value;
        let opaque = self.opaque;
        let state = window.use_keyed_state((id.clone(), "state"), cx, |window, cx| {
            ColorPickerState::new(window, cx).default_value(value)
        });
        let handler_slot = window.use_keyed_state((id.clone(), "handler"), cx, |_, _| {
            Rc::new(RefCell::new(None::<OnChange>))
        });
        *handler_slot.read(cx).borrow_mut() = self.on_change;
        let cb_slot = handler_slot.read(cx).clone();
        let _sub = window.use_keyed_state((id.clone(), "sub"), cx, |window, cx| {
            cx.subscribe_in(
                &state,
                window,
                move |_, _, event: &ColorPickerEvent, window, cx| {
                    if let ColorPickerEvent::Change(Some(color)) = event
                        && let Some(cb) = cb_slot.borrow().clone()
                    {
                        let mut color = *color;
                        if opaque {
                            color.a = 1.0;
                        }
                        cb(color, window, cx);
                    }
                },
            )
        });

        let theme = cx.theme();
        let colors = theme.colors.clone();
        let current = state.read(cx).displayed_color().unwrap_or(value);
        let sliders = state.read(cx).sliders().clone();
        let hex_input = state.read(cx).hex_input().clone();

        div()
            .id(id)
            .flex()
            .flex_col()
            .gap_3()
            .w(px(236.0))
            .p_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .size(px(28.0))
                            .flex_none()
                            .rounded(theme.radius())
                            .bg(current)
                            .border_1()
                            .border_color(colors.border_strong),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(theme.control_height(ControlSize::Sm))
                            .px_2()
                            .flex()
                            .items_center()
                            .rounded(theme.radius())
                            .bg(colors.sunken)
                            .border_1()
                            .border_color(colors.border)
                            .text_size(theme.text_size(TextSize::Sm))
                            .text_color(colors.fg)
                            .child(gpui_base::input::Input::new(&hex_input)),
                    ),
            )
            .child(channel_slider("Hue", sliders.hue(), current, cx))
            .child(channel_slider("Saturation", sliders.saturation(), current, cx))
            .child(channel_slider("Lightness", sliders.lightness(), current, cx))
            .when(!opaque, |el| {
                el.child(channel_slider("Opacity", sliders.alpha(), current, cx))
            })
    }
}
