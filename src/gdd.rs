use pulldown_cmark::{CodeBlockKind, Event, Tag};
use serde::{Deserialize, Serialize};

use crate::kanban::{CardPriority, KANBAN_FILE};
use crate::moodboard::MOODBOARD_FILE;
use crate::vault::{WikiCategory, markdown};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WikiPropertyKind {
    #[default]
    Text,
    Number,
    Range,
    Tags,
    Toggle,
    Color,
    Link,
}

impl WikiPropertyKind {
    pub const ALL: [Self; 7] = [
        Self::Text,
        Self::Number,
        Self::Range,
        Self::Tags,
        Self::Toggle,
        Self::Color,
        Self::Link,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Number => "Number",
            Self::Range => "Range",
            Self::Tags => "Tags",
            Self::Toggle => "Toggle",
            Self::Color => "Color",
            Self::Link => "Link",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Text => Self::Number,
            Self::Number => Self::Range,
            Self::Range => Self::Tags,
            Self::Tags => Self::Toggle,
            Self::Toggle => Self::Color,
            Self::Color => Self::Link,
            Self::Link => Self::Text,
        }
    }

    pub const fn default_value(self) -> &'static str {
        match self {
            Self::Toggle => "false",
            Self::Text | Self::Number | Self::Range | Self::Tags | Self::Color | Self::Link => "",
        }
    }

    #[allow(dead_code)]
    pub const fn placeholder(self) -> &'static str {
        match self {
            Self::Text => "Set value",
            Self::Number => "0",
            Self::Range => "50/100",
            Self::Tags => "tag1, tag2",
            Self::Toggle => "false",
            Self::Color => "#5b8bd9",
            Self::Link => "[[Target]]",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WikiPropertyDef {
    pub name: String,
    pub kind: WikiPropertyKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f32>,
}

pub fn parse_bool_value(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "true" | "yes" | "1" | "on" | "x" | "[x]" | "✓"
    )
}

pub const fn format_bool_value(on: bool) -> &'static str {
    if on { "true" } else { "false" }
}

pub fn parse_tags_value(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .map(|part| part.trim_start_matches('#').trim())
        .filter(|part| !part.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

/// Parses a numeric range value such as `"75/100"`, `"75%"`, or `"7"`.
/// Returns `(value, lo, hi, ratio_0_to_1)`.
pub fn parse_range_value(
    raw: &str,
    min: Option<f32>,
    max: Option<f32>,
) -> Option<(f32, f32, f32, f32)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (val, lo, hi) = if let Some((left, right)) = trimmed.split_once('/') {
        let val: f32 = left.trim().trim_end_matches('%').trim().parse().ok()?;
        let explicit_max: f32 = right.trim().parse().ok()?;
        let lo = min.unwrap_or(0.0);
        let hi = max.unwrap_or(explicit_max);
        (val, lo, hi)
    } else if let Some(pct) = trimmed.strip_suffix('%') {
        let val: f32 = pct.trim().parse().ok()?;
        (val, min.unwrap_or(0.0), max.unwrap_or(100.0))
    } else {
        let num_str = trimmed
            .split_whitespace()
            .next()
            .unwrap_or(trimmed);
        let val: f32 = num_str.parse().ok()?;
        let lo = min.unwrap_or(0.0);
        let hi = max.unwrap_or_else(|| if val <= 100.0 { 100.0 } else { val.max(1.0) });
        (val, lo, hi)
    };
    if !val.is_finite() || !lo.is_finite() || !hi.is_finite() {
        return None;
    }
    let span = (hi - lo).max(f32::EPSILON);
    let ratio = ((val - lo) / span).clamp(0.0, 1.0);
    Some((val, lo, hi, ratio))
}

#[allow(dead_code)]
pub fn parse_hex_rgb(raw: &str) -> Option<u32> {
    let token = raw
        .split(|ch: char| ch.is_whitespace() || matches!(ch, ',' | ';' | '|'))
        .find(|part| part.starts_with('#'))?;
    let hex = token.strip_prefix('#')?;
    if hex.len() == 3 {
        let mut chars = hex.chars();
        let (r, g, b) = (chars.next()?, chars.next()?, chars.next()?);
        if !r.is_ascii_hexdigit() || !g.is_ascii_hexdigit() || !b.is_ascii_hexdigit() {
            return None;
        }
        let expanded = format!("{r}{r}{g}{g}{b}{b}");
        u32::from_str_radix(&expanded, 16).ok()
    } else if hex.len() == 6 {
        u32::from_str_radix(hex, 16).ok()
    } else {
        None
    }
}

pub const NATIVE_EMBED_LANGS: [&str; 4] = ["moodboard", "kanban", "gallery", "swatches"];

pub fn is_native_embed_lang(lang: &str) -> bool {
    let lower = lang.trim().to_ascii_lowercase();
    NATIVE_EMBED_LANGS.contains(&lower.as_str())
}

fn split_kv_line(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line
        .split_once('=')
        .or_else(|| line.split_once(':'))?;
    let key = key.trim();
    if key.is_empty()
        || key.contains('/')
        || key.contains('\\')
        || key.contains(' ')
        || key.starts_with('#')
    {
        return None;
    }
    Some((key, value.trim()))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoodboardEmbedSpec {
    pub path: String,
    pub title: Option<String>,
    pub limit: usize,
}

impl Default for MoodboardEmbedSpec {
    fn default() -> Self {
        Self {
            path: String::new(),
            title: None,
            limit: 4,
        }
    }
}

impl MoodboardEmbedSpec {
    pub fn parse(source: &str) -> Self {
        let mut spec = Self::default();
        for raw in source.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((key, value)) = split_kv_line(line) {
                match key.to_ascii_lowercase().as_str() {
                    "path" | "board" => spec.path = value.to_owned(),
                    "title" => {
                        if !value.is_empty() {
                            spec.title = Some(value.to_owned());
                        }
                    }
                    "limit" => {
                        if let Ok(n) = value.parse::<usize>() {
                            spec.limit = n.clamp(1, 8);
                        }
                    }
                    _ => {
                        if spec.path.is_empty() {
                            spec.path = line.to_owned();
                        }
                    }
                }
            } else if spec.path.is_empty() {
                spec.path = line.to_owned();
            }
        }
        spec
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KanbanEmbedSpec {
    pub path: String,
    pub column: Option<String>,
    pub label: Option<String>,
    pub priority: Option<CardPriority>,
    pub milestone: Option<String>,
    pub limit: usize,
}

impl Default for KanbanEmbedSpec {
    fn default() -> Self {
        Self {
            path: String::new(),
            column: None,
            label: None,
            priority: None,
            milestone: None,
            limit: 12,
        }
    }
}

fn parse_priority(raw: &str) -> Option<CardPriority> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "urgent" => Some(CardPriority::Urgent),
        "high" => Some(CardPriority::High),
        "normal" | "medium" => Some(CardPriority::Normal),
        "low" => Some(CardPriority::Low),
        _ => None,
    }
}

impl KanbanEmbedSpec {
    pub fn parse(source: &str) -> Self {
        let mut spec = Self::default();
        for raw in source.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((key, value)) = split_kv_line(line) {
                match key.to_ascii_lowercase().as_str() {
                    "path" | "board" => spec.path = value.to_owned(),
                    "column" | "col" => {
                        if !value.is_empty() {
                            spec.column = Some(value.to_owned());
                        }
                    }
                    "label" | "tag" => {
                        if !value.is_empty() {
                            spec.label = Some(value.to_owned());
                        }
                    }
                    "priority" => {
                        spec.priority = parse_priority(value);
                    }
                    "milestone" => {
                        if !value.is_empty() {
                            spec.milestone = Some(value.to_owned());
                        }
                    }
                    "limit" => {
                        if let Ok(n) = value.parse::<usize>() {
                            spec.limit = n.clamp(1, 50);
                        }
                    }
                    _ => {
                        if spec.path.is_empty() {
                            spec.path = line.to_owned();
                        }
                    }
                }
            } else if spec.path.is_empty() {
                spec.path = line.to_owned();
            }
        }
        spec
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GalleryItemSpec {
    pub path: String,
    pub caption: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GalleryEmbedSpec {
    pub items: Vec<GalleryItemSpec>,
    pub columns: usize,
}

impl Default for GalleryEmbedSpec {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            columns: 3,
        }
    }
}

/// Keep the original path slice so moves can rewrite just the target, preserving
/// captions, whitespace, image syntax and line endings.
fn gallery_item(line: &str) -> Option<(&str, Option<&str>)> {
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let (path, caption) = if let Some((alt, tail)) =
        line.strip_prefix("![").and_then(|s| s.split_once("]("))
        && let Some(path) = tail.strip_suffix(')')
    {
        (path.trim(), alt.trim())
    } else if let Some((path, caption)) = line.split_once('|') {
        (path.trim(), caption.trim())
    } else {
        (line, "")
    };
    (!path.is_empty()).then_some((path, (!caption.is_empty()).then_some(caption)))
}

fn gallery_columns(line: &str) -> Option<usize> {
    let (key, value) = split_kv_line(line)?;
    if !key.eq_ignore_ascii_case("columns") {
        return None;
    }
    value.parse::<usize>().ok().map(|n| n.clamp(2, 4))
}

impl GalleryEmbedSpec {
    pub fn parse(source: &str) -> Self {
        let mut spec = Self::default();
        for line in source.lines().map(str::trim) {
            if let Some(columns) = gallery_columns(line) {
                spec.columns = columns;
            } else if let Some((path, caption)) = gallery_item(line) {
                spec.items.push(GalleryItemSpec {
                    path: path.to_owned(),
                    caption: caption.map(str::to_owned),
                });
            }
        }
        spec
    }
}

pub(crate) fn gallery_path_ranges(text: &str) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    text.lines().filter_map(|line| {
        let line = line.trim();
        if gallery_columns(line).is_some() {
            return None;
        }
        let (target, _) = gallery_item(line)?;
        let start = target.as_ptr() as usize - text.as_ptr() as usize;
        Some(start..start + target.len())
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwatchEntrySpec {
    pub color: String,
    pub label: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SwatchesEmbedSpec {
    pub entries: Vec<SwatchEntrySpec>,
}

fn looks_like_color_token(token: &str) -> bool {
    if let Some(hex) = token.strip_prefix('#') {
        return (hex.len() == 3 || hex.len() == 6) && hex.chars().all(|c| c.is_ascii_hexdigit());
    }
    matches!(
        token.to_ascii_lowercase().as_str(),
        "blue" | "teal" | "ochre" | "rose" | "violet" | "green" | "rust" | "cyan"
    )
}

impl SwatchesEmbedSpec {
    pub fn parse(source: &str) -> Self {
        let mut entries = Vec::new();
        for raw in source.lines() {
            let line = raw.trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('#') && !looks_like_color_token(line.split_whitespace().next().unwrap_or("")) {
                continue;
            }
            if let Some((left, right)) = line.split_once('|').or_else(|| line.split_once(':')) {
                let left = left.trim();
                let right = right.trim();
                if looks_like_color_token(left) {
                    entries.push(SwatchEntrySpec {
                        color: left.to_owned(),
                        label: (!right.is_empty()).then(|| right.to_owned()),
                    });
                    continue;
                }
                if looks_like_color_token(right) {
                    entries.push(SwatchEntrySpec {
                        color: right.to_owned(),
                        label: (!left.is_empty()).then(|| left.to_owned()),
                    });
                    continue;
                }
            }
            let mut parts = line.splitn(2, char::is_whitespace);
            let first = parts.next().unwrap_or("").trim();
            let rest = parts.next().unwrap_or("").trim();
            if !first.is_empty() {
                entries.push(SwatchEntrySpec {
                    color: first.to_owned(),
                    label: (!rest.is_empty()).then(|| rest.to_owned()),
                });
            }
        }
        Self { entries }
    }
}

/// Extracts vault targets referenced inside native fenced embed blocks
/// (`moodboard`, `kanban`, `gallery`) paired with their default manifest file.
pub fn embed_referenced_targets(source: &str) -> Vec<(String, Option<&'static str>)> {
    let mut targets = Vec::new();
    let mut active_lang: Option<&'static str> = None;
    let mut body = String::new();
    for (event, _) in markdown(source) {
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => {
                let lang = info
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                active_lang = match lang.as_str() {
                    "moodboard" => Some("moodboard"),
                    "kanban" => Some("kanban"),
                    "gallery" => Some("gallery"),
                    _ => None,
                };
                body.clear();
            }
            Event::Text(text) if active_lang.is_some() => {
                body.push_str(&text);
            }
            Event::End(pulldown_cmark::TagEnd::CodeBlock) => {
                if let Some(lang) = active_lang.take() {
                    match lang {
                        "moodboard" => {
                            let spec = MoodboardEmbedSpec::parse(&body);
                            if !spec.path.is_empty() {
                                targets.push((spec.path, Some(MOODBOARD_FILE)));
                            }
                        }
                        "kanban" => {
                            let spec = KanbanEmbedSpec::parse(&body);
                            if !spec.path.is_empty() {
                                targets.push((spec.path, Some(KANBAN_FILE)));
                            }
                        }
                        "gallery" => {
                            let spec = GalleryEmbedSpec::parse(&body);
                            for item in spec.items {
                                if !item.path.is_empty() {
                                    targets.push((item.path, None));
                                }
                            }
                        }
                        _ => {}
                    }
                }
                body.clear();
            }
            _ => {}
        }
    }
    targets
}

pub struct GddStarter {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    #[allow(dead_code)]
    pub default_category: &'static str,
    pub properties: &'static [(&'static str, WikiPropertyKind, &'static str)],
    pub body: &'static str,
}

pub const GDD_STARTERS: &[GddStarter] = &[
    GddStarter {
        id: "game-overview",
        name: "Game Overview",
        description: "High-level vision, core loop, pillars, and visual direction.",
        default_category: "Design",
        properties: &[
            ("Genre", WikiPropertyKind::Text, ""),
            ("Platform", WikiPropertyKind::Text, ""),
            ("Target Feel", WikiPropertyKind::Text, ""),
            ("Status", WikiPropertyKind::Text, "Concept"),
            ("Palette", WikiPropertyKind::Color, "#5b8bd9"),
        ],
        body: "## Pitch\n\n## Core Loop\n\n1. \n\n## Pillars\n\n- \n\n## Visual Direction\n\n```swatches\n#2b3340 Shadow\n#5b8bd9 Key Accent\n#d19a47 Warm Highlight\n```\n",
    },
    GddStarter {
        id: "mechanic",
        name: "Mechanic / System",
        description: "Player-facing system rules, inputs, tuning knobs, and game feel.",
        default_category: "Systems",
        properties: &[
            ("Owner", WikiPropertyKind::Text, ""),
            ("Complexity", WikiPropertyKind::Range, "50/100"),
            ("Core Loop", WikiPropertyKind::Toggle, "false"),
            ("Accent", WikiPropertyKind::Color, "#2e9ea6"),
            ("Spec", WikiPropertyKind::Link, ""),
        ],
        body: "## Summary\n\n## Inputs & Triggers\n\n- \n\n## Rules & Edge Cases\n\n- \n\n## Tuning Values\n\n| Parameter | Value | Notes |\n| --- | --- | --- |\n|  |  |  |\n\n## Feedback & Feel\n\n",
    },
    GddStarter {
        id: "enemy",
        name: "Enemy / NPC",
        description: "Combat archetypes, stats, telegraphs, behavior states, and drops.",
        default_category: "Enemies",
        properties: &[
            ("Archetype", WikiPropertyKind::Text, ""),
            ("HP", WikiPropertyKind::Number, ""),
            ("Threat", WikiPropertyKind::Range, "50/100"),
            ("Boss", WikiPropertyKind::Toggle, "false"),
            ("Tags", WikiPropertyKind::Tags, ""),
            ("Palette", WikiPropertyKind::Color, "#d46a7e"),
        ],
        body: "## Role & Fantasy\n\n## Behavior & States\n\n- **Idle:** \n- **Alert:** \n- **Attack:** \n\n## Telegraphs & Counters\n\n- \n\n## Drops & Rewards\n\n- \n\n## Palette\n\n```swatches\n#3a2931 Base\n#d46a7e Telegraph\n#e6c38d Highlight\n```\n",
    },
    GddStarter {
        id: "item",
        name: "Item / Weapon",
        description: "Equipment stats, rarity, crafting/acquisition, and audiovisual feedback.",
        default_category: "Items",
        properties: &[
            ("Slot", WikiPropertyKind::Text, ""),
            ("Rarity", WikiPropertyKind::Text, "Common"),
            ("Power", WikiPropertyKind::Number, ""),
            ("Craftable", WikiPropertyKind::Toggle, "false"),
            ("Tags", WikiPropertyKind::Tags, ""),
            ("Accent", WikiPropertyKind::Color, "#d19a47"),
        ],
        body: "## Concept\n\n## Stats & Modifiers\n\n- \n\n## Acquisition\n\n- \n\n## Feedback & Audio\n\n",
    },
    GddStarter {
        id: "biome",
        name: "Biome / Level",
        description: "Atmosphere, landmarks, encounters, difficulty pacing, and color key.",
        default_category: "World",
        properties: &[
            ("Theme", WikiPropertyKind::Text, ""),
            ("Difficulty", WikiPropertyKind::Range, "40/100"),
            ("Safe Zone", WikiPropertyKind::Toggle, "false"),
            ("Tags", WikiPropertyKind::Tags, ""),
            ("Key Color", WikiPropertyKind::Color, "#5ea368"),
        ],
        body: "## Mood & Atmosphere\n\n## Key Landmarks\n\n- \n\n## Encounters & Hazards\n\n- \n\n## Color Key\n\n```swatches\n#26382b Shadow Foliage\n#5ea368 Midtone\n#d9c589 Sunlight\n```\n",
    },
];

pub fn find_gdd_starter(id: &str) -> Option<&'static GddStarter> {
    GDD_STARTERS.iter().find(|starter| starter.id == id)
}

impl GddStarter {
    pub fn render_entry(&self, title: &str) -> String {
        let mut out = format!("# {title}\n\n<!-- twome: wiki -->\n\n*Also known as:*\n\n");
        for &(name, kind, default) in self.properties {
            let value = if default.is_empty() {
                kind.default_value()
            } else {
                default
            };
            out.push_str(&format!("- **{name}** : {value}\n"));
        }
        out.push('\n');
        out.push_str(self.body);
        out
    }

    pub fn category(&self, description_override: &str) -> WikiCategory {
        let description = if description_override.trim().is_empty() {
            self.description.to_owned()
        } else {
            description_override.trim().to_owned()
        };
        let mut facts = Vec::new();
        let mut properties = Vec::new();
        for &(name, kind, _) in self.properties {
            if kind == WikiPropertyKind::Text {
                facts.push(name.to_owned());
            } else {
                properties.push(WikiPropertyDef {
                    name: name.to_owned(),
                    kind,
                    ..Default::default()
                });
            }
        }
        WikiCategory {
            description,
            facts,
            properties,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_property_value_helpers_parse_expected_formats() {
        assert!(parse_bool_value("true"));
        assert!(parse_bool_value("YES"));
        assert!(parse_bool_value("[x]"));
        assert!(!parse_bool_value("false"));
        assert!(!parse_bool_value(""));
        assert_eq!(format_bool_value(true), "true");
        assert_eq!(format_bool_value(false), "false");

        assert_eq!(
            parse_tags_value(" boss, #fire,  , ranged "),
            vec!["boss", "fire", "ranged"]
        );

        let (val, lo, hi, ratio) = parse_range_value("75/100", None, None).unwrap();
        assert_eq!((val, lo, hi), (75.0, 0.0, 100.0));
        assert!((ratio - 0.75).abs() < 1e-4);

        let (_, _, _, pct_ratio) = parse_range_value("25%", None, None).unwrap();
        assert!((pct_ratio - 0.25).abs() < 1e-4);

        let (_, _, _, clamped) = parse_range_value("12", Some(0.0), Some(10.0)).unwrap();
        assert_eq!(clamped, 1.0);

        assert_eq!(parse_hex_rgb("#abc"), Some(0xaabbcc));
        assert_eq!(parse_hex_rgb("#5b8bd9 Accent"), Some(0x5b8bd9));
        assert_eq!(parse_hex_rgb("not-a-color"), None);
    }

    #[test]
    fn embed_parsers_and_reference_extraction_work() {
        let mb = MoodboardEmbedSpec::parse(
            "Boards/Bosses\ntitle = Boss Refs\nlimit = 20",
        );
        assert_eq!(mb.path, "Boards/Bosses");
        assert_eq!(mb.title.as_deref(), Some("Boss Refs"));
        assert_eq!(mb.limit, 8);

        let kb = KanbanEmbedSpec::parse(
            "board = Kanban/Sprint/kanban.toml\ncolumn = in-progress\nlabel = combat\npriority = high\nmilestone = Alpha\nlimit = 5",
        );
        assert_eq!(kb.path, "Kanban/Sprint/kanban.toml");
        assert_eq!(kb.column.as_deref(), Some("in-progress"));
        assert_eq!(kb.label.as_deref(), Some("combat"));
        assert_eq!(kb.priority, Some(CardPriority::High));
        assert_eq!(kb.milestone.as_deref(), Some("Alpha"));
        assert_eq!(kb.limit, 5);

        let gal = GalleryEmbedSpec::parse(
            "columns = 2\n![Idle Pose](Assets/idle.png)\nAssets/attack.png | Attack frame\nAssets/hurt.png",
        );
        assert_eq!(gal.columns, 2);
        assert_eq!(gal.items.len(), 3);
        assert_eq!(gal.items[0].caption.as_deref(), Some("Idle Pose"));
        assert_eq!(gal.items[1].caption.as_deref(), Some("Attack frame"));
        assert_eq!(gal.items[2].caption, None);

        let sw = SwatchesEmbedSpec::parse(
            "#5b8bd9 Key Blue\nRose Damage\nGold: #d19a47\nShadow | #2b3340",
        );
        assert_eq!(sw.entries.len(), 4);
        assert_eq!(sw.entries[0].color, "#5b8bd9");
        assert_eq!(sw.entries[0].label.as_deref(), Some("Key Blue"));
        assert_eq!(sw.entries[1].color, "Rose");
        assert_eq!(sw.entries[2].color, "#d19a47");
        assert_eq!(sw.entries[2].label.as_deref(), Some("Gold"));
        assert_eq!(sw.entries[3].color, "#2b3340");

        let md = "# Doc\n\n```moodboard\nBoards/Bosses\n```\n\n```kanban\nKanban/Sprint\n```\n\n```gallery\nAssets/a.png\nAssets/b.png\n```\n\n```rust\nfn main() {}\n```\n";
        let refs = embed_referenced_targets(md);
        assert_eq!(
            refs,
            vec![
                ("Boards/Bosses".to_owned(), Some(MOODBOARD_FILE)),
                ("Kanban/Sprint".to_owned(), Some(KANBAN_FILE)),
                ("Assets/a.png".to_owned(), None),
                ("Assets/b.png".to_owned(), None),
            ]
        );
    }

    #[test]
    fn gdd_starters_render_wiki_entries_and_typed_categories() {
        let starter = find_gdd_starter("enemy").unwrap();
        let entry = starter.render_entry("Goblin Scout");
        assert!(entry.starts_with("# Goblin Scout\n\n<!-- twome: wiki -->"));
        assert!(entry.contains("- **Boss** : false\n"));
        assert!(entry.contains("```swatches"));

        let cat = starter.category("");
        assert_eq!(cat.facts, vec!["Archetype"]);
        assert!(cat.properties.iter().any(|p| p.name == "Boss" && p.kind == WikiPropertyKind::Toggle));
        assert!(cat.properties.iter().any(|p| p.name == "Palette" && p.kind == WikiPropertyKind::Color));
    }
}
