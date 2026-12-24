use gpui::{AnyElement, App, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*};

use super::Draw;
use crate::{
    icons::{Icon, IconName},
    markdown::tree::{AlertKind, DocumentHeading, Node},
    theme::{ActiveTheme, IconSize, Radius, TextSize},
};

impl Draw<'_> {
    pub(super) fn list(
        &self,
        start: &Option<u64>,
        items: &[(Option<bool>, Vec<Node>)],
        cx: &App,
    ) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let depth = self.lists.get();
        self.lists.set(depth + 1);
        let bullet = match depth {
            0 => "•",
            1 => "◦",
            _ => "▪",
        };
        let list = div()
            .flex()
            .flex_col()
            .gap_1()
            .children(items.iter().enumerate().map(|(ix, (task, body))| {
                let marker: AnyElement = match (task, start) {
                    (Some(done), _) => Icon::new(if *done {
                        IconName::Check
                    } else {
                        IconName::Square
                    })
                    .size(IconSize::Xs)
                    .color(if *done {
                        colors.accent
                    } else {
                        colors.fg_muted
                    })
                    .into_any_element(),
                    (None, Some(first)) => div()
                        .text_color(colors.fg_muted)
                        .child(format!("{}.", first + ix as u64))
                        .into_any_element(),
                    (None, None) => div()
                        .text_color(colors.fg_muted)
                        .child(bullet)
                        .into_any_element(),
                };
                div()
                    .flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_none()
                            .min_w_5()
                            .flex()
                            .justify_end()
                            .child(marker),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .when(*task == Some(true), |body| body.text_color(colors.fg_subtle))
                            .children(self.nodes(body, cx)),
                    )
            }));
        self.lists.set(depth);
        list.into_any_element()
    }

    pub(super) fn alert(&self, kind: AlertKind, body: &[Node], cx: &App) -> AnyElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let accent = match kind {
            AlertKind::Note => colors.info,
            AlertKind::Tip => colors.success,
            AlertKind::Important => colors.accent,
            AlertKind::Warning => colors.warning,
            AlertKind::Caution => colors.danger,
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .pl_3()
            .py_2()
            .pr_3()
            .rounded_r(theme.radius_for(Radius::Sm))
            .border_l_2()
            .border_color(accent)
            .bg(accent.opacity(0.08))
            .child(
                div()
                    .text_size(theme.text_size(TextSize::Sm))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(accent)
                    .child(kind.title()),
            )
            .children(self.nodes(body, cx))
            .into_any_element()
    }

    pub(super) fn toc(&self, headings: &[DocumentHeading], cx: &App) -> AnyElement {
        let colors = &cx.theme().colors;
        div()
            .flex()
            .flex_col()
            .gap_1()
            .py_1()
            .children(headings.iter().map(|heading| {
                let indent = heading.depth.saturating_sub(1) as f32 * 14.0;
                div()
                    .pl(gpui::px(indent))
                    .text_color(colors.fg_muted)
                    .child(heading.title.clone())
            }))
            .into_any_element()
    }
}
