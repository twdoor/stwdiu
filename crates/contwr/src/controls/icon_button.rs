use gpui::{
    App, ClickEvent, ElementId, FocusHandle, Hsla, IntoElement, MouseButton, RenderOnce, Role,
    SharedString, StyleRefinement, Styled, Window, div, prelude::*,
};

use crate::controls::ButtonVariant;
use crate::icons::{Icon, IconName, IconNameExt};
use crate::overlays::Tooltip;
use crate::primitives::FocusRing;
use crate::theme::{ActiveTheme, ControlSize, IconSize, corner_radius};

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Square borderless icon button whose hover tooltip shares the cutout surface aesthetic.
#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    glyph: IconName,
    label: SharedString,
    size: ControlSize,
    variant: ButtonVariant,
    color: Option<Hsla>,
    focus_handle: Option<FocusHandle>,
    selected: bool,
    disabled: bool,
    style: StyleRefinement,
    click: Option<Click>,
}

impl IconButton {
    pub fn new(id: impl Into<ElementId>, glyph: IconName) -> Self {
        Self {
            id: id.into(),
            glyph,
            label: glyph.label(),
            size: ControlSize::default(),
            variant: ButtonVariant::Ghost,
            color: None,
            focus_handle: None,
            selected: false,
            disabled: false,
            style: StyleRefinement::default(),
            click: None,
        }
    }

    pub fn tooltip(mut self, title: impl Into<SharedString>) -> Self {
        self.label = title.into();
        self
    }

    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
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

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn on_click(
        mut self,
        click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.click = Some(Box::new(click));
        self
    }
}

impl Styled for IconButton {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for IconButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let size = match self.size {
            ControlSize::Sm => IconSize::Xs,
            ControlSize::Md => IconSize::Sm,
            ControlSize::Lg => IconSize::Md,
        };
        let (bg, hover_bg, active_bg, default_fg) = match self.variant {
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
        let mut face = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.label.clone())
            .tooltip(Tooltip::text(self.label))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(theme.control_height(self.size))
            .rounded(corner_radius(cx))
            .bg(bg)
            .child(Icon::new(self.glyph).size(size).color(self.color.unwrap_or(default_fg)));
        face.style().refine(&self.style);
        if self.disabled {
            return face
                .aria_description("Unavailable")
                .opacity(0.45)
                .cursor_not_allowed();
        }
        face.when_some(self.focus_handle, |button, handle| button.track_focus(&handle))
            .tab_index(0)
            .focus_ring(cx)
            .cursor_pointer()
            .hover(move |style| style.bg(hover_bg))
            .active(move |style| style.bg(active_bg))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .when_some(self.click, |button, click| button.on_click(click))
    }
}
