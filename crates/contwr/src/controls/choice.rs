use gpui::{
    AnyElement, App, ElementId, Hsla, IntoElement, ParentElement, RenderOnce, SharedString, Styled,
    Window, canvas, div, prelude::*, px,
};
use std::f32::consts::TAU;

use crate::{
    icons::{Icon, IconName},
    theme::{ActiveTheme, ControlSize, IconSize},
};

/// One selectable option row.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub value: SharedString,
    pub label: SharedString,
    pub icon: Option<IconName>,
    pub note: Option<SharedString>,
    pub disabled: bool,
    pub depth: usize,
}

impl Choice {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            icon: None,
            note: None,
            disabled: false,
            depth: 0,
        }
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into());
        self
    }

    pub fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }

    pub fn depth(mut self, depth: usize) -> Self {
        self.depth = depth;
        self
    }
}

/// Renders a unified Contwr option row with optional leading mark and check indicator.
pub fn marked_row(
    id: impl Into<ElementId>,
    choice: &Choice,
    mark: Option<AnyElement>,
    highlighted: bool,
    checked: Option<bool>,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let theme = cx.theme();
    let colors = &theme.colors;
    let icon_glyph = choice.icon;
    div()
        .id(id)
        .role(gpui::Role::ListItem)
        .aria_label(choice.label.clone())
        .flex()
        .items_center()
        .gap_2()
        .w_full()
        .min_h(theme.control_height(ControlSize::Md))
        .pl(px(8.0 + choice.depth as f32 * 14.0))
        .pr_2()
        .rounded(theme.radius())
        .text_size(theme.text_size(crate::theme::TextSize::Base))
        .text_color(if choice.disabled {
            colors.fg_disabled
        } else {
            colors.fg
        })
        .when(highlighted, |row| row.bg(colors.hover))
        .when(checked == Some(true) && !highlighted, |row| {
            row.bg(colors.selection)
        })
        .when(!choice.disabled, |row| {
            row.cursor_pointer().hover(|style| style.bg(colors.hover))
        })
        .when_some(checked, |row, is_checked| {
            row.child(
                div().w(px(14.0)).flex_none().flex().items_center().when(
                    is_checked,
                    |slot| slot.child(Icon::new(IconName::Check).size(IconSize::Xs).color(colors.accent)),
                ),
            )
        })
        .when_some(mark, |row, mark| row.child(mark))
        .when_some(icon_glyph, |row, glyph| {
            row.child(Icon::new(glyph).size(IconSize::Sm).color(colors.fg_muted))
        })
        .child(div().flex_1().min_w_0().truncate().child(choice.label.clone()))
        .when_some(choice.note.clone(), |row, note| {
            row.child(
                div()
                    .flex_none()
                    .text_size(theme.text_size(crate::theme::TextSize::Sm))
                    .text_color(colors.fg_muted)
                    .child(note),
            )
        })
}

/// Circular progress ring built on GPUI vector paths.
#[derive(IntoElement)]
pub struct ProgressRing {
    id: ElementId,
    progress: f32,
    size: gpui::Rems,
    inside: Option<AnyElement>,
}

impl ProgressRing {
    pub fn new(id: impl Into<ElementId>, progress: f32) -> Self {
        Self {
            id: id.into(),
            progress: progress.clamp(0.0, 1.0),
            size: gpui::rems(9.0),
            inside: None,
        }
    }

    pub fn size(mut self, size: impl Into<gpui::Rems>) -> Self {
        self.size = size.into();
        self
    }

    pub fn inside(mut self, element: impl IntoElement) -> Self {
        self.inside = Some(element.into_any_element());
        self
    }
}

fn stroke_arc(
    center: gpui::Point<gpui::Pixels>,
    radius: gpui::Pixels,
    fraction: f32,
    stroke: gpui::Pixels,
    color: Hsla,
    window: &mut Window,
) {
    if fraction <= 0.001 {
        return;
    }
    let segments = ((fraction * 64.0).ceil() as usize).max(2);
    let mut path = gpui::PathBuilder::stroke(stroke);
    for i in 0..=segments {
        let angle = -std::f32::consts::FRAC_PI_2 + TAU * fraction * (i as f32 / segments as f32);
        let p = gpui::point(center.x + radius * angle.cos(), center.y + radius * angle.sin());
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    if let Ok(built) = path.build() {
        window.paint_path(built, color);
    }
}

impl RenderOnce for ProgressRing {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors.clone();
        let progress = self.progress;
        div()
            .id(self.id)
            .relative()
            .size(self.size)
            .flex()
            .items_center()
            .justify_center()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let stroke = px(4.0);
                        let radius = (bounds.size.width.min(bounds.size.height) - stroke) / 2.0;
                        if radius > px(1.0) {
                            stroke_arc(
                                bounds.center(),
                                radius,
                                1.0,
                                stroke,
                                colors.control_well(),
                                window,
                            );
                            stroke_arc(
                                bounds.center(),
                                radius,
                                progress,
                                stroke,
                                colors.accent,
                                window,
                            );
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .when_some(self.inside, |ring, child| ring.child(child))
    }
}
