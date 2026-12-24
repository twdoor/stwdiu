use anyhow::{Result, bail, ensure};
use ely_canvas::{Topic as ElyTopic, Viewport as ElyViewport};
use ely_core::primitives::IconName;
use mlua::{Lua, Table, Value};
use serde::{Deserialize, Serialize};

const MAX_UI_DEPTH: usize = 32;
const MAX_UI_NODES: usize = 2_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum UiTone {
    #[default]
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
    Muted,
}

impl UiTone {
    pub(crate) fn parse(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "accent" | "primary" | "info" => Self::Accent,
            "success" | "green" | "ok" => Self::Success,
            "warning" | "warn" | "yellow" => Self::Warning,
            "danger" | "error" | "red" => Self::Danger,
            "muted" | "subtle" => Self::Muted,
            _ => Self::Neutral,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct KeyValueItem {
    pub(crate) label: String,
    pub(crate) value: String,
    pub(crate) tone: UiTone,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BarItem {
    pub(crate) label: String,
    pub(crate) value: f32,
    pub(crate) max: Option<f32>,
    pub(crate) detail: Option<String>,
    pub(crate) tone: UiTone,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TabItem {
    pub(crate) id: String,
    pub(crate) label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TimelineItem {
    pub(crate) date: Option<String>,
    pub(crate) title: String,
    pub(crate) detail: Option<String>,
    pub(crate) badge: Option<String>,
    pub(crate) path: Option<String>,
    pub(crate) tone: UiTone,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct KanbanCardSpec {
    pub(crate) checked: bool,
    pub(crate) edit_text: Option<String>,
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) detail: Option<String>,
    pub(crate) badge: Option<String>,
    pub(crate) path: Option<String>,
    pub(crate) tone: UiTone,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct KanbanColumnSpec {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) cards: Vec<KanbanCardSpec>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct WhiteboardShapeSpec {
    pub(crate) key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) name: String,
    #[serde(default = "default_shape_kind")]
    pub(crate) kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) sides: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) corner: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) points: Vec<(f32, f32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) width: Option<f32>,
    #[serde(default)]
    pub(crate) x: f32,
    #[serde(default)]
    pub(crate) y: f32,
    #[serde(default = "default_shape_w")]
    pub(crate) w: f32,
    #[serde(default = "default_shape_h")]
    pub(crate) h: f32,
    #[serde(default)]
    pub(crate) hue: usize,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) hidden: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) label: Option<String>,
}

fn default_shape_kind() -> String {
    "note".into()
}
fn default_shape_w() -> f32 {
    180.0
}
fn default_shape_h() -> f32 {
    120.0
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct WhiteboardLinkSpec {
    pub(crate) key: String,
    pub(crate) from: String,
    pub(crate) to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) label: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) elbow: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct WhiteboardBoardSpec {
    #[serde(default)]
    pub(crate) shapes: Vec<WhiteboardShapeSpec>,
    #[serde(default)]
    pub(crate) links: Vec<WhiteboardLinkSpec>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MindMapTopicSpec {
    pub(crate) key: String,
    pub(crate) text: String,
    pub(crate) children: Vec<MindMapTopicSpec>,
}

impl MindMapTopicSpec {
    pub(crate) fn to_ely_topic(&self) -> ElyTopic {
        let mut topic = ElyTopic::new(self.key.clone(), self.text.clone());
        for child in &self.children {
            topic = topic.child(child.to_ely_topic());
        }
        topic
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MindMapViewportSpec {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) zoom: f32,
}

impl MindMapViewportSpec {
    pub(crate) fn to_ely_viewport(self) -> ElyViewport {
        ElyViewport::new(self.x, self.y, self.zoom.clamp(0.2, 4.0))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum UiNode {
    Column {
        gap: Option<f32>,
        children: Vec<UiNode>,
    },
    Row {
        gap: Option<f32>,
        wrap: bool,
        children: Vec<UiNode>,
    },
    Grid {
        columns: u8,
        gap: Option<f32>,
        children: Vec<UiNode>,
    },
    Card {
        title: Option<String>,
        subtitle: Option<String>,
        badge: Option<String>,
        icon: Option<String>,
        tone: UiTone,
        children: Vec<UiNode>,
    },
    Heading {
        level: u8,
        text: String,
    },
    Text {
        text: String,
        tone: UiTone,
        bold: bool,
        italic: bool,
        mono: bool,
    },
    Badge {
        text: String,
        tone: UiTone,
    },
    Stat {
        label: String,
        value: String,
        detail: Option<String>,
        tone: UiTone,
    },
    Progress {
        value: f32,
        max: f32,
        label: Option<String>,
        tone: UiTone,
    },
    KeyValue {
        items: Vec<KeyValueItem>,
    },
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    BarChart {
        items: Vec<BarItem>,
    },
    Callout {
        title: Option<String>,
        text: String,
        icon: Option<String>,
        tone: UiTone,
    },
    Markdown {
        source: String,
    },
    Code {
        language: Option<String>,
        text: String,
    },
    Divider,
    Button {
        label: String,
        action: String,
        payload: Option<String>,
        icon: Option<String>,
        tone: UiTone,
        subtle: bool,
    },
    Link {
        label: String,
        path: String,
        detail: Option<String>,
        beside: bool,
    },
    TextInput {
        id: String,
        label: Option<String>,
        placeholder: Option<String>,
        value: String,
        action: String,
    },
    Toggle {
        label: String,
        checked: bool,
        action: String,
    },
    Tabs {
        active: String,
        items: Vec<TabItem>,
        action: String,
    },
    Timeline {
        items: Vec<TimelineItem>,
    },
    Kanban {
        id: String,
        columns: Vec<KanbanColumnSpec>,
        on_change: String,
        height: Option<f32>,
    },
    Whiteboard {
        id: String,
        board: WhiteboardBoardSpec,
        on_change: Option<String>,
        height: Option<f32>,
    },
    MindMap {
        id: String,
        root: MindMapTopicSpec,
        selected: Option<String>,
        viewport: Option<MindMapViewportSpec>,
        on_select: Option<String>,
        on_add: Option<String>,
        on_remove: Option<String>,
        on_rename: Option<String>,
        on_viewport: Option<String>,
        height: Option<f32>,
    },
    Countdown {
        seconds: i64,
        duration: u32,
        label: String,
        running: bool,
    },
}

impl UiNode {
    /// Returns true if this tree contains a full-bleed interactive surface
    /// (Kanban board, infinite Whiteboard, or Mind Map) that should occupy the
    /// full pane area rather than a narrow scrolling article column.
    pub(crate) fn has_full_bleed(&self) -> bool {
        match self {
            Self::Kanban { .. } | Self::Whiteboard { .. } | Self::MindMap { .. } => true,
            Self::Column { children, .. }
            | Self::Row { children, .. }
            | Self::Grid { children, .. }
            | Self::Card { children, .. } => children.iter().any(Self::has_full_bleed),
            _ => false,
        }
    }

    pub(crate) fn has_running_countdown(&self) -> bool {
        match self {
            Self::Countdown { running: true, .. } => true,
            Self::Column { children, .. }
            | Self::Row { children, .. }
            | Self::Grid { children, .. }
            | Self::Card { children, .. } => children.iter().any(Self::has_running_countdown),
            _ => false,
        }
    }
}

/// Resolves a curated Lucide icon name string for plugins, templates, and declarative UI.
pub(crate) fn resolve_icon(name: Option<&str>, fallback: IconName) -> IconName {
    let Some(name) = name else {
        return fallback;
    };
    match name.trim().to_ascii_lowercase().as_str() {
        "book" | "book-open" => IconName::BookOpen,
        "bookmark" => IconName::Bookmark,
        "calendar" => IconName::Calendar,
        "calendar-days" => IconName::CalendarDays,
        "chart" | "chart-bar" | "bar-chart" | "stats" => IconName::ChartBar,
        "check" => IconName::Check,
        "checklist" | "list-checks" | "tasks" => IconName::ListChecks,
        "clock" | "time" => IconName::Clock,
        "code" | "file-code" => IconName::FileCode,
        "columns" | "board" => IconName::Columns2,
        "compass" => IconName::Compass,
        "copy" => IconName::Copy,
        "cpu" => IconName::Cpu,
        "download" | "export" => IconName::Download,
        "edit" | "pencil" => IconName::Pencil,
        "file" | "file-text" | "document" => IconName::FileText,
        "file-plus" => IconName::FilePlus,
        "flag" => IconName::Flag,
        "folder" => IconName::Folder,
        "folder-open" => IconName::FolderOpen,
        "globe" | "wiki" => IconName::Globe,
        "grid" | "layout-grid" => IconName::LayoutGrid,
        "hash" => IconName::Hash,
        "heart" => IconName::Heart,
        "home" | "house" => IconName::House,
        "image" => IconName::Image,
        "info" => IconName::Info,
        "layers" => IconName::Layers,
        "library" => IconName::Library,
        "link" => IconName::Link,
        "list" | "outline" => IconName::List,
        "map" => IconName::Map,
        "map-pin" | "pin" => IconName::MapPin,
        "note" | "sticky-note" => IconName::StickyNote,
        "palette" | "theme" => IconName::Palette,
        "panel-left" => IconName::PanelLeft,
        "panel-right" | "panel" => IconName::PanelRight,
        "pen" | "pen-line" | "write" => IconName::PenLine,
        "plus" | "add" => IconName::Plus,
        "pause" => IconName::Pause,
        "play" => IconName::Play,
        "puzzle" | "plugin" | "addon" => IconName::Puzzle,
        "refresh" | "refresh-cw" | "reload" => IconName::RefreshCw,
        "search" | "find" => IconName::Search,
        "settings" | "gear" => IconName::Settings,
        "sparkles" | "magic" => IconName::Sparkles,
        "star" => IconName::Star,
        "tag" => IconName::Tag,
        "target" | "goal" => IconName::Target,
        "terminal" | "command" => IconName::Terminal,
        "trash" => IconName::Trash2,
        "user" | "character" => IconName::User,
        "users" | "characters" => IconName::Users,
        "wand" | "wand-sparkles" => IconName::WandSparkles,
        "warning" | "alert" | "triangle-alert" => IconName::TriangleAlert,
        "wrench" | "tool" | "tools" => IconName::Wrench,
        "zap" | "bolt" => IconName::Zap,
        _ => fallback,
    }
}

impl UiNode {
    pub(crate) fn from_lua_value(value: Value) -> Result<Self> {
        let mut count = 0usize;
        parse_value(value, 0, &mut count)
    }
}

fn parse_value(value: Value, depth: usize, count: &mut usize) -> Result<UiNode> {
    ensure!(depth <= MAX_UI_DEPTH, "Plugin UI tree exceeds max depth");
    *count += 1;
    ensure!(*count <= MAX_UI_NODES, "Plugin UI tree exceeds max node count");

    match value {
        Value::Nil => Ok(UiNode::Column {
            gap: None,
            children: Vec::new(),
        }),
        Value::String(s) => Ok(UiNode::Text {
            text: s.to_str()?.to_owned(),
            tone: UiTone::Neutral,
            bold: false,
            italic: false,
            mono: false,
        }),
        Value::Integer(n) => Ok(UiNode::Text {
            text: n.to_string(),
            tone: UiTone::Neutral,
            bold: false,
            italic: false,
            mono: false,
        }),
        Value::Number(n) => Ok(UiNode::Text {
            text: n.to_string(),
            tone: UiTone::Neutral,
            bold: false,
            italic: false,
            mono: false,
        }),
        Value::Boolean(b) => Ok(UiNode::Text {
            text: b.to_string(),
            tone: UiTone::Neutral,
            bold: false,
            italic: false,
            mono: false,
        }),
        Value::Table(table) => parse_table(table, depth, count),
        other => bail!("Unsupported UI node value type: {}", other.type_name()),
    }
}

fn parse_children(table: &Table, depth: usize, count: &mut usize) -> Result<Vec<UiNode>> {
    let mut children = Vec::new();
    if let Ok(Value::Table(list)) = table.get::<Value>("children") {
        for item in list.sequence_values::<Value>() {
            children.push(parse_value(item?, depth + 1, count)?);
        }
    } else {
        // Also support positional array elements in the node table itself.
        for item in table.sequence_values::<Value>() {
            children.push(parse_value(item?, depth + 1, count)?);
        }
    }
    Ok(children)
}

fn opt_string(table: &Table, key: &str) -> Option<String> {
    match table.get::<Value>(key).ok()? {
        Value::String(s) => s.to_str().ok().map(|v| v.to_owned()),
        Value::Integer(n) => Some(n.to_string()),
        Value::Number(n) => Some(n.to_string()),
        Value::Boolean(b) => Some(b.to_string()),
        _ => None,
    }
}

fn opt_f64(table: &Table, key: &str) -> Option<f64> {
    match table.get::<Value>(key).ok()? {
        Value::Number(n) if n.is_finite() => Some(n),
        Value::Integer(n) => Some(n as f64),
        _ => None,
    }
}

fn opt_f32(table: &Table, key: &str) -> Option<f32> {
    opt_f64(table, key).and_then(|n| {
        let v = n as f32;
        v.is_finite().then_some(v)
    })
}

fn opt_coord(table: &Table, key: &str, default: f32) -> f32 {
    opt_f32(table, key)
        .unwrap_or(default)
        .clamp(-1_000_000.0, 1_000_000.0)
}

fn opt_extent(table: &Table, key: &str, default: f32) -> f32 {
    opt_f32(table, key)
        .unwrap_or(default)
        .clamp(1.0, 100_000.0)
}

fn opt_height(table: &Table) -> Option<f32> {
    opt_f32(table, "height").map(|h| h.clamp(40.0, 10_000.0))
}

fn bump_count(count: &mut usize) -> Result<()> {
    *count += 1;
    ensure!(*count <= MAX_UI_NODES, "Plugin UI tree exceeds max node count");
    Ok(())
}

const MAX_WHITEBOARD_SHAPE_POINTS: usize = 2_000;
const MAX_WHITEBOARD_TOTAL_POINTS: usize = 20_000;

fn opt_bool(table: &Table, key: &str) -> bool {
    matches!(table.get::<Value>(key).ok(), Some(Value::Boolean(true)))
}

fn opt_tone(table: &Table) -> UiTone {
    opt_string(table, "tone")
        .map(|s| UiTone::parse(&s))
        .unwrap_or_default()
}

fn parse_table(table: Table, depth: usize, count: &mut usize) -> Result<UiNode> {
    let Some(kind) = opt_string(&table, "type") else {
        // Treat a plain array table without `type` as a vertical Column.
        let mut children = Vec::new();
        for item in table.sequence_values::<Value>() {
            children.push(parse_value(item?, depth + 1, count)?);
        }
        return Ok(UiNode::Column {
            gap: None,
            children,
        });
    };

    match kind.trim().to_ascii_lowercase().as_str() {
        "column" | "col" | "stack" => Ok(UiNode::Column {
            gap: opt_f32(&table, "gap").map(|g| g.clamp(0.0, 200.0)),
            children: parse_children(&table, depth, count)?,
        }),
        "row" | "hstack" => Ok(UiNode::Row {
            gap: opt_f32(&table, "gap").map(|g| g.clamp(0.0, 200.0)),
            wrap: opt_bool(&table, "wrap"),
            children: parse_children(&table, depth, count)?,
        }),
        "grid" => Ok(UiNode::Grid {
            columns: opt_f32(&table, "columns")
                .map(|c| (c.round() as u8).clamp(1, 4))
                .unwrap_or(2),
            gap: opt_f32(&table, "gap").map(|g| g.clamp(0.0, 200.0)),
            children: parse_children(&table, depth, count)?,
        }),
        "card" | "section" => Ok(UiNode::Card {
            title: opt_string(&table, "title"),
            subtitle: opt_string(&table, "subtitle"),
            badge: opt_string(&table, "badge"),
            icon: opt_string(&table, "icon"),
            tone: opt_tone(&table),
            children: parse_children(&table, depth, count)?,
        }),
        "heading" | "h1" | "h2" | "h3" | "h4" => {
            let default_level = match kind.as_str() {
                "h1" => 1,
                "h2" => 2,
                "h3" => 3,
                "h4" => 4,
                _ => 2,
            };
            let level = opt_f32(&table, "level")
                .map(|l| (l.round() as u8).clamp(1, 4))
                .unwrap_or(default_level);
            Ok(UiNode::Heading {
                level,
                text: opt_string(&table, "text").unwrap_or_default(),
            })
        }
        "text" | "p" | "paragraph" | "muted" => {
            let tone = if kind == "muted" {
                UiTone::Muted
            } else {
                opt_tone(&table)
            };
            Ok(UiNode::Text {
                text: opt_string(&table, "text").unwrap_or_default(),
                tone,
                bold: opt_bool(&table, "bold"),
                italic: opt_bool(&table, "italic"),
                mono: opt_bool(&table, "mono"),
            })
        }
        "badge" | "pill" | "tag" => Ok(UiNode::Badge {
            text: opt_string(&table, "text").unwrap_or_default(),
            tone: opt_tone(&table),
        }),
        "stat" | "metric" | "kpi" => Ok(UiNode::Stat {
            label: opt_string(&table, "label").unwrap_or_default(),
            value: opt_string(&table, "value").unwrap_or_default(),
            detail: opt_string(&table, "detail"),
            tone: opt_tone(&table),
        }),
        "progress" => Ok(UiNode::Progress {
            value: opt_f32(&table, "value").unwrap_or(0.0).max(0.0),
            max: opt_f32(&table, "max").unwrap_or(100.0).max(0.0001),
            label: opt_string(&table, "label"),
            tone: opt_tone(&table),
        }),
        "kv" | "key_value" | "fields" => {
            let mut items = Vec::new();
            if let Ok(Value::Table(list)) = table.get::<Value>("items") {
                for entry in list.sequence_values::<Table>() {
                    bump_count(count)?;
                    let row = entry?;
                    let label = opt_string(&row, "label")
                        .or_else(|| opt_string(&row, "key"))
                        .unwrap_or_default();
                    let value = opt_string(&row, "value").unwrap_or_default();
                    items.push(KeyValueItem {
                        label,
                        value,
                        tone: opt_tone(&row),
                    });
                }
            }
            Ok(UiNode::KeyValue { items })
        }
        "table" => {
            let mut headers = Vec::new();
            if let Ok(Value::Table(list)) = table.get::<Value>("headers") {
                for h in list.sequence_values::<Value>() {
                    bump_count(count)?;
                    if let Value::String(s) = h? {
                        headers.push(s.to_str()?.to_owned());
                    }
                }
            }
            let mut rows = Vec::new();
            if let Ok(Value::Table(list)) = table.get::<Value>("rows") {
                for r in list.sequence_values::<Table>() {
                    bump_count(count)?;
                    let mut cells = Vec::new();
                    for cell in r?.sequence_values::<Value>() {
                        bump_count(count)?;
                        let text = match cell? {
                            Value::String(s) => s.to_str()?.to_owned(),
                            Value::Integer(n) => n.to_string(),
                            Value::Number(n) => format!("{n}"),
                            Value::Boolean(b) => b.to_string(),
                            _ => String::new(),
                        };
                        cells.push(text);
                    }
                    rows.push(cells);
                }
            }
            Ok(UiNode::Table { headers, rows })
        }
        "bar_chart" | "bars" | "chart" => {
            let mut items = Vec::new();
            if let Ok(Value::Table(list)) = table.get::<Value>("items") {
                for entry in list.sequence_values::<Table>() {
                    bump_count(count)?;
                    let row = entry?;
                    items.push(BarItem {
                        label: opt_string(&row, "label").unwrap_or_default(),
                        value: opt_f32(&row, "value").unwrap_or(0.0).max(0.0),
                        max: opt_f32(&row, "max").filter(|m| *m > 0.0),
                        detail: opt_string(&row, "detail"),
                        tone: opt_tone(&row),
                    });
                }
            }
            Ok(UiNode::BarChart { items })
        }
        "callout" | "alert" | "banner" => Ok(UiNode::Callout {
            title: opt_string(&table, "title"),
            text: opt_string(&table, "text").unwrap_or_default(),
            icon: opt_string(&table, "icon"),
            tone: opt_tone(&table),
        }),
        "markdown" | "md" => Ok(UiNode::Markdown {
            source: opt_string(&table, "source")
                .or_else(|| opt_string(&table, "text"))
                .unwrap_or_default(),
        }),
        "code" => Ok(UiNode::Code {
            language: opt_string(&table, "language").or_else(|| opt_string(&table, "lang")),
            text: opt_string(&table, "text")
                .or_else(|| opt_string(&table, "code"))
                .unwrap_or_default(),
        }),
        "divider" | "hr" | "separator" => Ok(UiNode::Divider),
        "button" | "btn" => Ok(UiNode::Button {
            label: opt_string(&table, "label")
                .or_else(|| opt_string(&table, "text"))
                .unwrap_or_else(|| "Action".into()),
            action: opt_string(&table, "action").unwrap_or_default(),
            payload: opt_string(&table, "payload"),
            icon: opt_string(&table, "icon"),
            tone: opt_tone(&table),
            subtle: opt_bool(&table, "subtle"),
        }),
        "link" | "doc_link" => Ok(UiNode::Link {
            label: opt_string(&table, "label")
                .or_else(|| opt_string(&table, "title"))
                .or_else(|| opt_string(&table, "path"))
                .unwrap_or_default(),
            path: opt_string(&table, "path").unwrap_or_default(),
            detail: opt_string(&table, "detail"),
            beside: opt_bool(&table, "beside"),
        }),
        "input" | "text_input" | "search" => Ok(UiNode::TextInput {
            id: opt_string(&table, "id").unwrap_or_else(|| "input".into()),
            label: opt_string(&table, "label"),
            placeholder: opt_string(&table, "placeholder"),
            value: opt_string(&table, "value").unwrap_or_default(),
            action: opt_string(&table, "action").unwrap_or_default(),
        }),
        "toggle" | "switch" | "checkbox" => Ok(UiNode::Toggle {
            label: opt_string(&table, "label").unwrap_or_default(),
            checked: opt_bool(&table, "checked"),
            action: opt_string(&table, "action").unwrap_or_default(),
        }),
        "tabs" => {
            let mut items = Vec::new();
            if let Ok(Value::Table(list)) = table.get::<Value>("items") {
                for entry in list.sequence_values::<Table>() {
                    bump_count(count)?;
                    let item = entry?;
                    let id = opt_string(&item, "id").unwrap_or_default();
                    let label = opt_string(&item, "label").unwrap_or_else(|| id.clone());
                    items.push(TabItem { id, label });
                }
            }
            Ok(UiNode::Tabs {
                active: opt_string(&table, "active").unwrap_or_default(),
                items,
                action: opt_string(&table, "action").unwrap_or_default(),
            })
        }
        "timeline" => {
            let mut items = Vec::new();
            if let Ok(Value::Table(list)) = table.get::<Value>("items") {
                for entry in list.sequence_values::<Table>() {
                    bump_count(count)?;
                    let item = entry?;
                    items.push(TimelineItem {
                        date: opt_string(&item, "date"),
                        title: opt_string(&item, "title").unwrap_or_default(),
                        detail: opt_string(&item, "detail"),
                        badge: opt_string(&item, "badge"),
                        path: opt_string(&item, "path"),
                        tone: opt_tone(&item),
                    });
                }
            }
            Ok(UiNode::Timeline { items })
        }
        "kanban" | "board" => {
            let mut columns = Vec::new();
            if let Ok(Value::Table(list)) = table.get::<Value>("columns") {
                for entry in list.sequence_values::<Table>() {
                    bump_count(count)?;
                    let col = entry?;
                    let col_id = opt_string(&col, "id").unwrap_or_default();
                    let col_title = opt_string(&col, "title").unwrap_or_else(|| col_id.clone());
                    let mut cards = Vec::new();
                    if let Ok(Value::Table(card_list)) = col.get::<Value>("cards") {
                        for card_entry in card_list.sequence_values::<Table>() {
                            bump_count(count)?;
                            let card = card_entry?;
                            let cid = opt_string(&card, "id").unwrap_or_default();
                            if cid.is_empty() {
                                continue;
                            }
                            cards.push(KanbanCardSpec {
                                checked: opt_bool(&card, "checked"),
                                edit_text: opt_string(&card, "edit_text"),
                                id: cid.clone(),
                                title: opt_string(&card, "title").unwrap_or(cid),
                                detail: opt_string(&card, "detail"),
                                badge: opt_string(&card, "badge"),
                                path: opt_string(&card, "path"),
                                tone: opt_tone(&card),
                            });
                        }
                    }
                    if !col_id.is_empty() {
                        columns.push(KanbanColumnSpec {
                            id: col_id,
                            title: col_title,
                            cards,
                        });
                    }
                }
            }
            Ok(UiNode::Kanban {
                id: opt_string(&table, "id").unwrap_or_else(|| "kanban".into()),
                columns,
                on_change: opt_string(&table, "on_change").unwrap_or_default(),
                height: opt_height(&table),
            })
        }
        "whiteboard" | "canvas" => {
            let mut board = WhiteboardBoardSpec::default();
            let board_tbl = match table.get::<Value>("board") {
                Ok(Value::Table(t)) => Some(t),
                _ => None,
            };
            let src = board_tbl.as_ref().unwrap_or(&table);
            let mut total_points = 0usize;
            if let Ok(Value::Table(shapes)) = src.get::<Value>("shapes") {
                for entry in shapes.sequence_values::<Table>() {
                    bump_count(count)?;
                    let s = entry?;
                    let key = opt_string(&s, "key")
                        .or_else(|| opt_string(&s, "id"))
                        .unwrap_or_default();
                    if key.is_empty() {
                        continue;
                    }
                    let mut points = Vec::new();
                    if let Ok(Value::Table(pts)) = s.get::<Value>("points") {
                        for pt in pts.sequence_values::<Table>() {
                            ensure!(
                                points.len() < MAX_WHITEBOARD_SHAPE_POINTS,
                                "Whiteboard shape exceeds max point count"
                            );
                            ensure!(
                                total_points < MAX_WHITEBOARD_TOTAL_POINTS,
                                "Whiteboard exceeds max total point count"
                            );
                            if let Ok(pair) = pt {
                                let raw_x = pair.get::<f64>(1).unwrap_or(0.0);
                                let raw_y = pair.get::<f64>(2).unwrap_or(0.0);
                                if raw_x.is_finite() && raw_y.is_finite() {
                                    let px = (raw_x as f32).clamp(-1_000_000.0, 1_000_000.0);
                                    let py = (raw_y as f32).clamp(-1_000_000.0, 1_000_000.0);
                                    points.push((px, py));
                                    total_points += 1;
                                }
                            }
                        }
                    }
                    board.shapes.push(WhiteboardShapeSpec {
                        key: key.clone(),
                        name: opt_string(&s, "name").unwrap_or(key),
                        kind: opt_string(&s, "kind").unwrap_or_else(default_shape_kind),
                        text: opt_string(&s, "text"),
                        sides: opt_f32(&s, "sides").map(|n| n.clamp(3.0, 24.0) as u8),
                        corner: opt_string(&s, "corner"),
                        points,
                        width: opt_f32(&s, "width").map(|w| w.clamp(0.5, 64.0)),
                        x: opt_coord(&s, "x", 0.0),
                        y: opt_coord(&s, "y", 0.0),
                        w: opt_extent(&s, "w", default_shape_w()),
                        h: opt_extent(&s, "h", default_shape_h()),
                        hue: opt_f32(&s, "hue").unwrap_or(0.0).max(0.0) as usize,
                        hidden: opt_bool(&s, "hidden"),
                        locked: opt_bool(&s, "locked"),
                        label: opt_string(&s, "label"),
                    });
                }
            }
            if let Ok(Value::Table(links)) = src.get::<Value>("links") {
                for entry in links.sequence_values::<Table>() {
                    bump_count(count)?;
                    let l = entry?;
                    let key = opt_string(&l, "key")
                        .or_else(|| opt_string(&l, "id"))
                        .unwrap_or_default();
                    let from = opt_string(&l, "from").unwrap_or_default();
                    let to = opt_string(&l, "to").unwrap_or_default();
                    if key.is_empty() || from.is_empty() || to.is_empty() || from == to {
                        continue;
                    }
                    board.links.push(WhiteboardLinkSpec {
                        key,
                        from,
                        to,
                        label: opt_string(&l, "label"),
                        elbow: opt_bool(&l, "elbow"),
                    });
                }
            }
            Ok(UiNode::Whiteboard {
                id: opt_string(&table, "id").unwrap_or_else(|| "whiteboard".into()),
                board,
                on_change: opt_string(&table, "on_change"),
                height: opt_height(&table),
            })
        }
        "mindmap" | "mind_map" => {
            let root = if let Ok(Value::Table(root_tbl)) = table.get::<Value>("root") {
                parse_mindmap_topic(&root_tbl, 0, count)?
            } else {
                MindMapTopicSpec {
                    key: "root".into(),
                    text: "Central Idea".into(),
                    children: Vec::new(),
                }
            };
            let viewport = if let Ok(Value::Table(vp)) = table.get::<Value>("viewport") {
                Some(MindMapViewportSpec {
                    x: opt_coord(&vp, "x", -240.0),
                    y: opt_coord(&vp, "y", -180.0),
                    zoom: opt_f32(&vp, "zoom").unwrap_or(1.0).clamp(0.1, 8.0),
                })
            } else {
                None
            };
            Ok(UiNode::MindMap {
                id: opt_string(&table, "id").unwrap_or_else(|| "mindmap".into()),
                root,
                selected: opt_string(&table, "selected"),
                viewport,
                on_select: opt_string(&table, "on_select"),
                on_add: opt_string(&table, "on_add"),
                on_remove: opt_string(&table, "on_remove"),
                on_rename: opt_string(&table, "on_rename"),
                on_viewport: opt_string(&table, "on_viewport"),
                height: opt_height(&table),
            })
        }
        "countdown" => Ok(UiNode::Countdown {
            seconds: opt_f64(&table, "seconds")
                .map(|n| n.round().clamp(i64::MIN as f64, i64::MAX as f64) as i64)
                .unwrap_or(0),
            duration: opt_f64(&table, "duration")
                .map(|n| n.round().clamp(1.0, u32::MAX as f64) as u32)
                .unwrap_or(1),
            label: opt_string(&table, "label").unwrap_or_default(),
            running: opt_bool(&table, "running"),
        }),
        other => bail!("Unknown plugin UI node type '{other}'"),
    }
}

fn parse_mindmap_topic(
    table: &Table,
    depth: usize,
    count: &mut usize,
) -> Result<MindMapTopicSpec> {
    ensure!(depth <= 16, "Mind map nesting exceeds limit");
    bump_count(count)?;
    let key = opt_string(table, "key")
        .or_else(|| opt_string(table, "id"))
        .unwrap_or_else(|| format!("topic-{depth}"));
    let text = opt_string(table, "text")
        .or_else(|| opt_string(table, "title"))
        .unwrap_or_else(|| key.clone());
    let mut children = Vec::new();
    if let Ok(Value::Table(list)) = table.get::<Value>("children") {
        for entry in list.sequence_values::<Table>() {
            children.push(parse_mindmap_topic(&entry?, depth + 1, count)?);
        }
    }
    Ok(MindMapTopicSpec {
        key,
        text,
        children,
    })
}

/// Registers ergonomic `stwdiu.ui.*` builder functions inside a Lua state.
pub(crate) fn register_ui_module(lua: &Lua) -> mlua::Result<Table> {
    let ui = lua.create_table()?;

    let merge_opts = |node: &Table, opts: Option<Table>| -> mlua::Result<()> {
        if let Some(opts) = opts {
            for pair in opts.pairs::<Value, Value>() {
                let (k, v) = pair?;
                if matches!(&k, Value::String(s) if s.to_str().ok().as_deref() == Some("type")) {
                    continue;
                }
                node.set(k, v)?;
            }
        }
        Ok(())
    };

    ui.set(
        "column",
        lua.create_function(move |lua, (children, opts): (Table, Option<Table>)| {
            let t = lua.create_table()?;
            t.set("type", "column")?;
            t.set("children", children)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    ui.set(
        "row",
        lua.create_function(move |lua, (children, opts): (Table, Option<Table>)| {
            let t = lua.create_table()?;
            t.set("type", "row")?;
            t.set("children", children)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    ui.set(
        "grid",
        lua.create_function(
            move |lua, (columns, children, opts): (u8, Table, Option<Table>)| {
                let t = lua.create_table()?;
                t.set("type", "grid")?;
                t.set("columns", columns)?;
                t.set("children", children)?;
                merge_opts(&t, opts)?;
                Ok(t)
            },
        )?,
    )?;

    ui.set(
        "card",
        lua.create_function(move |lua, (first, second): (Option<Table>, Option<Table>)| {
            let t = lua.create_table()?;
            t.set("type", "card")?;
            let first_is_children = first.as_ref().is_some_and(|tbl| {
                let has_card_opt = ["title", "subtitle", "badge", "icon", "tone", "children"]
                    .iter()
                    .any(|k| !matches!(tbl.get::<Value>(*k), Ok(Value::Nil) | Err(_)));
                !has_card_opt && tbl.raw_len() > 0
            });
            if first_is_children {
                if let Some(children) = first {
                    t.set("children", children)?;
                }
                merge_opts(&t, second)?;
            } else {
                merge_opts(&t, first)?;
                if let Some(children) = second {
                    t.set("children", children)?;
                }
            }
            Ok(t)
        })?,
    )?;

    ui.set(
        "heading",
        lua.create_function(|lua, (level, text): (u8, String)| {
            let t = lua.create_table()?;
            t.set("type", "heading")?;
            t.set("level", level)?;
            t.set("text", text)?;
            Ok(t)
        })?,
    )?;

    ui.set(
        "text",
        lua.create_function(move |lua, (text, opts): (String, Option<Table>)| {
            let t = lua.create_table()?;
            t.set("type", "text")?;
            t.set("text", text)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    ui.set(
        "muted",
        lua.create_function(|lua, text: String| {
            let t = lua.create_table()?;
            t.set("type", "muted")?;
            t.set("text", text)?;
            Ok(t)
        })?,
    )?;

    ui.set(
        "badge",
        lua.create_function(|lua, (text, tone): (String, Option<String>)| {
            let t = lua.create_table()?;
            t.set("type", "badge")?;
            t.set("text", text)?;
            if let Some(tone) = tone {
                t.set("tone", tone)?;
            }
            Ok(t)
        })?,
    )?;

    ui.set(
        "stat",
        lua.create_function(
            move |lua, (label, value, opts): (String, Value, Option<Table>)| {
                let t = lua.create_table()?;
                t.set("type", "stat")?;
                t.set("label", label)?;
                t.set("value", value)?;
                merge_opts(&t, opts)?;
                Ok(t)
            },
        )?,
    )?;

    ui.set(
        "progress",
        lua.create_function(
            move |lua, (value, max, opts): (f64, f64, Option<Table>)| {
                let t = lua.create_table()?;
                t.set("type", "progress")?;
                t.set("value", value)?;
                t.set("max", max)?;
                merge_opts(&t, opts)?;
                Ok(t)
            },
        )?,
    )?;

    ui.set(
        "kv",
        lua.create_function(|lua, items: Table| {
            let t = lua.create_table()?;
            t.set("type", "kv")?;
            t.set("items", items)?;
            Ok(t)
        })?,
    )?;

    ui.set(
        "table",
        lua.create_function(|lua, (headers, rows): (Table, Table)| {
            let t = lua.create_table()?;
            t.set("type", "table")?;
            t.set("headers", headers)?;
            t.set("rows", rows)?;
            Ok(t)
        })?,
    )?;

    ui.set(
        "bar_chart",
        lua.create_function(|lua, items: Table| {
            let t = lua.create_table()?;
            t.set("type", "bar_chart")?;
            t.set("items", items)?;
            Ok(t)
        })?,
    )?;

    ui.set(
        "callout",
        lua.create_function(move |lua, (text, opts): (String, Option<Table>)| {
            let t = lua.create_table()?;
            t.set("type", "callout")?;
            t.set("text", text)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    ui.set(
        "markdown",
        lua.create_function(|lua, source: String| {
            let t = lua.create_table()?;
            t.set("type", "markdown")?;
            t.set("source", source)?;
            Ok(t)
        })?,
    )?;

    ui.set(
        "code",
        lua.create_function(|lua, (text, language): (String, Option<String>)| {
            let t = lua.create_table()?;
            t.set("type", "code")?;
            t.set("text", text)?;
            if let Some(language) = language {
                t.set("language", language)?;
            }
            Ok(t)
        })?,
    )?;

    ui.set(
        "divider",
        lua.create_function(|lua, ()| {
            let t = lua.create_table()?;
            t.set("type", "divider")?;
            Ok(t)
        })?,
    )?;

    ui.set(
        "button",
        lua.create_function(
            move |lua, (label, action, opts): (String, String, Option<Table>)| {
                let t = lua.create_table()?;
                t.set("type", "button")?;
                t.set("label", label)?;
                t.set("action", action)?;
                merge_opts(&t, opts)?;
                Ok(t)
            },
        )?,
    )?;

    ui.set(
        "link",
        lua.create_function(
            move |lua, (label, path, opts): (String, String, Option<Table>)| {
                let t = lua.create_table()?;
                t.set("type", "link")?;
                t.set("label", label)?;
                t.set("path", path)?;
                merge_opts(&t, opts)?;
                Ok(t)
            },
        )?,
    )?;

    ui.set(
        "input",
        lua.create_function(
            move |lua, (id, value, action, opts): (String, String, String, Option<Table>)| {
                let t = lua.create_table()?;
                t.set("type", "input")?;
                t.set("id", id)?;
                t.set("value", value)?;
                t.set("action", action)?;
                merge_opts(&t, opts)?;
                Ok(t)
            },
        )?,
    )?;

    ui.set(
        "toggle",
        lua.create_function(|lua, (label, checked, action): (String, bool, String)| {
            let t = lua.create_table()?;
            t.set("type", "toggle")?;
            t.set("label", label)?;
            t.set("checked", checked)?;
            t.set("action", action)?;
            Ok(t)
        })?,
    )?;

    ui.set(
        "tabs",
        lua.create_function(|lua, (active, items, action): (String, Table, String)| {
            let t = lua.create_table()?;
            t.set("type", "tabs")?;
            t.set("active", active)?;
            t.set("items", items)?;
            t.set("action", action)?;
            Ok(t)
        })?,
    )?;

    ui.set(
        "timeline",
        lua.create_function(|lua, items: Table| {
            let t = lua.create_table()?;
            t.set("type", "timeline")?;
            t.set("items", items)?;
            Ok(t)
        })?,
    )?;

    ui.set(
        "kanban",
        lua.create_function(move |lua, (columns, opts): (Table, Option<Table>)| {
            let t = lua.create_table()?;
            t.set("type", "kanban")?;
            t.set("columns", columns)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    ui.set(
        "whiteboard",
        lua.create_function(move |lua, (board, opts): (Table, Option<Table>)| {
            let t = lua.create_table()?;
            t.set("type", "whiteboard")?;
            t.set("board", board)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    ui.set(
        "mindmap",
        lua.create_function(move |lua, (root, opts): (Table, Option<Table>)| {
            let t = lua.create_table()?;
            t.set("type", "mindmap")?;
            t.set("root", root)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    ui.set(
        "countdown",
        lua.create_function(move |lua, opts: Option<Table>| {
            let t = lua.create_table()?;
            t.set("type", "countdown")?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    Ok(ui)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval_node(script: &str) -> Result<UiNode> {
        let lua = Lua::new();
        let ui = register_ui_module(&lua)?;
        lua.globals().set("ui", ui)?;
        let val: Value = lua.load(script).eval()?;
        UiNode::from_lua_value(val)
    }

    #[test]
    fn max_ui_nodes_enforced_across_collections_and_nan_points_dropped() {
        let big_table = r#"
            local rows = {}
            for i = 1, 2100 do rows[i] = { "cell" } end
            return ui.table({ "Col" }, rows)
        "#;
        assert!(eval_node(big_table).is_err());

        let big_kanban = r#"
            local cards = {}
            for i = 1, 2100 do cards[i] = { id = "c" .. i, title = "Card" } end
            return ui.kanban({ { id = "1", title = "Todo", cards = cards } }, { on_change = "ch" })
        "#;
        assert!(eval_node(big_kanban).is_err());

        let big_wb = r#"
            local shapes = {}
            for i = 1, 2100 do shapes[i] = { key = "s" .. i, kind = "rect" } end
            return ui.whiteboard({ shapes = shapes, links = {} })
        "#;
        assert!(eval_node(big_wb).is_err());

        let big_mm = r#"
            local kids = {}
            for i = 1, 2100 do kids[i] = { key = "k" .. i, text = "Idea" } end
            return ui.mindmap({ key = "root", text = "Root", children = kids })
        "#;
        assert!(eval_node(big_mm).is_err());

        let nan_wb = r#"
            return ui.whiteboard({
                shapes = { { key = "p1", kind = "draw", points = { {0/0, 1}, {2, 1/0}, {3, 4} } } },
                links = {}
            })
        "#;
        match eval_node(nan_wb).unwrap() {
            UiNode::Whiteboard { board, .. } => {
                assert_eq!(board.shapes[0].points, vec![(3.0, 4.0)]);
            }
            other => panic!("expected whiteboard, got {other:?}"),
        }

        // merge_opts must not let opts overwrite node type.
        let forged = r#"return ui.text("hello", { type = "divider" })"#;
        assert!(matches!(eval_node(forged).unwrap(), UiNode::Text { .. }));
    }

    #[test]
    fn card_kanban_and_countdown_accept_ergonomic_signatures() {
        // ui.card accepts both (opts, children) and (children, opts?) and nil opts.
        let c1 = eval_node(r#"return ui.card({ title = "A" }, { ui.text("x") })"#).unwrap();
        let c2 = eval_node(r#"return ui.card({ ui.text("x") }, { title = "B" })"#).unwrap();
        let c3 = eval_node(r#"return ui.card(nil, { ui.text("x") })"#).unwrap();
        assert!(matches!(c1, UiNode::Card { title: Some(ref t), ref children, .. } if t == "A" && children.len() == 1));
        assert!(matches!(c2, UiNode::Card { title: Some(ref t), ref children, .. } if t == "B" && children.len() == 1));
        assert!(matches!(c3, UiNode::Card { title: None, ref children, .. } if children.len() == 1));

        // ui.kanban without on_change parses as read-only board (empty action).
        let kb = eval_node(r#"return ui.kanban({ { id = "1", title = "Todo", cards = {} } })"#).unwrap();
        assert!(matches!(kb, UiNode::Kanban { ref on_change, .. } if on_change.is_empty()));

        // ui.countdown tolerates floats and omitted fields.
        let cd = eval_node(r#"return ui.countdown({ seconds = 12.6, duration = 60.2, label = "Sprint", running = true })"#).unwrap();
        assert!(matches!(cd, UiNode::Countdown { seconds: 13, duration: 60, running: true, .. }));
        let cd_empty = eval_node(r#"return ui.countdown()"#).unwrap();
        assert!(matches!(cd_empty, UiNode::Countdown { seconds: 0, duration: 1, running: false, .. }));
    }

    #[test]
    fn all_builders_depth_limit_and_countdown_helper() {
        let tree = eval_node(
            r#"
            return ui.column({
                ui.row({ ui.badge("New", "accent"), ui.muted("Sub"), ui.divider() }, { wrap = true }),
                ui.grid(2, {
                    ui.stat("Words", "1200", { detail = "+200", tone = "success" }),
                    ui.progress(50, 100, { label = "Goal", tone = "success" }),
                }),
                ui.kv({ { key = "POV", value = "Mira" } }),
                ui.table({ "A", "B" }, { { "1", "2" } }),
                ui.bar_chart({ { label = "Ch1", value = 10, max = 20 } }),
                ui.callout("Watch tone", { title = "Note", tone = "warning" }),
                ui.markdown("**Bold** text"),
                ui.code("local x = 1", "lua"),
                ui.button("Run", "run_it", { tone = "accent" }),
                ui.link("Open", "Texts/Alpha.md"),
                ui.input("q", "", "search", { placeholder = "Find..." }),
                ui.toggle("Enabled", true, "toggle_it"),
                ui.tabs("a", { { id = "a", label = "A" }, { id = "b", label = "B" } }, "tab_it"),
                ui.timeline({ { title = "Beat 1", date = "Day 1", path = "Texts/Alpha.md" } }),
                ui.card({ title = "Timer" }, { ui.countdown({ seconds = 10, duration = 60, running = true }) }),
            })
        "#,
        )
        .unwrap();
        assert!(tree.has_running_countdown());
        assert!(!eval_node(r#"return ui.countdown({ seconds = 10, duration = 60, running = false })"#)
            .unwrap()
            .has_running_countdown());

        // Deeply nested columns exceed MAX_UI_DEPTH (32).
        let deep = r#"
            local node = ui.text("leaf")
            for i = 1, 40 do
                node = ui.column({ node })
            end
            return node
        "#;
        assert!(eval_node(deep).is_err());

        // Oversized bar_chart / tabs / timeline / kv hit MAX_UI_NODES.
        let big_kv = r#"
            local items = {}
            for i = 1, 2100 do items[i] = { key = "k" .. i, value = "v" } end
            return ui.kv(items)
        "#;
        assert!(eval_node(big_kv).is_err());
    }
}
