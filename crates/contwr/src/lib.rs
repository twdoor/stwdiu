pub mod canvas;
pub mod controls;
pub mod declarative;
pub mod display;
pub mod icons;
pub mod kanban;
pub mod layout;
#[cfg(feature = "lua")]
pub mod lua;
pub mod markdown;
pub mod overlays;
pub mod primitives;
pub mod search;
pub mod surfaces;
pub mod theme;

pub use icons::{Assets, Icon, IconName, IconNameExt, IconNamed, parse_icon_name, resolve_icon};
pub use theme::{ActiveTheme, IntoPx, Mode, Motion, Theme, Tone, corner_radius, page_radius};

/// Initializes `gpui-base` and Contwr's editorial theme global.
pub fn init(cx: &mut gpui::App) -> anyhow::Result<()> {
    gpui_base::init(cx);
    let theme = Theme::default();
    theme::sync_base_theme(&theme, cx);
    cx.set_global(theme);
    cx.bind_keys([
        gpui::KeyBinding::new("tab", primitives::FocusNext, None),
        gpui::KeyBinding::new("shift-tab", primitives::FocusPrev, None),
    ]);
    Ok(())
}

/// Initializes `gpui-base` and Contwr's theme for headless `#[gpui::test]` runs.
#[cfg(feature = "test-support")]
pub fn init_for_tests(cx: &mut gpui::App) {
    let _ = init(cx);
}
