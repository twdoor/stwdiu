use gpui::{App, Entity, IntoElement, MouseButton, RenderOnce, Window, div, prelude::*};

use crate::controls::{IconButton, TextInput};
use crate::icons::IconName;
use crate::layout::{icon, row};
use crate::theme::{ActiveTheme, ControlSize, IconSize, TextSize, corner_radius};

/// Styled container shell around a `TextInput` entity with optional icon and clear button.
#[derive(IntoElement)]
pub struct Field {
    state: Entity<TextInput>,
    size: ControlSize,
    clearable: bool,
    leading_icon: Option<IconName>,
}

impl Field {
    pub fn new(state: &Entity<TextInput>) -> Self {
        Self {
            state: state.clone(),
            size: ControlSize::Md,
            clearable: false,
            leading_icon: None,
        }
    }

    pub fn large(mut self) -> Self {
        self.size = ControlSize::Lg;
        self
    }

    pub fn compact(mut self) -> Self {
        self.size = ControlSize::Sm;
        self
    }

    pub fn clearable(mut self) -> Self {
        self.clearable = true;
        self
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.leading_icon = Some(icon);
        self
    }
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let input = self.state.read(cx);
        let focus = input.focus().clone();
        let theme = cx.theme();
        let colors = &theme.colors;
        let disabled = input.is_disabled();
        let background = if disabled {
            colors.sunken
        } else if focus.is_focused(window) {
            colors.surface.blend(colors.focus.opacity(0.12))
        } else {
            colors.surface
        };
        let text_size = if self.size == ControlSize::Sm {
            TextSize::Sm
        } else {
            TextSize::Base
        };
        let clear = self.state.clone();
        let can_clear = self.clearable && !input.is_empty() && !disabled;
        row()
            .gap_2()
            .px(theme.control_padding(self.size))
            .rounded(corner_radius(cx))
            .bg(background)
            .text_size(theme.text_size(text_size))
            .text_color(if disabled {
                colors.fg_disabled
            } else {
                colors.fg
            })
            .map(|field| {
                if input.is_multi_line() {
                    field.items_start().py_1p5()
                } else {
                    field.h(theme.control_height(self.size))
                }
            })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus, cx)
            })
            .when_some(self.leading_icon, |field, glyph| {
                field.child(
                    icon(
                        glyph,
                        if disabled {
                            colors.fg_disabled
                        } else {
                            colors.fg_muted
                        },
                    )
                    .size(if self.size == ControlSize::Sm {
                        IconSize::Sm
                    } else {
                        IconSize::Md
                    }),
                )
            })
            .child(div().min_w_0().flex_1().child(self.state))
            .when(can_clear, |field| {
                field.child(
                    IconButton::new(("input-clear", clear.entity_id()), IconName::CircleX)
                        .size(ControlSize::Sm)
                        .tooltip("Clear")
                        .on_click(move |_, window, cx| {
                            clear.update(cx, |input, cx| input.set_text("", window, cx));
                            window.focus(&clear.read(cx).focus().clone(), cx);
                        }),
                )
            })
    }
}
