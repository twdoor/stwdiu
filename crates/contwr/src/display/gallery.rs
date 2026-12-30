//! Present resolved images and colors. Hosts supply their own preview and copy actions.
use crate::{
    icons::IconName,
    layout::{column, icon, row},
    theme::{ActiveTheme, corner_radius},
};
use gpui::{
    App, Div, ElementId, FontWeight, Hsla, ObjectFit, Pixels, SharedString, Stateful, div, img,
    prelude::*, px,
};
use std::path::PathBuf;

pub fn gallery(cx: &App) -> Div {
    row()
        .w_full()
        .flex_wrap()
        .gap_2()
        .p_2()
        .rounded(corner_radius(cx))
        .bg(cx.theme().colors.surface)
        .border_1()
        .border_color(cx.theme().colors.border)
}

pub fn gallery_tile(
    id: impl Into<ElementId>,
    width: Pixels,
    image: Result<PathBuf, SharedString>,
    caption: Option<String>,
    cx: &App,
) -> Stateful<Div> {
    let colors = &cx.theme().colors;
    let tile = column()
        .id(id)
        .w(width)
        .gap_1()
        .p_1()
        .rounded(corner_radius(cx))
        .bg(colors.sunken)
        .border_1()
        .border_color(colors.border);
    let tile = match image {
        Ok(file) => tile.child(
            img(file)
                .w_full()
                .h(px(112.))
                .object_fit(ObjectFit::Cover)
                .rounded(corner_radius(cx)),
        ),
        Err(label) => tile.child(
            column()
                .w_full()
                .h(px(112.))
                .justify_center()
                .items_center()
                .gap_1()
                .child(icon(IconName::Image, colors.fg_muted))
                .child(
                    div()
                        .px_2()
                        .truncate()
                        .w_full()
                        .text_size(px(11.))
                        .text_color(colors.fg_muted)
                        .child(label),
                ),
        ),
    };
    tile.when_some(caption, |tile, caption| {
        tile.child(
            div()
                .px_1()
                .truncate()
                .text_size(px(11.))
                .text_color(colors.fg_muted)
                .child(caption),
        )
    })
}

pub fn labeled_swatch(
    id: impl Into<ElementId>,
    color: Hsla,
    value: impl Into<SharedString>,
    label: Option<String>,
    cx: &App,
) -> Stateful<Div> {
    let colors = &cx.theme().colors;
    column()
        .id(id)
        .w(px(84.))
        .overflow_hidden()
        .rounded(corner_radius(cx))
        .border_1()
        .border_color(colors.border)
        .bg(colors.sunken)
        .child(div().w_full().h(px(38.)).bg(color))
        .child(
            column()
                .px_1p5()
                .py_1()
                .child(
                    div()
                        .truncate()
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(value.into()),
                )
                .when_some(label, |c, label| {
                    c.child(
                        div()
                            .truncate()
                            .text_size(px(10.))
                            .text_color(colors.fg_muted)
                            .child(label),
                    )
                }),
        )
}
