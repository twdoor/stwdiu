use gpui::{
    App, ElementId, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, div,
    prelude::*, px,
};

use crate::{
    icons::{Icon, IconName},
    theme::{ActiveTheme, IconSize, TextSize},
};

type OnChange = Box<dyn Fn(bool, &mut Window, &mut App)>;

/// Stwdiu-styled checkbox built on `gpui_base::Checkbox`.
#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    checked: bool,
    label: Option<SharedString>,
    aria_name: Option<SharedString>,
    disabled: bool,
    on_change: Option<OnChange>,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>, checked: bool) -> Self {
        Self {
            id: id.into(),
            checked,
            label: None,
            aria_name: None,
            disabled: false,
            on_change: None,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.aria_name = Some(name.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_change(
        mut self,
        handler: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let aria = self
            .aria_name
            .or_else(|| self.label.clone())
            .unwrap_or_else(|| "Checkbox".into());
        let focus_color = colors.focus;
        let box_bg = if self.checked {
            colors.accent
        } else {
            colors.sunken
        };
        let box_border = if self.checked {
            colors.accent
        } else {
            colors.border_strong
        };

        gpui_base::Checkbox::new(self.id)
            .checked(self.checked)
            .disabled(self.disabled)
            .accessibility_label(aria)
            .when_some(self.on_change, |cb, handler| {
                cb.on_change(move |state, _, window, cx| {
                    handler(
                        matches!(state, gpui_base::CheckboxState::Checked),
                        window,
                        cx,
                    )
                })
            })
            .flex()
            .items_center()
            .gap_2()
            .when(self.disabled, |cb| cb.opacity(0.45).cursor_not_allowed())
            .when(!self.disabled, |cb| {
                cb.cursor_pointer()
                    .focus_visible(move |st| {
                        st.rounded(px(4.0)).shadow(vec![gpui::BoxShadow {
                            color: focus_color,
                            offset: gpui::point(px(0.0), px(0.0)),
                            blur_radius: px(0.0),
                            spread_radius: px(2.0),
                            inset: false,
                        }])
                    })
            })
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(16.0))
                    .rounded(px(4.0))
                    .bg(box_bg)
                    .border_1()
                    .border_color(box_border)
                    .when(self.checked, |el| {
                        el.child(
                            Icon::new(IconName::Check)
                                .size(IconSize::Xs)
                                .color(colors.on_accent),
                        )
                    }),
            )
            .when_some(self.label, |cb, label| {
                cb.child(
                    div()
                        .text_size(theme.text_size(TextSize::Base))
                        .text_color(colors.fg)
                        .child(label),
                )
            })
    }
}
