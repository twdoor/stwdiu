use gpui::{AnyElement, App, FontWeight, IntoElement, ParentElement, Styled, div};

use super::Draw;
use crate::{
    markdown::{mdast::AlignKind, tree::Node},
    theme::{ActiveTheme, Radius},
};

impl Draw<'_> {
    pub(super) fn table(
        &self,
        aligns: &[AlignKind],
        head: &[Vec<Node>],
        rows: &[Vec<Vec<Node>>],
        cx: &App,
    ) -> AnyElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let prev = self.table.replace(true);
        let cell_align = |ix: usize, el: gpui::Div| match aligns.get(ix) {
            Some(AlignKind::Center) => el.items_center().text_center(),
            Some(AlignKind::Right) => el.items_end().text_right(),
            _ => el.items_start().text_left(),
        };
        let header = div()
            .flex()
            .w_full()
            .bg(colors.sunken.opacity(0.6))
            .children(head.iter().enumerate().map(|(ix, cell)| {
                cell_align(
                    ix,
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .px_3()
                        .py_2()
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .children(self.nodes(cell, cx))
            }));
        let body = rows.iter().map(|row| {
            div()
                .flex()
                .w_full()
                .border_t_1()
                .border_color(colors.fg.opacity(0.08))
                .children(row.iter().enumerate().map(|(ix, cell)| {
                    cell_align(ix, div().flex_1().min_w_0().flex().flex_col().px_3().py_2())
                        .children(self.nodes(cell, cx))
                }))
        });
        let table = div()
            .flex()
            .flex_col()
            .w_full()
            .rounded(theme.radius_for(Radius::Md))
            .bg(colors.surface)
            .overflow_hidden()
            .child(header)
            .children(body)
            .into_any_element();
        self.table.set(prev);
        table
    }
}
