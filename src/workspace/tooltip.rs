use ely_core::{
    primitives::{FocusRing, Icon, IconName},
    theme::{ActiveTheme, ControlSize, IconSize, TextSize},
};
use gpui::{
    AnyView, App, ClickEvent, Context, ElementId, IntoElement, MouseButton, Pixels, Point, Render,
    RenderOnce, Role, SharedString, Window, div, prelude::*,
};

use super::edge_surface::{Cutout, PanelOrigin};
use crate::config::corner_radius;

pub(super) struct Tooltip {
    label: SharedString,
    pointer: Point<Pixels>,
}

impl Tooltip {
    pub fn text(label: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
        let label = label.into();
        move |window, cx| {
            cx.new(|_| Self {
                label: label.clone(),
                pointer: window.mouse_position(),
            })
            .into()
        }
    }
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div().pt(theme.cursor_offset()).child(Cutout::new(
            "tooltip-cutout",
            PanelOrigin::Pointer(self.pointer),
            div()
                .debug_selector(|| "stwdiu-tooltip".into())
                .max_w(theme.tooltip_max_width())
                .px_3()
                .py_1p5()
                .text_size(theme.text_size(TextSize::Sm))
                .text_color(theme.colors.fg)
                .child(self.label.clone()),
        ))
    }
}

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

// Ely's icon button builds its own tooltip. Use the same control metrics and
// give GPUI our tooltip view directly so every icon has the same cutout.
#[derive(IntoElement)]
pub(super) struct IconButton {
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
            label: glyph.name().into(),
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
                .aria_description(ely_core::i18n::text(cx, "state.unavailable", &[]))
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
