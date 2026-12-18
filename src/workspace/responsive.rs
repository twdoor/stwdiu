use ely_core::layout::columns_for;
use gpui::{App, Div, ElementId, IntoElement, Pixels, RenderOnce, Window, canvas, prelude::*};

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

pub(super) fn with_width(
    id: impl Into<ElementId>,
    build: impl FnOnce(Pixels, &Window, &App) -> Div + 'static,
) -> impl IntoElement {
    Responsive {
        id: id.into(),
        build,
    }
}

/// Keep equal tracks, including on the last row, up to the requested column count.
pub(super) fn grid(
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
