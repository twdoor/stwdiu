use gpui::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, FontWeight, IntoElement, ParentElement,
    RenderOnce, Role, SharedString, StyleRefinement, Styled, Window, div, prelude::*, px, rems,
};

use crate::{
    icons::{Icon, IconName},
    overlays::Tooltip,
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

/// Contwr-styled borderless button built on `gpui_base::Button` for accessibility,
/// keyboard activation, and focus.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    aria_name: Option<SharedString>,
    tooltip: Option<SharedString>,
    variant: ButtonVariant,
    size: ControlSize,
    icon: Option<IconName>,
    trailing_icon: Option<IconName>,
    focus_handle: Option<FocusHandle>,
    selected: bool,
    disabled: bool,
    loading: bool,
    full_width: bool,
    style: StyleRefinement,
    on_click: Option<ClickHandler>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            aria_name: None,
            tooltip: None,
            variant: ButtonVariant::Subtle,
            size: ControlSize::Md,
            icon: None,
            trailing_icon: None,
            focus_handle: None,
            selected: false,
            disabled: false,
            loading: false,
            full_width: false,
            style: StyleRefinement::default(),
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

    pub fn subtle(self) -> Self {
        self.variant(ButtonVariant::Subtle)
    }

    pub fn ghost(self) -> Self {
        self.variant(ButtonVariant::Ghost)
    }

    pub fn danger(self) -> Self {
        self.variant(ButtonVariant::Danger)
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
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

    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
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

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let inactive = self.disabled || self.loading;
        let (bg, hover_bg, active_bg, fg) = match self.variant {
            ButtonVariant::Primary => (
                colors.accent,
                colors.accent_hover_color(),
                colors.accent_active_color(),
                colors.on_accent,
            ),
            ButtonVariant::Subtle => (
                if self.selected {
                    colors.control_active()
                } else {
                    colors.control_bg()
                },
                colors.control_hover(),
                colors.control_active(),
                colors.fg,
            ),
            ButtonVariant::Ghost => (
                if self.selected {
                    colors.active
                } else {
                    gpui::transparent_black()
                },
                colors.hover,
                colors.active,
                colors.fg,
            ),
            ButtonVariant::Danger => (
                colors.danger.opacity(0.14),
                colors.danger.opacity(0.22),
                colors.danger.opacity(0.30),
                colors.danger,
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
        let focus_width = px(theme.focus_ring_width);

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
            .when_some(self.tooltip, |b, tip| b.tooltip(Tooltip::text(tip)))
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
                            spread_radius: focus_width,
                            inset: false,
                        }])
                    })
            })
            .children(content);
        if self.variant == ButtonVariant::Primary {
            btn = btn.shadow_none();
        }
        btn.style().refine(&self.style);
        btn
    }
}
