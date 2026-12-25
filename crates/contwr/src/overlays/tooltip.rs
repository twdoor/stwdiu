use gpui::{AnyView, App, Context, IntoElement, Pixels, Point, Render, SharedString, Window, div, prelude::*};

use crate::surfaces::{Cutout, PanelOrigin};
use crate::theme::{ActiveTheme, TextSize};

pub struct Tooltip {
    label: SharedString,
    pointer: Point<Pixels>,
}

impl Tooltip {
    pub fn text(label: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
        let label = label.into();
        move |window, cx| {
            cx.new(|_| Self {
                label: label.clone(),
                pointer: window.mouse_position(),
            })
            .into()
        }
    }
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div().pt(theme.cursor_offset()).child(Cutout::new(
            "tooltip-cutout",
            PanelOrigin::Pointer(self.pointer),
            div()
                .debug_selector(|| "contwr-tooltip".into())
                .max_w(theme.tooltip_max_width())
                .px_3()
                .py_1p5()
                .text_size(theme.text_size(TextSize::Sm))
                .text_color(theme.colors.fg)
                .child(self.label.clone()),
        ))
    }
}
