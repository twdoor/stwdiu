use gpui::{
    App, ElementId, FocusHandle, FontWeight, Hsla, IntoElement, ParentElement, RenderOnce,
    SharedString, StyleRefinement, Styled, Window, div, prelude::*, px,
};

use crate::theme::{ActiveTheme, ControlSize, Elevation, TextSize};

type OnChange = Box<dyn Fn(bool, &mut Window, &mut App)>;

/// Contwr-styled borderless binary switch built on `gpui_base::Switch`.
#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    on: bool,
    label: Option<SharedString>,
    aria_name: Option<SharedString>,
    size: ControlSize,
    accent: Option<Hsla>,
    focus_handle: Option<FocusHandle>,
    disabled: bool,
    style: StyleRefinement,
    on_change: Option<OnChange>,
}

impl Switch {
    pub fn new(id: impl Into<ElementId>, on: bool) -> Self {
        Self {
            id: id.into(),
            on,
            label: None,
            aria_name: None,
            size: ControlSize::Md,
            accent: None,
            focus_handle: None,
            disabled: false,
            style: StyleRefinement::default(),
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

    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }

    pub fn accent(mut self, color: impl Into<Hsla>) -> Self {
        self.accent = Some(color.into());
        self
    }

    pub fn focus_handle(mut self, handle: &FocusHandle) -> Self {
        self.focus_handle = Some(handle.clone());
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

impl Styled for Switch {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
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
        let accent = self.accent.unwrap_or(colors.accent);
        let track_bg = if self.on {
            accent
        } else {
            colors.control_well()
        };
        let track_hover = if self.on {
            if self.accent.is_some() {
                accent.blend(colors.on_accent.opacity(0.10))
            } else {
                colors.accent_hover_color()
            }
        } else {
            colors.control_well_hover()
        };
        let thumb_bg = if self.on {
            colors.on_accent
        } else {
            colors.fg_muted
        };
        let (track_w, track_h, pad, thumb_sz) = match self.size {
            ControlSize::Sm => (px(28.0), px(16.0), px(2.0), px(12.0)),
            ControlSize::Md => (px(36.0), px(20.0), px(3.0), px(14.0)),
            ControlSize::Lg => (px(44.0), px(24.0), px(3.0), px(18.0)),
        };
        let focus_color = colors.focus;
        let focus_width = px(theme.focus_ring_width);
        let thumb_shadow = theme.elevation(Elevation::Raised);
        let inactive = self.disabled;

        let track_id = self.id.clone();
        let mut sw = gpui_base::Switch::new(self.id)
            .checked(self.on)
            .disabled(inactive)
            .accessibility_label(aria)
            .when_some(self.focus_handle, |s, handle| s.track_focus(&handle))
            .when_some(self.on_change, |s, handler| {
                s.on_change(move |next, _, window, cx| handler(next, window, cx))
            })
            .flex()
            .items_center()
            .gap_2()
            .when(inactive, |s| s.opacity(0.45).cursor_not_allowed())
            .when(!inactive, |s| {
                s.cursor_pointer().focus_visible(move |st| {
                    st.rounded(theme.radius()).shadow(vec![gpui::BoxShadow {
                        color: focus_color,
                        offset: gpui::point(px(0.0), px(0.0)),
                        blur_radius: px(0.0),
                        spread_radius: focus_width,
                        inset: false,
                    }])
                })
            })
            .child(
                div()
                    .id((track_id, "track"))
                    .flex_none()
                    .flex()
                    .items_center()
                    .w(track_w)
                    .h(track_h)
                    .p(pad)
                    .rounded_full()
                    .bg(track_bg)
                    .when(!inactive, |track| track.hover(move |s| s.bg(track_hover)))
                    .when(self.on, |track| track.justify_end())
                    .child(
                        div()
                            .size(thumb_sz)
                            .rounded_full()
                            .bg(thumb_bg)
                            .shadow(thumb_shadow),
                    ),
            )
            .when_some(self.label, |s, label| {
                s.child(
                    div()
                        .text_size(theme.text_size(TextSize::Base))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(colors.fg)
                        .child(label),
                )
            });
        sw.style().refine(&self.style);
        sw
    }
}
