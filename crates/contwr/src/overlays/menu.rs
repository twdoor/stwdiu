use gpui::{
    AnyElement, App, Div, MouseDownEvent, Pixels, Point, Role, SharedString, Stateful, Window, div,
    prelude::*, px,
};

use crate::icons::IconName;
use crate::layout::{column, icon, row};
use crate::surfaces::Cutout;
use crate::theme::{ActiveTheme, IntoPx, corner_radius};

pub fn menu_item(id: &'static str, label: String, glyph: IconName, cx: &App) -> Stateful<Div> {
    styled_menu_item(id, label, glyph, false, cx)
}

pub fn styled_menu_item(
    id: &'static str,
    label: String,
    glyph: IconName,
    danger: bool,
    cx: &App,
) -> Stateful<Div> {
    let colors = &cx.theme().colors;
    let selector = format!("context-menu/{id}/{label}");
    row()
        .id(SharedString::from(format!("{id}/{label}")))
        .debug_selector(move || selector.clone())
        .role(Role::Button)
        .tab_index(0)
        .px_2()
        .min_h(px(29.))
        .gap_2()
        .rounded(corner_radius(cx))
        .cursor_pointer()
        .hover(|style| style.bg(colors.hover))
        .focus_visible(|style| style.bg(colors.active))
        .when(danger, |row| row.text_color(colors.danger))
        .child(icon(
            glyph,
            if danger {
                colors.danger
            } else {
                colors.fg_muted
            },
        ))
        .child(div().truncate().child(label))
}

pub fn menu_panel(
    window: &Window,
    position: Point<Pixels>,
    body: Div,
    on_dismiss: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    menu_panel_with_width(window, position, 224, body, on_dismiss)
}

pub fn menu_panel_with_width(
    window: &Window,
    position: Point<Pixels>,
    width: impl IntoPx,
    body: Div,
    on_dismiss: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    Cutout::popup(
        window,
        "context-menu-cutout",
        position,
        column()
            .id("context-menu")
            .debug_selector(|| "context-menu-panel".into())
            .w(width.into_px())
            .p_2()
            .occlude()
            .overflow_y_scroll()
            .child(body.flex_shrink_0()),
        on_dismiss,
    )
}
