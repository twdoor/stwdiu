use gpui::{
    App, ElementId, FocusHandle, Hsla, IntoElement, ParentElement, RenderOnce, SharedString,
    StyleRefinement, Styled, Window, div, prelude::*, px,
};
use gpui_base::CheckboxState;

use crate::{
    icons::{Icon, IconName},
    theme::{ActiveTheme, ControlSize, IconSize, Radius, TextSize},
};

type OnChange = Box<dyn Fn(bool, &mut Window, &mut App)>;

/// Contwr-styled borderless checkbox built on `gpui_base::Checkbox`.
#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    checked: bool,
    indeterminate: bool,
    label: Option<SharedString>,
    aria_name: Option<SharedString>,
    size: ControlSize,
    accent: Option<Hsla>,
    focus_handle: Option<FocusHandle>,
    disabled: bool,
    style: StyleRefinement,
    on_change: Option<OnChange>,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>, checked: bool) -> Self {
        Self {
            id: id.into(),
            checked,
            indeterminate: false,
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

    pub fn indeterminate(mut self, indeterminate: bool) -> Self {
        self.indeterminate = indeterminate;
        self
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

impl Styled for Checkbox {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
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
        let focus_width = px(theme.focus_ring_width);
        let accent = self.accent.unwrap_or(colors.accent);
        let filled = self.checked || self.indeterminate;
        let state = if self.indeterminate {
            CheckboxState::Indeterminate
        } else if self.checked {
            CheckboxState::Checked
        } else {
            CheckboxState::Unchecked
        };
        let box_bg = if filled {
            accent
        } else {
            colors.control_well()
        };
        let box_hover = if filled {
            if self.accent.is_some() {
                accent.blend(colors.on_accent.opacity(0.10))
            } else {
                colors.accent_hover_color()
            }
        } else {
            colors.control_well_hover()
        };
        let (box_sz, icon_sz) = match self.size {
            ControlSize::Sm => (px(14.0), IconSize::Xs),
            ControlSize::Md => (px(16.0), IconSize::Xs),
            ControlSize::Lg => (px(20.0), IconSize::Sm),
        };
        let radius = theme.radius_for(Radius::Sm);
        let inactive = self.disabled;

        let box_id = self.id.clone();
        let mut cb = gpui_base::Checkbox::new(self.id)
            .state(state)
            .disabled(inactive)
            .accessibility_label(aria)
            .when_some(self.focus_handle, |cb, handle| cb.track_focus(&handle))
            .when_some(self.on_change, |cb, handler| {
                cb.on_change(move |state, _, window, cx| {
                    handler(matches!(state, CheckboxState::Checked), window, cx)
                })
            })
            .flex()
            .items_center()
            .gap_2()
            .when(inactive, |cb| cb.opacity(0.45).cursor_not_allowed())
            .when(!inactive, |cb| {
                cb.cursor_pointer().focus_visible(move |st| {
                    st.rounded(radius).shadow(vec![gpui::BoxShadow {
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
                    .id((box_id, "box"))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(box_sz)
                    .rounded(radius)
                    .bg(box_bg)
                    .when(!inactive, |el| el.hover(move |s| s.bg(box_hover)))
                    .when(filled, |el| {
                        el.child(
                            Icon::new(if self.indeterminate {
                                IconName::Minus
                            } else {
                                IconName::Check
                            })
                            .size(icon_sz)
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
            });
        cb.style().refine(&self.style);
        cb
    }
}
