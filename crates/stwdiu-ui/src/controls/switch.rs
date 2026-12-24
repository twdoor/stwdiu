use gpui::{
    App, ElementId, FontWeight, IntoElement, ParentElement, RenderOnce, SharedString, Styled,
    Window, div, prelude::*, px,
};

use crate::theme::{ActiveTheme, TextSize};

type OnChange = Box<dyn Fn(bool, &mut Window, &mut App)>;

/// Stwdiu-styled binary switch built on `gpui_base::Switch`.
#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    on: bool,
    label: Option<SharedString>,
    aria_name: Option<SharedString>,
    disabled: bool,
    on_change: Option<OnChange>,
}

impl Switch {
    pub fn new(id: impl Into<ElementId>, on: bool) -> Self {
        Self {
            id: id.into(),
            on,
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

impl RenderOnce for Switch {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let aria = self
            .aria_name
            .or_else(|| self.label.clone())
            .unwrap_or_else(|| "Toggle".into());
        let track_bg = if self.on {
            colors.accent
        } else {
            colors.sunken
        };
        let track_border = if self.on {
            colors.accent
        } else {
            colors.border_strong
        };
        let thumb_bg = if self.on {
            colors.on_accent
        } else {
            colors.fg_muted
        };
        let focus_color = colors.focus;

        gpui_base::Switch::new(self.id)
            .checked(self.on)
            .disabled(self.disabled)
            .accessibility_label(aria)
            .when_some(self.on_change, |s, handler| {
                s.on_change(move |next, _, window, cx| handler(next, window, cx))
            })
            .flex()
            .items_center()
            .gap_2()
            .when(self.disabled, |s| s.opacity(0.45).cursor_not_allowed())
            .when(!self.disabled, |s| {
                s.cursor_pointer()
                    .focus_visible(move |st| {
                        st.rounded(theme.radius()).shadow(vec![gpui::BoxShadow {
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
                    .w(px(34.0))
                    .h(px(20.0))
                    .p(px(2.0))
                    .rounded_full()
                    .bg(track_bg)
                    .border_1()
                    .border_color(track_border)
                    .when(self.on, |track| track.justify_end())
                    .child(div().size(px(14.0)).rounded_full().bg(thumb_bg)),
            )
            .when_some(self.label, |s, label| {
                s.child(
                    div()
                        .text_size(theme.text_size(TextSize::Base))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(colors.fg)
                        .child(label),
                )
            })
    }
}
