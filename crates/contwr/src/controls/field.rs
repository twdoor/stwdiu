use gpui::{
    AnyElement, App, Entity, Hsla, IntoElement, MouseButton, RenderOnce, StyleRefinement, Styled,
    Window, div, prelude::*,
};

use crate::controls::{IconButton, TextInput};
use crate::icons::IconName;
use crate::layout::{icon, row};
use crate::theme::{ActiveTheme, ControlSize, IconSize, TextSize, corner_radius};

/// Borderless container shell around a `TextInput` entity with optional icon, trailing slot,
/// and clear button.
#[derive(IntoElement)]
pub struct Field {
    state: Entity<TextInput>,
    size: ControlSize,
    clearable: bool,
    leading_icon: Option<IconName>,
    trailing: Option<AnyElement>,
    bg: Option<Hsla>,
    style: StyleRefinement,
}

impl Field {
    pub fn new(state: &Entity<TextInput>) -> Self {
        Self {
            state: state.clone(),
            size: ControlSize::Md,
            clearable: false,
            leading_icon: None,
            trailing: None,
            bg: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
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

    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing = Some(element.into_any_element());
        self
    }

    pub fn bg(mut self, color: impl Into<Hsla>) -> Self {
        self.bg = Some(color.into());
        self
    }
}

impl Styled for Field {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let input = self.state.read(cx);
        let focus = input.focus().clone();
        let theme = cx.theme();
        let colors = &theme.colors;
        let disabled = input.is_disabled();
        let base_bg = self.bg.unwrap_or_else(|| colors.control_bg());
        let background = if disabled {
            colors.sunken
        } else if focus.is_focused(window) {
            base_bg.blend(colors.focus.opacity(0.12))
        } else {
            base_bg
        };
        let text_size = if self.size == ControlSize::Sm {
            TextSize::Sm
        } else {
            TextSize::Base
        };
        let clear = self.state.clone();
        let can_clear = self.clearable && !input.is_empty() && !disabled;
        let mut field = row()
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
            .when(!disabled, |field| {
                field
                    .cursor_text()
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        window.focus(&focus, cx);
                        window.prevent_default();
                    })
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
            .when_some(self.trailing, |field, el| field.child(el));
        field.style().refine(&self.style);
        field
    }
}
