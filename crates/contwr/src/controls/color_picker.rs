use std::{cell::RefCell, rc::Rc};

use gpui::{
    App, Axis, BoxShadow, ElementId, Hsla, IntoElement, ParentElement, Pixels, RenderOnce, Styled,
    Window, div, point, prelude::*, px,
};
use gpui_base::{
    ColorPickerEvent, ColorPickerState, ColorSwatch as BaseColorSwatch,
    slider::{Slider, SliderIndicator, SliderState, SliderThumb, SliderTrack},
};

use crate::{
    icons::{Icon, IconName},
    theme::{ActiveTheme, ControlSize, Elevation, IconSize, IntoPx, TextSize},
};

type OnChange = Rc<dyn Fn(Hsla, &mut Window, &mut App)>;

fn swatch_shadow(color: Hsla) -> BoxShadow {
    BoxShadow {
        color: color.opacity(0.28),
        offset: point(px(0.0), px(1.0)),
        blur_radius: px(2.0),
        spread_radius: px(0.0),
        inset: false,
    }
}

/// Displays a single borderless colored swatch tile.
#[derive(IntoElement)]
pub struct ColorSwatch {
    id: ElementId,
    color: Hsla,
    size: ControlSize,
    radius: Option<Pixels>,
    selected: bool,
}

impl ColorSwatch {
    pub fn new(id: impl Into<ElementId>, color: impl Into<Hsla>) -> Self {
        Self {
            id: id.into(),
            color: color.into(),
            size: ControlSize::Md,
            radius: None,
            selected: false,
        }
    }

    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }

    pub fn radius(mut self, radius: impl IntoPx) -> Self {
        self.radius = Some(radius.into_px());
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
        let mut shadows = vec![swatch_shadow(colors.shadow)];
        if self.selected {
            shadows.push(BoxShadow {
                color: colors.focus,
                offset: point(px(0.0), px(0.0)),
                blur_radius: px(0.0),
                spread_radius: px(theme.focus_ring_width),
                inset: false,
            });
        }
        BaseColorSwatch::new(self.id, self.color)
            .selected(self.selected)
            .flex()
            .items_center()
            .justify_center()
            .size(dim)
            .rounded(self.radius.unwrap_or_else(|| theme.radius()))
            .bg(self.color)
            .shadow(shadows)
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

/// Contwr-styled borderless color picker backed by `gpui_base::ColorPickerState`
/// (HSL sliders + hex input).
#[derive(IntoElement)]
pub struct ColorPicker {
    id: ElementId,
    value: Hsla,
    width: Pixels,
    opaque: bool,
    on_change: Option<OnChange>,
}

impl ColorPicker {
    pub fn new(id: impl Into<ElementId>, value: impl Into<Hsla>) -> Self {
        Self {
            id: id.into(),
            value: value.into(),
            width: px(236.0),
            opaque: false,
            on_change: None,
        }
    }

    pub fn width(mut self, width: impl IntoPx) -> Self {
        self.width = width.into_px();
        self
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
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let colors = &theme.colors;
    let pct = slider.read(cx).percentage().end.clamp(0.0, 1.0);
    let hit_h = px(18.0);
    let track_h = px(6.0);
    let thumb_sz = px(14.0);
    let thumb_shadow = theme.elevation(Elevation::Raised);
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
                        .h(hit_h)
                        .cursor_pointer()
                        .child(
                            SliderTrack::new(slider)
                                .axis(Axis::Horizontal)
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
                                            SliderIndicator::new(slider)
                                                .relative()
                                                .w_full()
                                                .h(track_h)
                                                .rounded_full()
                                                .bg(colors.control_well())
                                                .child(
                                                    div()
                                                        .absolute()
                                                        .top_0()
                                                        .bottom_0()
                                                        .left_0()
                                                        .w(gpui::relative(pct))
                                                        .rounded_full()
                                                        .bg(colors.accent),
                                                ),
                                        )
                                        .child(
                                            SliderThumb::new(slider)
                                                .axis(Axis::Horizontal)
                                                .absolute()
                                                .top((hit_h - thumb_sz) / 2.0)
                                                .left(gpui::relative(pct))
                                                .ml(-thumb_sz / 2.0)
                                                .size(thumb_sz)
                                                .rounded_full()
                                                .bg(colors.fg)
                                                .shadow(thumb_shadow),
                                        ),
                                ),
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
            .w(self.width)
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
                            .shadow(vec![swatch_shadow(colors.shadow)]),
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
                            .bg(colors.control_bg())
                            .text_size(theme.text_size(TextSize::Sm))
                            .text_color(colors.fg)
                            .child(gpui_base::input::Input::new(&hex_input)),
                    ),
            )
            .child(channel_slider("Hue", sliders.hue(), cx))
            .child(channel_slider("Saturation", sliders.saturation(), cx))
            .child(channel_slider("Lightness", sliders.lightness(), cx))
            .when(!opaque, |el| {
                el.child(channel_slider("Opacity", sliders.alpha(), cx))
            })
    }
}
