use gpui::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, FontWeight, IntoElement, ParentElement,
    RenderOnce, Role, SharedString, Styled, Window, div, prelude::*, px, rems,
};

use crate::{
    icons::{Icon, IconName},
    theme::{ActiveTheme, ControlSize, IconSize, TextSize},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    #[default]
    Subtle,
    Ghost,
    Danger,
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Stwdiu-styled button built on `gpui_base::Button` for accessibility, keyboard activation, and focus.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    aria_name: Option<SharedString>,
    variant: ButtonVariant,
    size: ControlSize,
    icon: Option<IconName>,
    trailing_icon: Option<IconName>,
    focus_handle: Option<FocusHandle>,
    disabled: bool,
    loading: bool,
    full_width: bool,
    on_click: Option<ClickHandler>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            aria_name: None,
            variant: ButtonVariant::Subtle,
            size: ControlSize::Md,
            icon: None,
            trailing_icon: None,
            focus_handle: None,
            disabled: false,
            loading: false,
            full_width: false,
            on_click: None,
        }
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn primary(self) -> Self {
        self.variant(ButtonVariant::Primary)
    }

    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn trailing_icon(mut self, icon: IconName) -> Self {
        self.trailing_icon = Some(icon);
        self
    }

    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.aria_name = Some(name.into());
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

    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    pub fn full_width(mut self) -> Self {
        self.full_width = true;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let inactive = self.disabled || self.loading;
        let (bg, hover_bg, active_bg, fg, border) = match self.variant {
            ButtonVariant::Primary => (
                colors.accent,
                colors.accent_hover,
                colors.accent_active,
                colors.on_accent,
                None,
            ),
            ButtonVariant::Subtle => (
                colors.surface,
                colors.hover,
                colors.active,
                colors.fg,
                Some(colors.border),
            ),
            ButtonVariant::Ghost => (
                gpui::transparent_black(),
                colors.hover,
                colors.active,
                colors.fg,
                None,
            ),
            ButtonVariant::Danger => (
                colors.danger.opacity(0.14),
                colors.danger.opacity(0.22),
                colors.danger.opacity(0.28),
                colors.danger,
                Some(colors.danger.opacity(0.35)),
            ),
        };
        let icon_size = match self.size {
            ControlSize::Sm => IconSize::Xs,
            ControlSize::Md => IconSize::Sm,
            ControlSize::Lg => IconSize::Md,
        };
        let text_size = match self.size {
            ControlSize::Sm => TextSize::Sm,
            ControlSize::Md | ControlSize::Lg => TextSize::Base,
        };
        let radius = theme.radius();
        let label_text = self.aria_name.unwrap_or_else(|| self.label.clone());
        let focus_color = colors.focus;

        let mut content: Vec<AnyElement> = Vec::with_capacity(3);
        if let Some(glyph) = self.icon {
            content.push(
                Icon::new(glyph)
                    .size(icon_size)
                    .color(fg)
                    .into_any_element(),
            );
        }
        if !self.label.is_empty() {
            content.push(div().truncate().child(self.label).into_any_element());
        }
        if let Some(glyph) = self.trailing_icon {
            content.push(
                Icon::new(glyph)
                    .size(icon_size)
                    .color(fg)
                    .into_any_element(),
            );
        }

        let mut btn = gpui_base::Button::new(self.id)
            .role(Role::Button)
            .accessibility_label(label_text)
            .disabled(inactive)
            .when_some(self.focus_handle, |b, handle| b.track_focus(&handle))
            .when_some(self.on_click, |b, handler| {
                b.on_click(move |event, window, cx| handler(event, window, cx))
            })
            .flex()
            .items_center()
            .justify_center()
            .gap(rems(0.375))
            .h(theme.control_height(self.size))
            .px(theme.control_padding(self.size))
            .rounded(radius)
            .bg(bg)
            .text_size(theme.text_size(text_size))
            .font_weight(FontWeight::MEDIUM)
            .text_color(fg)
            .when(self.full_width, |b| b.w_full())
            .when(!self.full_width, |b| b.flex_none())
            .when_some(border, |b, color| b.border_1().border_color(color))
            .when(inactive, |b| b.opacity(0.45).cursor_not_allowed())
            .when(!inactive, |b| {
                b.cursor_pointer()
                    .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                        window.prevent_default()
                    })
                    .hover(move |s| s.bg(hover_bg))
                    .active(move |s| s.bg(active_bg))
                    .focus_visible(move |s| {
                        s.shadow(vec![gpui::BoxShadow {
                            color: focus_color,
                            offset: gpui::point(px(0.0), px(0.0)),
                            blur_radius: px(0.0),
                            spread_radius: px(2.0),
                            inset: false,
                        }])
                    })
            })
            .children(content);
        if self.variant == ButtonVariant::Primary {
            btn = btn.shadow_none();
        }
        btn
    }
}

#[allow(dead_code)]
fn _keep_px() {
    let _ = px(0.0);
}
