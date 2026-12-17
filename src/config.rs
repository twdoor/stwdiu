pub mod keybinds;

use std::{
    collections::BTreeMap,
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use chrono::{Days, NaiveDate};
use ely_core::theme::{ActiveTheme, Mode, Palette, Radius, Theme};
use gpui::{App, Hsla, Rems, rgb};
use serde::{Deserialize, Serialize};
use toml::{Table, Value};

const DEFAULT: &str = include_str!("../config/config.toml");
const ELY_MEDIUM_RADIUS_PX: f32 = 6.0;
pub const MAX_CORNER_RADIUS: f32 = 12.0;

pub fn corner_radius(cx: &App) -> Rems {
    cx.theme().radius(Radius::Md)
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Appearance {
    mode: ColorMode,
    pub typography: Typography,
    pub layout: Layout,
    colors: Colors,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preference {
    Font,
    Size,
    Leading,
    Measure,
    Sidebar,
    CornerRadius,
    ReduceMotion,
    WritingHints,
    AutoPairs,
    SmartTypography,
    TypewriterMode,
    FocusMode,
    Spellcheck,
    SpellcheckLanguage,
    VaultSpellcheckLanguage,
    Background,
    SidebarColor,
    Surface,
    Text,
    Muted,
    Accent,
    AccentText,
    Border,
    Error,
}

impl Preference {
    pub const PALETTE: [Self; 9] = [
        Self::Background,
        Self::SidebarColor,
        Self::Surface,
        Self::Text,
        Self::Muted,
        Self::Accent,
        Self::AccentText,
        Self::Border,
        Self::Error,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Font => "Writing font",
            Self::Size => "Font size",
            Self::Leading => "Line height",
            Self::Measure => "Writing width",
            Self::Sidebar => "Sidebar width",
            Self::CornerRadius => "Corner radius",
            Self::ReduceMotion => "Reduce motion",
            Self::WritingHints => "Show writing hints",
            Self::AutoPairs => "Pair brackets, quotes and Markdown marks",
            Self::SmartTypography => "Smart quotes, em-dashes and ellipses",
            Self::TypewriterMode => "Typewriter scrolling (center active line)",
            Self::FocusMode => "Focus dimming (fade surrounding paragraphs)",
            Self::Spellcheck => "Check spelling",
            Self::SpellcheckLanguage => "Default language",
            Self::VaultSpellcheckLanguage => "This vault's language",
            Self::Background => "Background",
            Self::SidebarColor => "Pane background",
            Self::Surface => "Surface",
            Self::Text => "Text",
            Self::Muted => "Muted text",
            Self::Accent => "Accent",
            Self::AccentText => "Text on accent",
            Self::Border => "Border",
            Self::Error => "Error",
        }
    }

    fn key(self) -> (&'static str, &'static str) {
        match self {
            Self::Font => ("typography", "writing_font"),
            Self::Size => ("typography", "writing_size"),
            Self::Leading => ("typography", "line_height"),
            Self::Measure => ("layout", "writing_width"),
            Self::Sidebar => ("layout", "sidebar_width"),
            Self::CornerRadius => ("layout", "corner_radius"),
            Self::ReduceMotion => ("layout", "reduce_motion"),
            Self::WritingHints => ("layout", "writing_hints"),
            Self::AutoPairs => ("layout", "auto_pairs"),
            Self::SmartTypography => ("layout", "smart_typography"),
            Self::TypewriterMode => ("layout", "typewriter_mode"),
            Self::FocusMode => ("layout", "focus_mode"),
            Self::Spellcheck => ("layout", "spellcheck"),
            Self::SpellcheckLanguage | Self::VaultSpellcheckLanguage => {
                ("layout", "spellcheck_language")
            }
            Self::Background => ("colors", "background"),
            Self::SidebarColor => ("colors", "sidebar"),
            Self::Surface => ("colors", "surface"),
            Self::Text => ("colors", "text_primary"),
            Self::Muted => ("colors", "text_muted"),
            Self::Accent => ("colors", "accent_primary"),
            Self::AccentText => ("colors", "accent_text"),
            Self::Border => ("colors", "border"),
            Self::Error => ("colors", "error"),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum ColorMode {
    Light,
    Dark,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Typography {
    pub writing_font: String,
    pub writing_size: f32,
    pub line_height: f32,
}

impl Typography {
    fn writing_family(&self, cx: &App) -> gpui::SharedString {
        let fonts = cx.text_system().all_font_names();
        if fonts.is_empty() || fonts.iter().any(|name| name == &self.writing_font) {
            return self.writing_font.clone().into();
        }
        for fallback in ["Inter", "DejaVu Serif"] {
            if fonts.iter().any(|name| name == fallback) {
                return fallback.to_owned().into();
            }
        }
        gpui::Font::default().family
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Layout {
    pub writing_hints: bool,
    pub auto_pairs: bool,
    #[serde(default)]
    pub smart_typography: bool,
    #[serde(default)]
    pub typewriter_mode: bool,
    #[serde(default)]
    pub focus_mode: bool,
    #[serde(default = "default_spellcheck")]
    pub spellcheck: bool,
    #[serde(default = "default_spellcheck_language")]
    pub spellcheck_language: String,
    pub reduce_motion: bool,
    pub corner_radius: f32,
    pub sidebar_width: f32,
    pub writing_width: f32,
}

fn default_spellcheck() -> bool {
    true
}

fn default_spellcheck_language() -> String {
    "auto".to_owned()
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Colors {
    background: HexColor,
    sidebar: HexColor,
    surface: HexColor,
    text_primary: HexColor,
    text_muted: HexColor,
    accent_primary: HexColor,
    accent_text: HexColor,
    border: HexColor,
    error: HexColor,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(try_from = "String")]
struct HexColor(u32);

impl TryFrom<String> for HexColor {
    type Error = anyhow::Error;

    fn try_from(value: String) -> Result<Self> {
        let hex = value
            .strip_prefix('#')
            .context("Expected a #rrggbb color")?;
        ensure!(
            hex.len() == 6 && hex.bytes().all(|digit| digit.is_ascii_hexdigit()),
            "Expected a #rrggbb color, got {value}"
        );
        Ok(Self(u32::from_str_radix(hex, 16)?))
    }
}

impl From<HexColor> for Hsla {
    fn from(value: HexColor) -> Self {
        rgb(value.0).into()
    }
}

impl Appearance {
    pub fn is_dark(&self) -> bool {
        self.mode == ColorMode::Dark
    }

    pub fn palette_color(&self, preference: Preference) -> Hsla {
        match preference {
            Preference::Background => self.colors.background,
            Preference::SidebarColor => self.colors.sidebar,
            Preference::Surface => self.colors.surface,
            Preference::Text => self.colors.text_primary,
            Preference::Muted => self.colors.text_muted,
            Preference::Accent => self.colors.accent_primary,
            Preference::AccentText => self.colors.accent_text,
            Preference::Border => self.colors.border,
            Preference::Error => self.colors.error,
            _ => unreachable!("only palette preferences have colors"),
        }
        .into()
    }

    pub fn defaults() -> Self {
        let table: Table = toml::from_str(DEFAULT).expect("embedded config is valid");
        table["appearance"]
            .clone()
            .try_into()
            .expect("embedded appearance is valid")
    }

    pub fn load(directory: &Path) -> Result<Self> {
        let path = directory.join("config.toml");
        Self::load_config(&path, read_toml(&path, true)?)
    }

    fn load_config(path: &Path, config: Option<Table>) -> Result<Self> {
        let mut merged: Table = toml::from_str(DEFAULT)?;
        merged.remove("include");
        if let Some(config) = config {
            add_layer(&mut merged, path, config, &mut Vec::new())?;
        } else {
            let theme = path.with_file_name("theme.toml");
            if let Some(layer) = read_toml(&theme, true)? {
                add_layer(&mut merged, &theme, layer, &mut Vec::new())?;
            }
        }
        let appearance: Self = merged
            .remove("appearance")
            .context("Missing [appearance]")?
            .try_into()?;
        let typography = &appearance.typography;
        let layout = &appearance.layout;
        ensure!(
            (0.0..=MAX_CORNER_RADIUS).contains(&layout.corner_radius),
            "corner_radius must be between 0 and {MAX_CORNER_RADIUS}"
        );
        ensure!(
            (12.0..=32.0).contains(&typography.writing_size),
            "writing_size must be between 12 and 32"
        );
        ensure!(
            (typography.writing_size..=56.0).contains(&typography.line_height),
            "line_height must be at least writing_size and at most 56"
        );
        ensure!(
            (160.0..=350.0).contains(&layout.sidebar_width),
            "sidebar_width must be between 160 and 350"
        );
        ensure!(
            (340.0..=1100.0).contains(&layout.writing_width),
            "writing_width must be between 340 and 1100"
        );
        Ok(appearance)
    }

    pub fn apply(&self, previous: Option<&Self>, cx: &mut App) {
        cx.set_reduce_motion(self.layout.reduce_motion);
        let (mode, mut palette) = match self.mode {
            ColorMode::Light => (Mode::Light, Palette::light(false)),
            ColorMode::Dark => (Mode::Dark, Palette::dark(false)),
        };
        let colors = &self.colors;
        palette.bg = colors.background.into();
        palette.surface = colors.surface.into();
        palette.overlay = palette.surface;
        palette.sunken = colors.sidebar.into();
        palette.fg = colors.text_primary.into();
        palette.tooltip_bg = palette.overlay;
        palette.tooltip_fg = palette.fg;
        palette.fg_muted = colors.text_muted.into();
        palette.fg_subtle = palette.fg_muted;
        palette.accent = colors.accent_primary.into();
        palette.accent_hover = palette.accent;
        palette.link = palette.accent;
        palette.focus = palette.accent;
        palette.selection = palette.accent.opacity(0.22);
        palette.hover = palette.accent.opacity(0.09);
        palette.active = palette.accent.opacity(0.15);
        palette.on_accent = colors.accent_text.into();
        palette.border = colors.border.into();
        palette.border_strong = palette.border;
        palette.danger = colors.error.into();
        let font_family = if previous
            .is_some_and(|old| old.typography.writing_font == self.typography.writing_font)
        {
            cx.theme().font_family.clone()
        } else {
            self.typography.writing_family(cx)
        };
        if cx.theme().mode() != mode {
            Theme::set_mode_now(mode, cx);
        }
        Theme::update(cx, |theme| {
            theme.colors = palette;
            theme.radius_scale = self.layout.corner_radius / ELY_MEDIUM_RADIUS_PX;
            theme.font_family = font_family;
            // Keep the text editor's caret steady even when panel motion is enabled.
            theme.reduced_motion = true;
        });
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Includes {
    files: Vec<PathBuf>,
    optional: OptionalIncludes,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct OptionalIncludes {
    files: Vec<PathBuf>,
}

fn add_layer(
    base: &mut Table,
    path: &Path,
    mut layer: Table,
    stack: &mut Vec<PathBuf>,
) -> Result<()> {
    let real_path = path
        .canonicalize()
        .with_context(|| format!("Resolve {}", path.display()))?;
    ensure!(
        stack.len() < 16 && !stack.contains(&real_path),
        "Config include cycle or nesting limit at {}",
        path.display()
    );
    stack.push(real_path);
    let includes = layer
        .remove("include")
        .map(Value::try_into::<Includes>)
        .transpose()?
        .unwrap_or_default();
    merge(base, layer);
    let parent = path.parent().context("Missing config directory")?;
    for (paths, optional) in [(includes.files, false), (includes.optional.files, true)] {
        for include in paths {
            let include = parent.join(include);
            if let Some(layer) = read_toml(&include, optional)? {
                add_layer(base, &include, layer, stack)?;
            }
        }
    }
    stack.pop();
    Ok(())
}

fn merge(base: &mut Table, layer: Table) {
    for (key, value) in layer {
        match (base.get_mut(&key), value) {
            (Some(Value::Table(base)), Value::Table(layer)) => merge(base, layer),
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

pub fn preferences(directory: &Path) -> (Result<Appearance>, Result<keybinds::Keybinds>) {
    let path = directory.join("config.toml");
    let config = match read_toml(&path, true) {
        Ok(config) => config,
        Err(error) => return (Err(anyhow::anyhow!("{error:#}")), Err(error)),
    };
    let keys = keybinds::Keybinds::from_config(config.as_ref());
    (Appearance::load_config(&path, config), keys)
}

fn read_toml(path: &Path, optional: bool) -> Result<Option<Table>> {
    match fs::read_to_string(path) {
        Ok(content) => Ok(Some(
            toml::from_str(&content).with_context(|| format!("Parse {}", path.display()))?,
        )),
        Err(error) if optional && error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("Read {}", path.display())),
    }
}

pub fn directory() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("twome")
}

const LEGACY_DEFAULT: &str = r##"# Paths are relative to this file. Later layers override earlier ones.
[include.optional]
files = ["theme.toml"]

[appearance]
mode = "light"

[appearance.typography]
writing_font = "DejaVu Serif"
writing_size = 17.0
line_height = 29.0

[appearance.layout]
sidebar_width = 236.0
inspector_width = 226.0
writing_width = 710.0

[appearance.colors]
background = "#fbf8f0"
sidebar = "#f2ede1"
surface = "#fffdf8"
text_primary = "#292b25"
text_muted = "#64675a"
accent_primary = "#476653"
accent_text = "#ffffff"
border = "#ddd7c9"
error = "#a13b3d"
"##;

pub fn initialize(directory: &Path) -> Result<()> {
    fs::create_dir_all(directory)?;
    let path = directory.join("config.toml");
    match fs::read_to_string(&path) {
        Ok(content) if content == LEGACY_DEFAULT => {
            write_toml(directory, &path, &keybinds::initial_config(), true)?
        }
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {
            write_toml(directory, &path, &keybinds::initial_config(), false)?
        }
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

#[derive(Deserialize, Serialize)]
#[serde(default)]
pub struct Session {
    pub vaults: Vec<VaultHistory>,
    pub shelves: Vec<Shelf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    vault: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    document: Option<PathBuf>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Shelf {
    pub name: String,
    #[serde(default)]
    pub vaults: Vec<PathBuf>,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            vaults: Vec::new(),
            shelves: vec![Shelf {
                name: "Vaults".into(),
                vaults: Vec::new(),
            }],
            vault: None,
            document: None,
        }
    }
}

#[derive(Deserialize, Serialize)]
pub struct VaultHistory {
    pub path: PathBuf,
    #[serde(flatten)]
    pub local: DeviceSession,
    #[serde(skip)]
    portable: Option<vault_session::PortableSession>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct DeviceSession {
    #[serde(
        skip_serializing_if = "Vec::is_empty",
        serialize_with = "vault_session::write_recent"
    )]
    pub recent: Vec<PathBuf>,
    #[serde(
        skip_serializing_if = "BTreeMap::is_empty",
        serialize_with = "vault_session::write_cursors"
    )]
    pub cursors: BTreeMap<PathBuf, CursorPosition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover_color: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) cover_image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity: Option<VaultActivity>,
    #[serde(skip_serializing_if = "is_zero")]
    navigation_at: i64,
    #[serde(skip_serializing_if = "is_zero")]
    cover_at: i64,
    #[serde(skip_serializing_if = "is_zero")]
    goal_at: i64,
}

fn is_zero(number: &i64) -> bool {
    *number == 0
}

mod vault_session;
pub use vault_session::device_id;
pub(crate) use vault_session::valid_id as valid_device_id;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct VaultActivity {
    pub focused_millis: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_goal: Option<u32>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub days: BTreeMap<NaiveDate, i64>,
}

impl VaultActivity {
    pub fn record(&mut self, date: NaiveDate, word_delta: i64) {
        let total = self.days.entry(date).or_default();
        *total = total.saturating_add(word_delta);
    }

    pub fn words_on(&self, date: NaiveDate) -> u64 {
        self.days.get(&date).copied().unwrap_or_default().max(0) as u64
    }

    pub fn streak(&self, today: NaiveDate) -> usize {
        let mut day = if self.days.contains_key(&today) {
            Some(today)
        } else {
            today.checked_sub_days(Days::new(1))
        };
        let mut consecutive = 0;
        while let Some(date) = day.filter(|date| self.days.contains_key(date)) {
            consecutive += 1;
            day = date.checked_sub_days(Days::new(1));
        }
        consecutive
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct CursorPosition {
    #[serde(serialize_with = "vault_session::write_editor")]
    pub editor: PathBuf,
    pub offset: usize,
    #[serde(default, skip_serializing_if = "is_zero")]
    updated_at: i64,
}

impl Session {
    pub fn load(directory: &Path) -> Result<Self> {
        let path = directory.join("session.toml");
        let mut session = read_toml(&path, true)?
            .map(Table::try_into::<Self>)
            .transpose()?
            .unwrap_or_default();
        if session.shelves.is_empty() {
            session.shelves = Self::default().shelves;
        }
        let known: std::collections::HashSet<_> =
            session.vaults.iter().map(|history| &history.path).collect();
        let mut placed = std::collections::HashSet::new();
        for shelf in &mut session.shelves {
            shelf
                .vaults
                .retain(|path| known.contains(path) && placed.insert(path.clone()));
        }
        session.shelves[0].vaults.extend(
            session
                .vaults
                .iter()
                .filter(|history| !placed.contains(&history.path))
                .map(|history| history.path.clone()),
        );
        if let Some(path) = session.vault.take() {
            let document = session.document.take();
            session.visit(path, document);
        }
        Ok(session)
    }

    pub fn visit(&mut self, path: PathBuf, document: Option<PathBuf>) {
        let existing = self.vaults.iter().position(|vault| vault.path == path);
        let mut history = if let Some(index) = existing {
            self.vaults.remove(index)
        } else {
            self.shelves[0].vaults.push(path.clone());
            VaultHistory {
                path,
                local: DeviceSession::default(),
                portable: None,
            }
        };
        if let Some(document) = document {
            history.local.recent.retain(|entry| entry != &document);
            history.local.recent.insert(0, document);
            history.local.recent.truncate(20);
            history.touch_navigation();
        }
        self.vaults.insert(0, history);
    }

    pub fn place_vault(&mut self, path: &Path, shelf: usize, before: Option<&Path>) -> bool {
        if before == Some(path) || shelf >= self.shelves.len() {
            return false;
        }
        let Some(source) = self
            .shelves
            .iter_mut()
            .find(|shelf| shelf.vaults.iter().any(|vault| vault == path))
        else {
            return false;
        };
        source.vaults.retain(|vault| vault != path);
        let target = &mut self.shelves[shelf].vaults;
        let index = before
            .and_then(|path| target.iter().position(|vault| vault == path))
            .unwrap_or(target.len());
        target.insert(index, path.to_owned());
        true
    }

    pub fn save(&self, directory: &Path) -> Result<()> {
        #[derive(Serialize)]
        struct Library<'a> {
            vaults: Vec<VaultHistory>,
            shelves: &'a [Shelf],
        }
        let library = Library {
            vaults: self.vaults.iter().map(|history| VaultHistory {
                path: history.path.clone(),
                local: if history.portable.is_some() {
                    DeviceSession::default()
                } else {
                    history.local.clone()
                },
                portable: None,
            }).collect(),
            shelves: &self.shelves,
        };
        write_toml(
            directory,
            &directory.join("session.toml"),
            &toml::to_string(&library)?,
            true,
        )
    }
}

fn write_toml(directory: &Path, path: &Path, content: &str, replace: bool) -> Result<()> {
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    temporary.write_all(content.as_bytes())?;
    if replace {
        temporary.persist(path)?;
    } else {
        match temporary.persist_noclobber(path) {
            Ok(_) => {}
            Err(error) if error.error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn include_prereleases(directory: &Path) -> bool {
    read_toml(&directory.join("config.toml"), true)
        .ok()
        .flatten()
        .and_then(|config| config.get("updates")?.get("include_prereleases")?.as_bool())
        .unwrap_or(false)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn write_include_prereleases(directory: &Path, include: bool) -> Result<()> {
    let path = directory.join("config.toml");
    let mut document: toml_edit::DocumentMut = fs::read_to_string(&path)?.parse()?;
    let updates = document
        .entry("updates")
        .or_insert(toml_edit::Item::Table(toml_edit::Table::new()))
        .as_table_like_mut()
        .context("Expected an [updates] table in config.toml")?;
    updates.insert("include_prereleases", toml_edit::value(include));
    write_toml(directory, &path, &document.to_string(), true)
}

pub fn write_preset(directory: &Path, dark: bool) -> Result<Appearance> {
    let scheme: toml_edit::DocumentMut = if dark { DEFAULT } else { LEGACY_DEFAULT }.parse()?;
    update_config(directory, |document| {
        document["appearance"]["mode"] = scheme["appearance"]["mode"].clone();
        document["appearance"]["colors"] = scheme["appearance"]["colors"].clone();
    })
}

pub fn write_preference(
    directory: &Path,
    preference: Preference,
    input: &str,
) -> Result<Appearance> {
    let (table, key) = preference.key();
    let mut minimum_line_height = None;
    let value = match preference {
        Preference::ReduceMotion
        | Preference::WritingHints
        | Preference::AutoPairs
        | Preference::SmartTypography
        | Preference::TypewriterMode
        | Preference::FocusMode
        | Preference::Spellcheck => toml_edit::value(input.parse::<bool>()?),
        Preference::Font => {
            ensure!(!input.is_empty(), "Enter a font family");
            toml_edit::value(input)
        }
        Preference::SpellcheckLanguage => {
            ensure!(!input.is_empty(), "Choose a dictionary language");
            toml_edit::value(input)
        }
        Preference::Size
        | Preference::Leading
        | Preference::Measure
        | Preference::Sidebar
        | Preference::CornerRadius => {
            let pixels = input.parse::<f64>().context("Enter a number in pixels")?;
            if preference == Preference::Size
                && pixels > f64::from(Appearance::load(directory)?.typography.line_height)
            {
                minimum_line_height = Some(pixels);
            }
            toml_edit::value(pixels)
        }
        _ => {
            HexColor::try_from(input.to_owned())?;
            toml_edit::value(input)
        }
    };
    update_config(directory, |document| {
        document["appearance"][table][key] = value;
        if let Some(height) = minimum_line_height {
            document["appearance"]["typography"]["line_height"] = toml_edit::value(height);
        }
    })
}

fn update_config(
    directory: &Path,
    edit: impl FnOnce(&mut toml_edit::DocumentMut),
) -> Result<Appearance> {
    let path = directory.join("config.toml");
    let mut document: toml_edit::DocumentMut = fs::read_to_string(&path)?.parse()?;
    edit(&mut document);
    let source = document.to_string();
    let appearance = Appearance::load_config(&path, Some(toml::from_str(&source)?))?;
    write_toml(directory, &path, &source, true)?;
    Ok(appearance)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streak_survives_until_the_next_local_day_without_work() {
        let date = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        let mut activity = VaultActivity::default();
        activity.record(date(3), 10);
        activity.record(date(4), 20);
        activity.record(date(4), -2);
        assert_eq!(activity.streak(date(5)), 2);
        assert_eq!(activity.words_on(date(4)), 18);
        assert_eq!(activity.words_on(date(5)), 0);
        assert_eq!(activity.streak(date(6)), 0);
        activity.record(date(6), 0);
        assert_eq!(activity.streak(date(6)), 1);
    }

    #[test]
    fn settings_preserve_comments_and_included_palette() {
        let root = tempfile::tempdir().unwrap();
        initialize(root.path()).unwrap();
        fs::write(
            root.path().join("theme.toml"),
            "[appearance.colors]\nbackground = \"#281d36\"\n",
        )
        .unwrap();
        write_preset(root.path(), false).unwrap();
        write_preference(root.path(), Preference::Size, "19").unwrap();
        write_preference(root.path(), Preference::Measure, "680").unwrap();
        let source = fs::read_to_string(root.path().join("config.toml")).unwrap();
        assert!(source.contains("# Paths are relative"));
        let theme = Appearance::load(root.path()).unwrap();
        assert_eq!(theme.mode, ColorMode::Light);
        assert_eq!(theme.colors.background, HexColor(0x281d36));
        assert_eq!(theme.typography.writing_size, 19.);
        assert_eq!(theme.layout.writing_width, 680.);
        write_preference(root.path(), Preference::Font, "Inter").unwrap();
        write_preference(root.path(), Preference::Sidebar, "250").unwrap();
        write_preference(root.path(), Preference::Accent, "#112233").unwrap();
        let theme = write_preference(root.path(), Preference::Size, "32").unwrap();
        assert_eq!(theme.typography.writing_font, "Inter");
        assert_eq!(theme.typography.line_height, 32.);
        assert_eq!(theme.layout.sidebar_width, 250.);
        assert_eq!(theme.colors.accent_primary, HexColor(0x112233));
        assert_eq!(theme.colors.background, HexColor(0x281d36));
        let file = root.path().join("config.toml");
        let saved = fs::read_to_string(&file).unwrap();
        assert!(write_preference(root.path(), Preference::Leading, "20").is_err());
        assert!(write_preference(root.path(), Preference::Accent, "invalid").is_err());
        assert_eq!(fs::read_to_string(file).unwrap(), saved);
    }

    #[test]
    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn update_channel_preserves_existing_config() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("config.toml");
        fs::write(&file, LEGACY_DEFAULT).unwrap();
        assert!(!include_prereleases(directory.path()));

        write_include_prereleases(directory.path(), true).unwrap();
        assert!(include_prereleases(directory.path()));
        assert!(fs::read_to_string(&file).unwrap().starts_with(LEGACY_DEFAULT));
        write_include_prereleases(directory.path(), false).unwrap();
        assert!(!include_prereleases(directory.path()));
    }

    #[test]
    fn old_default_migrates_to_dark_and_custom_light_stays() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("config.toml");
        fs::write(&file, LEGACY_DEFAULT).unwrap();
        initialize(directory.path()).unwrap();
        assert_eq!(
            Appearance::load(directory.path()).unwrap().mode,
            ColorMode::Dark
        );

        let custom = LEGACY_DEFAULT.replace("writing_size = 17.0", "writing_size = 19.0");
        fs::write(&file, &custom).unwrap();
        initialize(directory.path()).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), custom);
        assert_eq!(
            Appearance::load(directory.path()).unwrap().mode,
            ColorMode::Light
        );
    }

    #[test]
    fn generated_theme_overrides_only_its_keys_and_can_disappear() {
        let directory = tempfile::tempdir().unwrap();
        initialize(directory.path()).unwrap();
        let original = Appearance::load(directory.path()).unwrap();
        let theme = directory.path().join("theme.toml");
        fs::write(&theme, "[appearance.colors]\nbackground = \"#181b21\"\n").unwrap();
        let updated = Appearance::load(directory.path()).unwrap();
        assert_eq!(updated.colors.background, HexColor(0x181b21));
        assert_eq!(
            updated.colors.accent_primary,
            original.colors.accent_primary
        );
        assert_eq!(updated.typography, original.typography);
        fs::remove_file(theme).unwrap();
        assert_eq!(Appearance::load(directory.path()).unwrap(), original);
    }
}
