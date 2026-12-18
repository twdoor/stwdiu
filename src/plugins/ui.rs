use anyhow::{Result, bail, ensure};
use ely_canvas::{
    Board as ElyBoard, Corner as ElyCorner, Frame as ElyFrame, Link as ElyLink, Shape as ElyShape,
    ShapeKind as ElyShapeKind, Topic as ElyTopic, Viewport as ElyViewport,
};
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

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct WhiteboardShapeSpec {
    pub(crate) key: String,
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default = "default_shape_kind")]
    pub(crate) kind: String,
    #[serde(default)]
    pub(crate) text: Option<String>,
    #[serde(default)]
    pub(crate) sides: Option<u8>,
    #[serde(default)]
    pub(crate) corner: Option<String>,
    #[serde(default)]
    pub(crate) points: Vec<(f32, f32)>,
    #[serde(default)]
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
    #[serde(default)]
    pub(crate) hidden: bool,
    #[serde(default)]
    pub(crate) locked: bool,
    #[serde(default)]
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
    #[serde(default)]
    pub(crate) label: Option<String>,
    #[serde(default)]
    pub(crate) elbow: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct WhiteboardBoardSpec {
    #[serde(default)]
    pub(crate) shapes: Vec<WhiteboardShapeSpec>,
    #[serde(default)]
    pub(crate) links: Vec<WhiteboardLinkSpec>,
}

impl WhiteboardBoardSpec {
    pub(crate) fn to_ely_board(&self) -> ElyBoard {
        let mut shapes = Vec::with_capacity(self.shapes.len());
        let mut shape_keys = std::collections::HashSet::new();
        for s in &self.shapes {
            if s.key.is_empty() || !shape_keys.insert(s.key.clone()) {
                continue;
            }
            let corner = match s.corner.as_deref().unwrap_or("br") {
                "tl" | "top_left" => ElyCorner::TopLeft,
                "tr" | "top_right" => ElyCorner::TopRight,
                "bl" | "bottom_left" => ElyCorner::BottomLeft,
                _ => ElyCorner::BottomRight,
            };
            let kind = match s.kind.trim().to_ascii_lowercase().as_str() {
                "rect" | "rectangle" => ElyShapeKind::Rect,
                "ellipse" | "circle" => ElyShapeKind::Ellipse,
                "polygon" => ElyShapeKind::Polygon(s.sides.unwrap_or(6).max(3)),
                "line" => ElyShapeKind::Line(corner),
                "arrow" => ElyShapeKind::Arrow(corner),
                "text" => ElyShapeKind::Text(s.text.clone().unwrap_or_default().into()),
                "path" => ElyShapeKind::Path {
                    points: s.points.clone(),
                    width: s.width.unwrap_or(2.0).max(0.5),
                },
                _ => ElyShapeKind::Note(s.text.clone().unwrap_or_default().into()),
            };
            let name = if s.name.is_empty() {
                s.key.clone()
            } else {
                s.name.clone()
            };
            let mut shape = ElyShape::new(
                s.key.clone(),
                name,
                kind,
                ElyFrame::new(s.x, s.y, s.w.max(20.0), s.h.max(20.0)),
            );
            shape.hue = s.hue;
            shape.hidden = s.hidden;
            shape.locked = s.locked;
            shape.label = s.label.clone().map(Into::into);
            shapes.push(shape);
        }

        let mut links = Vec::with_capacity(self.links.len());
        for l in &self.links {
            if l.key.is_empty()
                || l.from.is_empty()
                || l.to.is_empty()
                || l.from == l.to
                || !shape_keys.contains(&l.from)
                || !shape_keys.contains(&l.to)
            {
                continue;
            }
            let mut link = ElyLink::new(l.key.clone(), l.from.clone(), l.to.clone());
            if let Some(label) = &l.label {
                link = link.label(label.clone());
            }
            if l.elbow {
                link = link.elbow();
            }
            links.push(link);
        }

        ElyBoard { shapes, links }
    }

    pub(crate) fn from_ely_board(board: &ElyBoard) -> Self {
        let corner_str = |c: ElyCorner| match c {
            ElyCorner::TopLeft => "tl",
            ElyCorner::TopRight => "tr",
            ElyCorner::BottomRight => "br",
            ElyCorner::BottomLeft => "bl",
        };
        let shapes = board
            .shapes
            .iter()
            .map(|s| {
                let (kind, text, sides, corner, points, width) = match &s.kind {
                    ElyShapeKind::Rect => ("rect", None, None, None, Vec::new(), None),
                    ElyShapeKind::Ellipse => ("ellipse", None, None, None, Vec::new(), None),
                    ElyShapeKind::Polygon(n) => ("polygon", None, Some(*n), None, Vec::new(), None),
                    ElyShapeKind::Line(c) => {
                        ("line", None, None, Some(corner_str(*c).to_owned()), Vec::new(), None)
                    }
                    ElyShapeKind::Arrow(c) => {
                        ("arrow", None, None, Some(corner_str(*c).to_owned()), Vec::new(), None)
                    }
                    ElyShapeKind::Text(t) => {
                        ("text", Some(t.to_string()), None, None, Vec::new(), None)
                    }
                    ElyShapeKind::Path { points, width } => {
                        ("path", None, None, None, points.clone(), Some(*width))
                    }
                    ElyShapeKind::Note(t) => {
                        ("note", Some(t.to_string()), None, None, Vec::new(), None)
                    }
                };
                WhiteboardShapeSpec {
                    key: s.key.to_string(),
                    name: s.name.to_string(),
                    kind: kind.into(),
                    text,
                    sides,
                    corner,
                    points,
                    width,
                    x: s.frame.x,
                    y: s.frame.y,
                    w: s.frame.w,
                    h: s.frame.h,
                    hue: s.hue,
                    hidden: s.hidden,
                    locked: s.locked,
                    label: s.label.as_ref().map(|l| l.to_string()),
                }
            })
            .collect();
        let links = board
            .links
            .iter()
            .map(|l| WhiteboardLinkSpec {
                key: l.key.to_string(),
                from: l.from.to_string(),
                to: l.to.to_string(),
                label: l.label.as_ref().map(|s| s.to_string()),
                elbow: l.elbow,
            })
            .collect();
        Self { shapes, links }
    }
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

impl Default for MindMapViewportSpec {
    fn default() -> Self {
        Self {
            x: -240.0,
            y: -180.0,
            zoom: 1.0,
        }
    }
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
        on_move: Option<String>,
        on_open: Option<String>,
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
        viewport: MindMapViewportSpec,
        on_select: Option<String>,
        on_add: Option<String>,
        on_remove: Option<String>,
        on_rename: Option<String>,
        on_viewport: Option<String>,
        height: Option<f32>,
    },
    Pomodoro {
        id: String,
        focus_minutes: u16,
        short_break_minutes: u16,
        long_break_minutes: u16,
        rounds: u8,
        on_phase: Option<String>,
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

fn opt_f32(table: &Table, key: &str) -> Option<f32> {
    match table.get::<Value>(key).ok()? {
        Value::Number(n) if n.is_finite() => Some(n as f32),
        Value::Integer(n) => Some(n as f32),
        _ => None,
    }
}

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
            gap: opt_f32(&table, "gap"),
            children: parse_children(&table, depth, count)?,
        }),
        "row" | "hstack" => Ok(UiNode::Row {
            gap: opt_f32(&table, "gap"),
            wrap: opt_bool(&table, "wrap"),
            children: parse_children(&table, depth, count)?,
        }),
        "grid" => Ok(UiNode::Grid {
            columns: opt_f32(&table, "columns")
                .map(|c| (c.round() as u8).clamp(1, 4))
                .unwrap_or(2),
            gap: opt_f32(&table, "gap"),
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
                    if let Value::String(s) = h? {
                        headers.push(s.to_str()?.to_owned());
                    }
                }
            }
            let mut rows = Vec::new();
            if let Ok(Value::Table(list)) = table.get::<Value>("rows") {
                for r in list.sequence_values::<Table>() {
                    let mut cells = Vec::new();
                    for cell in r?.sequence_values::<Value>() {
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
                    let col = entry?;
                    let col_id = opt_string(&col, "id").unwrap_or_default();
                    let col_title = opt_string(&col, "title").unwrap_or_else(|| col_id.clone());
                    let mut cards = Vec::new();
                    if let Ok(Value::Table(card_list)) = col.get::<Value>("cards") {
                        for card_entry in card_list.sequence_values::<Table>() {
                            let card = card_entry?;
                            let cid = opt_string(&card, "id").unwrap_or_default();
                            if cid.is_empty() {
                                continue;
                            }
                            cards.push(KanbanCardSpec {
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
                on_move: opt_string(&table, "on_move"),
                on_open: opt_string(&table, "on_open"),
                height: opt_f32(&table, "height"),
            })
        }
        "whiteboard" | "canvas" => {
            let mut board = WhiteboardBoardSpec::default();
            let board_tbl = match table.get::<Value>("board") {
                Ok(Value::Table(t)) => Some(t),
                _ => None,
            };
            let src = board_tbl.as_ref().unwrap_or(&table);
            if let Ok(Value::Table(shapes)) = src.get::<Value>("shapes") {
                for entry in shapes.sequence_values::<Table>() {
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
                            if let Ok(pair) = pt {
                                let px = pair.get::<f64>(1).unwrap_or(0.0) as f32;
                                let py = pair.get::<f64>(2).unwrap_or(0.0) as f32;
                                points.push((px, py));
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
                        width: opt_f32(&s, "width"),
                        x: opt_f32(&s, "x").unwrap_or(0.0),
                        y: opt_f32(&s, "y").unwrap_or(0.0),
                        w: opt_f32(&s, "w").unwrap_or_else(default_shape_w),
                        h: opt_f32(&s, "h").unwrap_or_else(default_shape_h),
                        hue: opt_f32(&s, "hue").unwrap_or(0.0).max(0.0) as usize,
                        hidden: opt_bool(&s, "hidden"),
                        locked: opt_bool(&s, "locked"),
                        label: opt_string(&s, "label"),
                    });
                }
            }
            if let Ok(Value::Table(links)) = src.get::<Value>("links") {
                for entry in links.sequence_values::<Table>() {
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
                height: opt_f32(&table, "height"),
            })
        }
        "mindmap" | "mind_map" => {
            let root = if let Ok(Value::Table(root_tbl)) = table.get::<Value>("root") {
                parse_mindmap_topic(&root_tbl, 0)?
            } else {
                MindMapTopicSpec {
                    key: "root".into(),
                    text: "Central Idea".into(),
                    children: Vec::new(),
                }
            };
            let viewport = if let Ok(Value::Table(vp)) = table.get::<Value>("viewport") {
                MindMapViewportSpec {
                    x: opt_f32(&vp, "x").unwrap_or(-240.0),
                    y: opt_f32(&vp, "y").unwrap_or(-180.0),
                    zoom: opt_f32(&vp, "zoom").unwrap_or(1.0),
                }
            } else {
                MindMapViewportSpec::default()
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
                height: opt_f32(&table, "height"),
            })
        }
        "pomodoro" | "timer" => Ok(UiNode::Pomodoro {
            id: opt_string(&table, "id").unwrap_or_else(|| "pomodoro".into()),
            focus_minutes: opt_f32(&table, "focus").unwrap_or(25.0).clamp(1.0, 180.0) as u16,
            short_break_minutes: opt_f32(&table, "short_break")
                .unwrap_or(5.0)
                .clamp(1.0, 60.0) as u16,
            long_break_minutes: opt_f32(&table, "long_break")
                .unwrap_or(15.0)
                .clamp(1.0, 90.0) as u16,
            rounds: opt_f32(&table, "rounds").unwrap_or(4.0).clamp(1.0, 12.0) as u8,
            on_phase: opt_string(&table, "on_phase"),
        }),
        other => bail!("Unknown plugin UI node type '{other}'"),
    }
}

fn parse_mindmap_topic(table: &Table, depth: usize) -> Result<MindMapTopicSpec> {
    ensure!(depth <= 16, "Mind map nesting exceeds limit");
    let key = opt_string(table, "key")
        .or_else(|| opt_string(table, "id"))
        .unwrap_or_else(|| format!("topic-{depth}"));
    let text = opt_string(table, "text")
        .or_else(|| opt_string(table, "title"))
        .unwrap_or_else(|| key.clone());
    let mut children = Vec::new();
    if let Ok(Value::Table(list)) = table.get::<Value>("children") {
        for entry in list.sequence_values::<Table>() {
            children.push(parse_mindmap_topic(&entry?, depth + 1)?);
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
        lua.create_function(move |lua, (opts, children): (Table, Option<Table>)| {
            let t = lua.create_table()?;
            t.set("type", "card")?;
            merge_opts(&t, Some(opts))?;
            if let Some(children) = children {
                t.set("children", children)?;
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
        "pomodoro",
        lua.create_function(move |lua, opts: Option<Table>| {
            let t = lua.create_table()?;
            t.set("type", "pomodoro")?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    Ok(ui)
}
