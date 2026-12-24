use gpui::{
    App, ClickEvent, ElementId, IntoElement, MouseButton, RenderOnce, Role, SharedString, Window,
    div, prelude::*,
};

use crate::icons::{Icon, IconName, IconNameExt};
use crate::overlays::Tooltip;
use crate::primitives::FocusRing;
use crate::theme::{ActiveTheme, ControlSize, IconSize, corner_radius};

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Square icon button whose hover tooltip shares the cutout surface aesthetic.
#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    glyph: IconName,
    label: SharedString,
    size: ControlSize,
    selected: bool,
    disabled: bool,
    click: Option<Click>,
}

impl IconButton {
    pub fn new(id: impl Into<ElementId>, glyph: IconName) -> Self {
        Self {
            id: id.into(),
            glyph,
            label: glyph.label(),
            size: ControlSize::default(),
            selected: false,
            disabled: false,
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

impl RenderOnce for IconButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let size = match self.size {
            ControlSize::Sm => IconSize::Xs,
            ControlSize::Md => IconSize::Sm,
            ControlSize::Lg => IconSize::Md,
        };
        let face = div()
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
            .when(self.selected, |button| button.bg(colors.active))
            .child(Icon::new(self.glyph).size(size).color(colors.fg));
        if self.disabled {
            return face
                .aria_description("Unavailable")
                .opacity(0.45)
                .cursor_not_allowed();
        }
        face.tab_index(0)
            .focus_ring(cx)
            .cursor_pointer()
            .hover(|style| style.bg(colors.hover))
            .active(|style| style.bg(colors.active))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .when_some(self.click, |button, click| button.on_click(click))
    }
}
