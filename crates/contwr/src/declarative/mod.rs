mod render;

use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use crate::display::{BarItem, KeyValueItem, TabItem, TimelineItem};
use crate::theme::{IconSize, Tone};

pub use render::{ActionCallback, LinkCallback, ViewHost, render_view};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
    Baseline,
}

impl Align {
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "start" | "top" | "left" => Some(Self::Start),
            "center" | "middle" => Some(Self::Center),
            "end" | "bottom" | "right" => Some(Self::End),
            "stretch" => Some(Self::Stretch),
            "baseline" => Some(Self::Baseline),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Justify {
    Start,
    Center,
    End,
    Between,
    Around,
}

impl Justify {
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "start" | "left" | "top" => Some(Self::Start),
            "center" | "middle" => Some(Self::Center),
            "end" | "right" | "bottom" => Some(Self::End),
            "between" | "space-between" | "space_between" => Some(Self::Between),
            "around" | "space-around" | "space_around" => Some(Self::Around),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SurfaceKind {
    None,
    Sunken,
    Surface,
    Card,
    Overlay,
    Accent,
}

impl SurfaceKind {
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "none" | "transparent" => Some(Self::None),
            "sunken" => Some(Self::Sunken),
            "surface" | "subtle" => Some(Self::Surface),
            "card" | "raised" => Some(Self::Card),
            "overlay" => Some(Self::Overlay),
            "accent" => Some(Self::Accent),
            _ => None,
        }
    }
}

/// Optional layout, sizing, surface, and interaction modifiers shared across declarative containers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StyleProps {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub px: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub py: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flex: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<Align>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub justify: Option<Justify>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<SurfaceKind>,
    #[serde(default)]
    pub border: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    #[serde(default)]
    pub disabled: bool,
}

impl StyleProps {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SelectOption {
    pub id: String,
    pub label: String,
}

/// Default untyped extension node for host apps that register custom widgets dynamically.
#[derive(Clone, Debug, PartialEq)]
pub struct CustomNode {
    pub kind: String,
    pub props: JsonValue,
    pub children: Vec<ViewNode<CustomNode>>,
}

/// App-agnostic declarative UI tree rendered via `render_view` and extensible via `Custom(Ext)`.
#[derive(Clone, Debug, PartialEq)]
pub enum ViewNode<Ext = CustomNode> {
    Column {
        gap: Option<f32>,
        style: StyleProps,
        children: Vec<ViewNode<Ext>>,
    },
    Row {
        gap: Option<f32>,
        wrap: bool,
        style: StyleProps,
        children: Vec<ViewNode<Ext>>,
    },
    Grid {
        columns: u8,
        gap: Option<f32>,
        style: StyleProps,
        children: Vec<ViewNode<Ext>>,
    },
    Box {
        style: StyleProps,
        action: Option<String>,
        payload: Option<String>,
        children: Vec<ViewNode<Ext>>,
    },
    Scroll {
        height: Option<f32>,
        edge_fade: Option<f32>,
        style: StyleProps,
        children: Vec<ViewNode<Ext>>,
    },
    Spacer {
        size: Option<f32>,
    },
    Card {
        title: Option<String>,
        subtitle: Option<String>,
        badge: Option<String>,
        icon: Option<String>,
        tone: Tone,
        style: StyleProps,
        children: Vec<ViewNode<Ext>>,
    },
    Collapsible {
        id: String,
        title: String,
        badge: Option<String>,
        open: Option<bool>,
        default_open: bool,
        action: Option<String>,
        children: Vec<ViewNode<Ext>>,
    },
    Heading {
        level: u8,
        text: String,
    },
    Text {
        text: String,
        tone: Tone,
        bold: bool,
        italic: bool,
        mono: bool,
    },
    Icon {
        name: String,
        tone: Tone,
        size: IconSize,
    },
    Badge {
        text: String,
        tone: Tone,
    },
    Stat {
        label: String,
        value: String,
        detail: Option<String>,
        tone: Tone,
    },
    Progress {
        value: f32,
        max: f32,
        label: Option<String>,
        tone: Tone,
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
        tone: Tone,
    },
    Code {
        language: Option<String>,
        text: String,
    },
    Divider,
    Empty {
        title: String,
        detail: Option<String>,
        icon: Option<String>,
    },
    Timeline {
        items: Vec<TimelineItem>,
    },
    Countdown {
        seconds: i64,
        duration: u32,
        label: String,
        running: bool,
    },
    Button {
        label: String,
        action: String,
        payload: Option<String>,
        icon: Option<String>,
        tone: Tone,
        subtle: bool,
        disabled: bool,
        tooltip: Option<String>,
    },
    IconButton {
        icon: String,
        action: String,
        payload: Option<String>,
        tooltip: Option<String>,
        disabled: bool,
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
    Checkbox {
        label: String,
        checked: bool,
        action: String,
    },
    Slider {
        id: String,
        label: Option<String>,
        value: f32,
        min: f32,
        max: f32,
        step: f32,
        action: String,
    },
    Select {
        id: String,
        label: Option<String>,
        selected: String,
        options: Vec<SelectOption>,
        action: String,
    },
    Tabs {
        active: String,
        items: Vec<TabItem>,
        action: String,
    },
    Custom(Ext),
}

impl<Ext> ViewNode<Ext> {
    pub fn children(&self) -> Option<&[ViewNode<Ext>]> {
        match self {
            Self::Column { children, .. }
            | Self::Row { children, .. }
            | Self::Grid { children, .. }
            | Self::Box { children, .. }
            | Self::Scroll { children, .. }
            | Self::Card { children, .. }
            | Self::Collapsible { children, .. } => Some(children),
            _ => None,
        }
    }

    pub fn any(&self, pred: &impl Fn(&Self) -> bool) -> bool {
        if pred(self) {
            return true;
        }
        self.children()
            .is_some_and(|kids| kids.iter().any(|child| child.any(pred)))
    }

    pub fn has_running_countdown(&self) -> bool {
        self.any(&|node| matches!(node, Self::Countdown { running: true, .. }))
    }

    pub fn collect_inputs(&self, out: &mut Vec<(String, String, Option<String>, String)>) {
        match self {
            Self::TextInput {
                id,
                value,
                placeholder,
                action,
                ..
            } => out.push((id.clone(), value.clone(), placeholder.clone(), action.clone())),
            _ => {
                if let Some(children) = self.children() {
                    for child in children {
                        child.collect_inputs(out);
                    }
                }
            }
        }
    }
}
