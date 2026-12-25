use std::time::Duration;

use gpui::{
    App, BoxShadow, Global, Hsla, Pixels, Rems, Rgba, WindowAppearance, point, px, rems, rgb, rgba,
};

/// Converts pixel lengths, floats, or integers into GPUI [`Pixels`].
///
/// Lets callers write `.edge_fade(24)`, `.edge_fade(24.5)`, or `.edge_fade(px(24.))`.
pub trait IntoPx {
    fn into_px(self) -> Pixels;
}

impl IntoPx for Pixels {
    fn into_px(self) -> Pixels {
        self
    }
}

impl IntoPx for f32 {
    fn into_px(self) -> Pixels {
        px(self)
    }
}

impl IntoPx for f64 {
    fn into_px(self) -> Pixels {
        px(self as f32)
    }
}

impl IntoPx for i32 {
    fn into_px(self) -> Pixels {
        px(self as f32)
    }
}

impl IntoPx for u32 {
    fn into_px(self) -> Pixels {
        px(self as f32)
    }
}

impl IntoPx for u16 {
    fn into_px(self) -> Pixels {
        px(f32::from(self))
    }
}

impl IntoPx for usize {
    fn into_px(self) -> Pixels {
        px(self as f32)
    }
}

/// Default enter/exit durations for surface transitions such as `Reveal` and `Cutout`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Motion {
    pub enter: Duration,
    pub exit: Duration,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            enter: Duration::from_millis(140),
            exit: Duration::from_millis(105),
        }
    }
}

/// Light or dark color mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    Light,
    #[default]
    Dark,
}

/// Semantic emphasis tone shared across controls, display widgets, and declarative UI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    #[default]
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
    Muted,
}

impl Tone {
    pub const ALL: [&'static str; 6] = [
        "neutral", "accent", "success", "warning", "danger", "muted",
    ];

    pub fn parse(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "accent" | "primary" | "info" => Self::Accent,
            "success" | "green" | "ok" => Self::Success,
            "warning" | "warn" | "yellow" => Self::Warning,
            "danger" | "error" | "red" => Self::Danger,
            "muted" | "subtle" => Self::Muted,
            _ => Self::Neutral,
        }
    }

    pub fn accent_color(self, colors: &Palette) -> Hsla {
        match self {
            Self::Neutral => colors.border,
            Self::Accent => colors.accent,
            Self::Success => colors.success,
            Self::Warning => colors.warning,
            Self::Danger => colors.danger,
            Self::Muted => colors.fg_muted,
        }
    }

    pub fn text_color(self, colors: &Palette) -> Hsla {
        match self {
            Self::Neutral => colors.fg,
            Self::Accent => colors.accent,
            Self::Success => colors.success,
            Self::Warning => colors.warning,
            Self::Danger => colors.danger,
            Self::Muted => colors.fg_muted,
        }
    }

    pub fn bar_color(self, colors: &Palette) -> Hsla {
        match self {
            Self::Success => colors.success,
            Self::Warning => colors.warning,
            Self::Danger => colors.danger,
            Self::Muted => colors.fg_muted,
            Self::Neutral | Self::Accent => colors.accent,
        }
    }
}

impl From<WindowAppearance> for Mode {
    fn from(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Mode::Dark,
            WindowAppearance::Light | WindowAppearance::VibrantLight => Mode::Light,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ControlSize {
    Sm,
    #[default]
    Md,
    Lg,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IconSize {
    Xs,
    Sm,
    #[default]
    Md,
    Lg,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextSize {
    Xs,
    Sm,
    #[default]
    Base,
    Lg,
    Xl,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Radius {
    Sm,
    #[default]
    Md,
    Lg,
    Xl,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Elevation {
    #[default]
    Raised,
    Floating,
    Modal,
}

/// Named hues matching `Palette::chart` (used by whiteboard shapes and sticky notes).
pub const HUE_NAMES: [&str; 8] = [
    "Blue", "Teal", "Ochre", "Rose", "Violet", "Green", "Rust", "Cyan",
];

/// Semantic color palette. Values mirror `ui-kit/tokens.toml`.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub bg: Hsla,
    pub sidebar: Hsla,
    pub surface: Hsla,
    pub overlay: Hsla,
    pub sunken: Hsla,
    pub border: Hsla,
    pub border_strong: Hsla,

    pub fg: Hsla,
    pub fg_muted: Hsla,
    pub fg_subtle: Hsla,
    pub fg_disabled: Hsla,

    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub accent_active: Hsla,
    pub on_accent: Hsla,
    pub link: Hsla,
    pub focus: Hsla,

    pub hover: Hsla,
    pub active: Hsla,
    pub selection: Hsla,
    pub text_selection: Hsla,

    pub danger: Hsla,
    pub danger_hover: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub warning_subtle: Hsla,
    pub info: Hsla,

    pub tooltip_bg: Hsla,
    pub tooltip_fg: Hsla,
    pub backdrop: Hsla,
    pub shadow: Hsla,

    pub chart: [Hsla; 8],
}

fn c(value: u32) -> Hsla {
    rgb(value).into()
}

fn ca(value: u32) -> Hsla {
    rgba(value).into()
}

impl Palette {
    pub fn dark() -> Self {
        let warning = c(0xe6a96b);
        Self {
            bg: c(0x17181e),
            sidebar: c(0x1c1e26),
            surface: c(0x20222a),
            overlay: c(0x262832),
            sunken: c(0x121318),
            border: c(0x343641),
            border_strong: c(0x464957),

            fg: c(0xe6e4df),
            fg_muted: c(0xa5a4ad),
            fg_subtle: c(0x80818c),
            fg_disabled: c(0x5b5d69),

            accent: c(0xd7b885),
            accent_hover: c(0xe2c69a),
            accent_active: c(0xc9a970),
            on_accent: c(0x241c10),
            link: c(0xd7b885),
            focus: c(0xe6cf9f),

            hover: ca(0xffffff0d),
            active: ca(0xffffff14),
            selection: ca(0xd7b88538),
            text_selection: ca(0xd7b88540),

            danger: c(0xf19898),
            danger_hover: c(0xf5adad),
            success: c(0x9cc7a1),
            warning,
            warning_subtle: warning.opacity(0.14),
            info: c(0x93b4d4),

            tooltip_bg: c(0x2a2c37),
            tooltip_fg: c(0xefede8),
            backdrop: ca(0x0b0c10cc),
            shadow: ca(0x00000066),

            chart: [
                c(0x6e9fd4),
                c(0x63b5a7),
                c(0xd7b885),
                c(0xd98992),
                c(0xa892d6),
                c(0x8fbc8b),
                c(0xd99068),
                c(0x70bcd4),
            ],
        }
    }

    pub fn light() -> Self {
        let warning = c(0x9a6212);
        Self {
            bg: c(0xf7f4ee),
            sidebar: c(0xf1ede4),
            surface: c(0xfbf9f5),
            overlay: c(0xfffdf9),
            sunken: c(0xece7dc),
            border: c(0xddd6c9),
            border_strong: c(0xc6bca9),

            fg: c(0x26241f),
            fg_muted: c(0x6b675f),
            fg_subtle: c(0x6f6a5f),
            fg_disabled: c(0xb3ada1),

            accent: c(0x8f6427),
            accent_hover: c(0x7d5620),
            accent_active: c(0x6a471a),
            on_accent: c(0xfffaf0),
            link: c(0x8a6025),
            focus: c(0x8f6427),

            hover: ca(0x26241f12),
            active: ca(0x26241f1f),
            selection: ca(0x9a6f2f33),
            text_selection: ca(0x9a6f2f3d),

            danger: c(0xa53b3b),
            danger_hover: c(0x8d3030),
            success: c(0x3f6b45),
            warning,
            warning_subtle: warning.opacity(0.12),
            info: c(0x3c5a7a),

            tooltip_bg: c(0x26241f),
            tooltip_fg: c(0xf7f4ee),
            backdrop: ca(0x1c1a1780),
            shadow: ca(0x1c1a1724),

            chart: [
                c(0x2d5fa3),
                c(0x1f7a6f),
                c(0x9e6a19),
                c(0x9e404e),
                c(0x6b4ea3),
                c(0x3f6b45),
                c(0xa34d22),
                c(0x226e8c),
            ],
        }
    }

    pub fn hue(&self, hue: usize, owner: impl std::fmt::Display) -> Hsla {
        *self
            .chart
            .get(hue)
            .unwrap_or_else(|| panic!("{owner}: no chart hue {hue}"))
    }

    /// Subtle filled resting surface for borderless controls across dark, light, and custom themes.
    pub fn control_bg(&self) -> Hsla {
        self.surface.blend(self.fg.opacity(0.06))
    }

    /// Hovered tonal fill for borderless controls.
    pub fn control_hover(&self) -> Hsla {
        self.surface.blend(self.fg.opacity(0.11)).blend(self.hover)
    }

    /// Pressed/active tonal fill for borderless controls.
    pub fn control_active(&self) -> Hsla {
        self.surface.blend(self.fg.opacity(0.16)).blend(self.active)
    }

    /// Borderless recessed well for slider tracks, off switches, unchecked boxes, and progress bars.
    pub fn control_well(&self) -> Hsla {
        self.fg.opacity(0.15)
    }

    /// Hovered tonal fill for recessed control wells.
    pub fn control_well_hover(&self) -> Hsla {
        self.fg.opacity(0.22)
    }

    /// Accent hover color, synthesizing a tonal shift when custom palettes leave `accent_hover == accent`.
    pub fn accent_hover_color(&self) -> Hsla {
        if self.accent_hover != self.accent {
            self.accent_hover
        } else {
            self.accent.blend(self.on_accent.opacity(0.10))
        }
    }

    /// Accent active/pressed color, synthesizing a tonal shift when custom palettes leave `accent_active == accent`.
    pub fn accent_active_color(&self) -> Hsla {
        if self.accent_active != self.accent {
            self.accent_active
        } else {
            self.accent.blend(self.on_accent.opacity(0.18))
        }
    }
}

/// Global Contwr design theme. Mutate through `Theme::update` so `gpui-base` stays synced.
#[derive(Clone, Debug)]
pub struct Theme {
    mode: Mode,
    pub colors: Palette,
    pub radius_px: f32,
    pub font_family: gpui::SharedString,
    pub mono_family: gpui::SharedString,
    pub steady_caret: bool,
    pub scroll_edge_fade: f32,
    pub edge_shadow: f32,
    pub edge_shadow_opacity: f32,
    pub page_radius_scale: f32,
    pub focus_ring_width: f32,
    pub tooltip_max_width_px: f32,
    pub motion: Motion,
}

impl Global for Theme {}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

impl Theme {
    pub fn dark() -> Self {
        Self::with_palette(Mode::Dark, Palette::dark())
    }

    pub fn light() -> Self {
        Self::with_palette(Mode::Light, Palette::light())
    }

    pub fn with_palette(mode: Mode, colors: Palette) -> Self {
        Self {
            mode,
            colors,
            radius_px: 6.0,
            font_family: "DejaVu Serif".into(),
            mono_family: "JetBrains Mono".into(),
            steady_caret: true,
            scroll_edge_fade: 21.0,
            edge_shadow: 5.5,
            edge_shadow_opacity: 1.0,
            page_radius_scale: 2.0,
            focus_ring_width: 2.0,
            tooltip_max_width_px: 280.0,
            motion: Motion::default(),
        }
    }
    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn is_dark(&self) -> bool {
        self.mode == Mode::Dark
    }

    pub fn set_mode_now(mode: Mode, cx: &mut App) {
        let palette = match mode {
            Mode::Light => Palette::light(),
            Mode::Dark => Palette::dark(),
        };
        Self::update(cx, |theme| {
            theme.mode = mode;
            theme.colors = palette;
        });
    }

    pub fn update(cx: &mut App, f: impl FnOnce(&mut Self)) {
        if !cx.has_global::<Self>() {
            cx.set_global(Self::default());
        }
        let snapshot = {
            let theme = cx.global_mut::<Self>();
            f(theme);
            theme.clone()
        };
        sync_base_theme(&snapshot, cx);
    }

    pub fn radius(&self) -> Pixels {
        px(self.radius_px)
    }

    pub fn radius_for(&self, step: Radius) -> Pixels {
        let scale = (self.radius_px / 6.0).max(0.0);
        px(match step {
            Radius::Sm => 4.0 * scale,
            Radius::Md => 6.0 * scale,
            Radius::Lg => 8.0 * scale,
            Radius::Xl => 12.0 * scale,
        })
    }

    pub fn control_height(&self, size: ControlSize) -> Rems {
        rems(
            match size {
                ControlSize::Sm => 26.0,
                ControlSize::Md => 30.0,
                ControlSize::Lg => 36.0,
            } / 16.0,
        )
    }

    pub fn control_padding(&self, size: ControlSize) -> Rems {
        rems(
            match size {
                ControlSize::Sm => 8.0,
                ControlSize::Md => 12.0,
                ControlSize::Lg => 16.0,
            } / 16.0,
        )
    }

    pub fn icon_size(&self, size: IconSize) -> Rems {
        rems(
            match size {
                IconSize::Xs => 12.0,
                IconSize::Sm => 14.0,
                IconSize::Md => 16.0,
                IconSize::Lg => 20.0,
            } / 16.0,
        )
    }

    pub fn text_size(&self, size: TextSize) -> Rems {
        rems(
            match size {
                TextSize::Xs => 11.0,
                TextSize::Sm => 12.0,
                TextSize::Base => 13.0,
                TextSize::Lg => 16.0,
                TextSize::Xl => 20.0,
            } / 16.0,
        )
    }

    pub fn underline_thickness(&self) -> Pixels {
        px(1.0)
    }

    pub fn cursor_offset(&self) -> Pixels {
        px(16.0)
    }

    pub fn radius_rems(&self) -> Rems {
        rems(self.radius_px / 16.0)
    }

    pub fn page_radius(&self) -> Rems {
        self.radius_rems() * self.page_radius_scale.max(0.0)
    }

    pub fn tooltip_max_width(&self) -> Pixels {
        px(self.tooltip_max_width_px)
    }

    pub fn elevation(&self, level: Elevation) -> Vec<BoxShadow> {
        let shadow = self.colors.shadow;
        match level {
            Elevation::Raised => vec![BoxShadow {
                color: shadow.opacity(0.28),
                offset: point(px(0.0), px(1.0)),
                blur_radius: px(2.0),
                spread_radius: px(0.0),
                inset: false,
            }],
            Elevation::Floating => vec![
                BoxShadow {
                    color: shadow.opacity(0.4),
                    offset: point(px(0.0), px(4.0)),
                    blur_radius: px(12.0),
                    spread_radius: px(0.0),
                    inset: false,
                },
                BoxShadow {
                    color: shadow.opacity(0.2),
                    offset: point(px(0.0), px(1.0)),
                    blur_radius: px(3.0),
                    spread_radius: px(0.0),
                    inset: false,
                },
            ],
            Elevation::Modal => vec![BoxShadow {
                color: shadow.opacity(0.55),
                offset: point(px(0.0), px(12.0)),
                blur_radius: px(32.0),
                spread_radius: px(0.0),
                inset: false,
            }],
        }
    }
}

pub trait ActiveTheme {
    fn theme(&self) -> &Theme;
}

impl ActiveTheme for App {
    fn theme(&self) -> &Theme {
        self.global::<Theme>()
    }
}

pub fn corner_radius(cx: &App) -> Rems {
    cx.theme().radius_rems()
}

pub fn page_radius(cx: &App) -> Rems {
    cx.theme().page_radius()
}

/// Formats an RGB color as `#rrggbb`.
pub fn hex(color: Rgba) -> String {
    let r = (color.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (color.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (color.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Projects Contwr's semantic tokens onto `gpui_base::Theme` so Base widgets stay visually unified.
pub(crate) fn sync_base_theme(theme: &Theme, cx: &mut App) {
    let base = gpui_base::Theme::global_mut(cx);
    base.appearance = match theme.mode {
        Mode::Light => gpui_base::ThemeAppearance::Light,
        Mode::Dark => gpui_base::ThemeAppearance::Dark,
    };
    let c = &theme.colors;
    let colors = &mut base.tokens.colors;
    colors.background = c.bg;
    colors.foreground = c.fg;
    colors.surface = c.surface;
    colors.surface_foreground = c.fg;
    colors.primary = c.accent;
    colors.primary_foreground = c.on_accent;
    colors.secondary = c.hover;
    colors.secondary_foreground = c.fg;
    colors.muted = c.sunken;
    colors.muted_foreground = c.fg_muted;
    colors.accent = c.accent;
    colors.accent_foreground = c.on_accent;
    colors.destructive = c.danger;
    colors.destructive_foreground = c.on_accent;
    colors.border = c.border;
    colors.input = c.border;
    colors.ring = c.focus;
    colors.selection = c.text_selection;

    let radius = &mut base.tokens.radius;
    radius.sm = theme.radius_for(Radius::Sm);
    radius.md = theme.radius_for(Radius::Md);
    radius.lg = theme.radius_for(Radius::Lg);
    radius.xl = theme.radius_for(Radius::Xl);

    base.cursor_blink = if theme.steady_caret {
        gpui_base::input::CursorBlink::steady()
    } else {
        gpui_base::input::CursorBlink::default()
    };
    base.scrollbar = gpui_base::ScrollbarTheme::new()
        .with_mode(gpui_base::ScrollbarMode::Scrolling)
        .with_styles(
            gpui_base::ScrollbarStyles::default()
                .track(|t| t.bg(gpui::transparent_black()))
                .thumb(|t| {
                    t.bg(c.fg_subtle.opacity(0.45))
                        .width(px(5.0))
                        .radius(px(999.0))
                        .inset(px(3.0))
                })
                .thumb_active(|t| {
                    t.bg(c.fg_muted.opacity(0.75))
                        .width(px(6.0))
                        .radius(px(999.0))
                        .inset(px(2.5))
                }),
        );
}
