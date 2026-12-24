use gpui::{
    App, Div, ElementId, FontWeight, Hsla, IntoElement, Pixels, RenderOnce, SharedString,
    Stateful, Styled, Window, canvas, div, prelude::*, px, relative,
};

use crate::icons::{Icon, IconName};
use crate::primitives::columns_for;
use crate::theme::{ActiveTheme, IconSize};

pub fn column() -> Div {
    div().flex().flex_col()
}

pub fn row() -> Div {
    div().flex().items_center()
}

pub fn icon(name: IconName, color: Hsla) -> Icon {
    Icon::new(name).size(IconSize::Sm).color(color)
}

pub fn small_label(label: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .child(label.into())
}

// A long diagnostic should leave room for the controls it describes.
pub fn panel_message(id: &'static str, message: Div) -> Stateful<Div> {
    message.id(id).max_h(relative(0.25)).overflow_y_scroll()
}

pub fn preview_card(cx: &App) -> Div {
    let theme = cx.theme();
    column()
        .w(px(255.))
        .p_3()
        .gap_1()
        .font_family(theme.font_family.clone())
        .text_size(px(13.))
        .text_color(theme.colors.fg)
}

/// For choices flex wrapping alone can't make, such as a grid's track count.
/// The parent assigns the width. The measuring canvas stays out of normal flow.
#[derive(IntoElement)]
struct Responsive<F: FnOnce(Pixels, &Window, &App) -> Div + 'static> {
    id: ElementId,
    build: F,
}

impl<F: FnOnce(Pixels, &Window, &App) -> Div + 'static> RenderOnce for Responsive<F> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let width = window.use_keyed_state(self.id, cx, |_, _| Pixels::ZERO);
        (self.build)(*width.read(cx), window, cx)
            .relative()
            .min_w_0()
            .child(
                canvas(
                    move |bounds, window, cx| {
                        if *width.read(cx) != bounds.size.width {
                            width.update(cx, |width, cx| {
                                *width = bounds.size.width;
                                cx.notify();
                            });
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
    }
}

pub fn with_width(
    id: impl Into<ElementId>,
    build: impl FnOnce(Pixels, &Window, &App) -> Div + 'static,
) -> impl IntoElement {
    Responsive {
        id: id.into(),
        build,
    }
}

/// Keep equal tracks, including on the last row, up to the requested column count.
pub fn grid(
    id: impl Into<ElementId>,
    max_columns: u16,
    min_width: Pixels,
    gap: Pixels,
    cells: Div,
) -> impl IntoElement {
    with_width(id, move |width, _, _| {
        let columns = columns_for(width, min_width, gap).min(max_columns.max(1));
        cells.grid().grid_cols(columns).gap_x(gap)
    })
}
