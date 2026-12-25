use anyhow::{Result, bail, ensure};
use mlua::{Function, Lua, Table, Value};
use serde_json::{Map as JsonMap, Number as JsonNumber, Value as JsonValue};

use crate::declarative::{
    Align, CustomNode, Justify, SelectOption, StyleProps, SurfaceKind, ViewNode,
};
use crate::display::{BarItem, KeyValueItem, TabItem, TimelineItem};
use crate::icons::{known_icon_names, parse_icon_name};
use crate::theme::{IconSize, Tone};

const NODE_META_KEY: &str = "__contwr_node_meta";

#[derive(Clone, Copy, Debug)]
pub struct ParseLimits {
    pub max_depth: usize,
    pub max_nodes: usize,
}

impl Default for ParseLimits {
    fn default() -> Self {
        Self {
            max_depth: 32,
            max_nodes: 2_000,
        }
    }
}

/// Safe raw-table parsing helpers shared by built-in and host custom Lua/Luau node parsers.
///
/// Every helper uses `raw_get` so the fluent node metatable's `__index` methods never collide
/// with missing option keys.
pub fn opt_string(table: &Table, key: &str) -> Option<String> {
    match table.raw_get::<Value>(key).ok()? {
        Value::String(s) => s.to_str().ok().map(|v| v.to_owned()),
        Value::Integer(n) => Some(n.to_string()),
        Value::Number(n) if n.is_finite() => Some(n.to_string()),
        Value::Boolean(b) => Some(b.to_string()),
        _ => None,
    }
}

pub fn opt_f64(table: &Table, key: &str) -> Option<f64> {
    match table.raw_get::<Value>(key).ok()? {
        Value::Number(n) if n.is_finite() => Some(n),
        Value::Integer(n) => Some(n as f64),
        _ => None,
    }
}

pub fn opt_f32(table: &Table, key: &str) -> Option<f32> {
    opt_f64(table, key).and_then(|n| {
        let v = n as f32;
        v.is_finite().then_some(v)
    })
}

pub fn opt_coord(table: &Table, key: &str, default: f32) -> f32 {
    opt_f32(table, key)
        .unwrap_or(default)
        .clamp(-1_000_000.0, 1_000_000.0)
}

pub fn opt_extent(table: &Table, key: &str, default: f32) -> f32 {
    opt_f32(table, key)
        .unwrap_or(default)
        .clamp(1.0, 100_000.0)
}

pub fn opt_height(table: &Table) -> Option<f32> {
    opt_f32(table, "height").map(|h| h.clamp(40.0, 10_000.0))
}

pub fn opt_bool(table: &Table, key: &str) -> bool {
    matches!(table.raw_get::<Value>(key).ok(), Some(Value::Boolean(true)))
}

pub fn opt_bool_opt(table: &Table, key: &str) -> Option<bool> {
    match table.raw_get::<Value>(key).ok()? {
        Value::Boolean(b) => Some(b),
        _ => None,
    }
}

pub fn opt_tone(table: &Table) -> Tone {
    opt_string(table, "tone")
        .map(|s| Tone::parse(&s))
        .unwrap_or_default()
}

pub fn opt_icon_size(table: &Table) -> IconSize {
    match opt_string(table, "size")
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("xs") => IconSize::Xs,
        Some("sm") => IconSize::Sm,
        Some("lg") => IconSize::Lg,
        _ => IconSize::Md,
    }
}

pub fn bump_count(count: &mut usize, limits: ParseLimits) -> Result<()> {
    *count += 1;
    ensure!(
        *count <= limits.max_nodes,
        "Plugin UI tree exceeds max node count"
    );
    Ok(())
}

/// Parses optional layout/sizing/surface style modifiers from either a nested `style` table
/// or top-level keys on a node table (with `style` taking precedence).
pub fn opt_style(table: &Table) -> StyleProps {
    let mut style = StyleProps::default();
    read_style_fields(table, &mut style);
    if let Ok(Value::Table(sub)) = table.raw_get::<Value>("style") {
        read_style_fields(&sub, &mut style);
    }
    style
}

fn read_style_fields(table: &Table, style: &mut StyleProps) {
    if let Some(id) = opt_string(table, "id") {
        style.id = Some(id);
    }
    if let Some(gap) = opt_f32(table, "gap") {
        style.gap = Some(gap.clamp(0.0, 200.0));
    }
    if let Some(padding) = opt_f32(table, "padding").or_else(|| opt_f32(table, "pad")) {
        style.padding = Some(padding.clamp(0.0, 200.0));
    }
    if let Some(px) = opt_f32(table, "px") {
        style.px = Some(px.clamp(0.0, 200.0));
    }
    if let Some(py) = opt_f32(table, "py") {
        style.py = Some(py.clamp(0.0, 200.0));
    }
    if let Some(w) = opt_f32(table, "width") {
        style.width = Some(w.clamp(0.0, 10_000.0));
    }
    if let Some(h) = opt_f32(table, "height") {
        style.height = Some(h.clamp(0.0, 10_000.0));
    }
    if let Some(mw) = opt_f32(table, "min_width") {
        style.min_width = Some(mw.clamp(0.0, 10_000.0));
    }
    if let Some(mw) = opt_f32(table, "max_width") {
        style.max_width = Some(mw.clamp(0.0, 10_000.0));
    }
    if let Some(flex) = opt_f32(table, "flex") {
        style.flex = Some(flex.clamp(0.0, 100.0));
    }
    if let Some(align) = opt_string(table, "align").and_then(|s| Align::parse(&s)) {
        style.align = Some(align);
    }
    if let Some(justify) = opt_string(table, "justify").and_then(|s| Justify::parse(&s)) {
        style.justify = Some(justify);
    }
    if let Some(surface) = opt_string(table, "surface").and_then(|s| SurfaceKind::parse(&s)) {
        style.surface = Some(surface);
    }
    if let Some(border) = opt_bool_opt(table, "border") {
        style.border = border;
    }
    if let Some(tooltip) = opt_string(table, "tooltip") {
        style.tooltip = Some(tooltip);
    }
    if let Some(disabled) = opt_bool_opt(table, "disabled") {
        style.disabled = disabled;
    }
}

/// Converts a Lua/Luau value to `serde_json::Value`, enforcing depth/node budgets and dropping
/// non-finite floats.
pub fn lua_value_to_json(
    value: Value,
    depth: usize,
    count: &mut usize,
    limits: ParseLimits,
) -> Result<JsonValue> {
    ensure!(depth <= limits.max_depth, "Plugin UI tree exceeds max depth");
    bump_count(count, limits)?;
    Ok(match value {
        Value::Nil => JsonValue::Null,
        Value::Boolean(b) => JsonValue::Bool(b),
        // Keep `as i64` for Luau compatibility where `mlua::Integer` is `i32`.
        #[allow(clippy::unnecessary_cast)]
        Value::Integer(n) => JsonValue::Number(JsonNumber::from(n as i64)),
        Value::Number(n) => JsonNumber::from_f64(n)
            .map(JsonValue::Number)
            .unwrap_or(JsonValue::Null),
        Value::String(s) => JsonValue::String(s.to_str()?.to_owned()),
        Value::Table(table) => {
            let len = table.raw_len();
            let mut is_array = true;
            let mut map = JsonMap::new();
            let mut arr = Vec::new();
            for pair in table.pairs::<Value, Value>() {
                let (k, v) = pair?;
                let jv = lua_value_to_json(v, depth + 1, count, limits)?;
                match k {
                    Value::Integer(i) if is_array && i >= 1 && (i as usize) <= len => {
                        arr.push(jv);
                    }
                    Value::String(s) => {
                        is_array = false;
                        map.insert(s.to_str()?.to_owned(), jv);
                    }
                    other => {
                        is_array = false;
                        map.insert(format!("{other:?}"), jv);
                    }
                }
            }
            if is_array && (!arr.is_empty() || map.is_empty()) {
                JsonValue::Array(arr)
            } else {
                for (idx, item) in arr.into_iter().enumerate() {
                    map.insert((idx + 1).to_string(), item);
                }
                JsonValue::Object(map)
            }
        }
        _ => JsonValue::Null,
    })
}

/// Parses a Lua/Luau value into a `ViewNode<CustomNode>`, routing unknown node types and
/// `ui.custom(kind, props, children)` into `ViewNode::Custom`.
pub fn parse_view_node(value: Value, limits: ParseLimits) -> Result<ViewNode<CustomNode>> {
    let mut custom = |kind: &str, table: &Table, depth: usize, count: &mut usize| -> Result<CustomNode> {
        let props = match table.raw_get::<Value>("props") {
            Ok(Value::Table(t)) => lua_value_to_json(Value::Table(t), depth + 1, count, limits)?,
            Ok(v) if !matches!(v, Value::Nil) => lua_value_to_json(v, depth + 1, count, limits)?,
            _ => {
                let mut map = JsonMap::new();
                for pair in table.pairs::<Value, Value>() {
                    let (k, v) = pair?;
                    if let Value::String(s) = k {
                        let key = s.to_str()?.to_owned();
                        if key == "type" || key == "children" {
                            continue;
                        }
                        map.insert(key, lua_value_to_json(v, depth + 1, count, limits)?);
                    }
                }
                JsonValue::Object(map)
            }
        };
        let mut children = Vec::new();
        if let Ok(Value::Table(list)) = table.raw_get::<Value>("children") {
            for item in list.sequence_values::<Value>() {
                children.push(parse_value_with(
                    item?,
                    depth + 1,
                    count,
                    limits,
                    &mut |k, t, d, c| parse_default_custom(k, t, d, c, limits),
                )?);
            }
        }
        let resolved_kind = if kind == "custom" {
            opt_string(table, "kind").unwrap_or_else(|| "custom".into())
        } else {
            kind.to_owned()
        };
        Ok(CustomNode {
            kind: resolved_kind,
            props,
            children,
        })
    };
    parse_view_node_with(value, limits, &mut custom)
}

fn parse_default_custom(
    kind: &str,
    table: &Table,
    depth: usize,
    count: &mut usize,
    limits: ParseLimits,
) -> Result<CustomNode> {
    let props = match table.raw_get::<Value>("props") {
        Ok(Value::Table(t)) => lua_value_to_json(Value::Table(t), depth + 1, count, limits)?,
        Ok(v) if !matches!(v, Value::Nil) => lua_value_to_json(v, depth + 1, count, limits)?,
        _ => JsonValue::Object(JsonMap::new()),
    };
    let children = parse_children_with(table, depth, count, limits, &mut |k, t, d, c| {
        parse_default_custom(k, t, d, c, limits)
    })?;
    let resolved_kind = if kind == "custom" {
        opt_string(table, "kind").unwrap_or_else(|| "custom".into())
    } else {
        kind.to_owned()
    };
    Ok(CustomNode {
        kind: resolved_kind,
        props,
        children,
    })
}

/// Parses a Lua/Luau value into a typed `ViewNode<Ext>`, delegating unknown node types to
/// `parse_custom`.
pub fn parse_view_node_with<Ext, F>(
    value: Value,
    limits: ParseLimits,
    parse_custom: &mut F,
) -> Result<ViewNode<Ext>>
where
    F: FnMut(&str, &Table, usize, &mut usize) -> Result<Ext>,
{
    let mut count = 0usize;
    parse_value_with(value, 0, &mut count, limits, parse_custom)
}

fn parse_value_with<Ext, F>(
    value: Value,
    depth: usize,
    count: &mut usize,
    limits: ParseLimits,
    parse_custom: &mut F,
) -> Result<ViewNode<Ext>>
where
    F: FnMut(&str, &Table, usize, &mut usize) -> Result<Ext>,
{
    ensure!(depth <= limits.max_depth, "Plugin UI tree exceeds max depth");
    bump_count(count, limits)?;

    match value {
        Value::Nil => Ok(ViewNode::Column {
            gap: None,
            style: StyleProps::default(),
            children: Vec::new(),
        }),
        Value::String(s) => Ok(ViewNode::Text {
            text: s.to_str()?.to_owned(),
            tone: Tone::Neutral,
            bold: false,
            italic: false,
            mono: false,
        }),
        Value::Integer(n) => Ok(ViewNode::Text {
            text: n.to_string(),
            tone: Tone::Neutral,
            bold: false,
            italic: false,
            mono: false,
        }),
        Value::Number(n) => Ok(ViewNode::Text {
            text: n.to_string(),
            tone: Tone::Neutral,
            bold: false,
            italic: false,
            mono: false,
        }),
        Value::Boolean(b) => Ok(ViewNode::Text {
            text: b.to_string(),
            tone: Tone::Neutral,
            bold: false,
            italic: false,
            mono: false,
        }),
        Value::Table(table) => parse_table_with(table, depth, count, limits, parse_custom),
        other => bail!("Unsupported UI node value type: {}", other.type_name()),
    }
}

fn parse_children_with<Ext, F>(
    table: &Table,
    depth: usize,
    count: &mut usize,
    limits: ParseLimits,
    parse_custom: &mut F,
) -> Result<Vec<ViewNode<Ext>>>
where
    F: FnMut(&str, &Table, usize, &mut usize) -> Result<Ext>,
{
    let mut children = Vec::new();
    if let Ok(Value::Table(list)) = table.raw_get::<Value>("children") {
        for item in list.sequence_values::<Value>() {
            children.push(parse_value_with(item?, depth + 1, count, limits, parse_custom)?);
        }
    } else {
        for item in table.sequence_values::<Value>() {
            children.push(parse_value_with(item?, depth + 1, count, limits, parse_custom)?);
        }
    }
    Ok(children)
}

fn parse_table_with<Ext, F>(
    table: Table,
    depth: usize,
    count: &mut usize,
    limits: ParseLimits,
    parse_custom: &mut F,
) -> Result<ViewNode<Ext>>
where
    F: FnMut(&str, &Table, usize, &mut usize) -> Result<Ext>,
{
    let Some(kind) = opt_string(&table, "type") else {
        let mut children = Vec::new();
        for item in table.sequence_values::<Value>() {
            children.push(parse_value_with(item?, depth + 1, count, limits, parse_custom)?);
        }
        return Ok(ViewNode::Column {
            gap: None,
            style: opt_style(&table),
            children,
        });
    };

    let normalized = kind.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "column" | "col" | "stack" => {
            let style = opt_style(&table);
            Ok(ViewNode::Column {
                gap: opt_f32(&table, "gap")
                    .or(style.gap)
                    .map(|g| g.clamp(0.0, 200.0)),
                style,
                children: parse_children_with(&table, depth, count, limits, parse_custom)?,
            })
        }
        "row" | "hstack" => {
            let style = opt_style(&table);
            Ok(ViewNode::Row {
                gap: opt_f32(&table, "gap")
                    .or(style.gap)
                    .map(|g| g.clamp(0.0, 200.0)),
                wrap: opt_bool(&table, "wrap"),
                style,
                children: parse_children_with(&table, depth, count, limits, parse_custom)?,
            })
        }
        "grid" => {
            let style = opt_style(&table);
            Ok(ViewNode::Grid {
                columns: opt_f32(&table, "columns")
                    .map(|c| (c.round() as u8).clamp(1, 4))
                    .unwrap_or(2),
                gap: opt_f32(&table, "gap")
                    .or(style.gap)
                    .map(|g| g.clamp(0.0, 200.0)),
                style,
                children: parse_children_with(&table, depth, count, limits, parse_custom)?,
            })
        }
        "box" | "container" => Ok(ViewNode::Box {
            style: opt_style(&table),
            action: opt_string(&table, "action"),
            payload: opt_string(&table, "payload"),
            children: parse_children_with(&table, depth, count, limits, parse_custom)?,
        }),
        "scroll" | "scroll_area" => {
            let style = opt_style(&table);
            let edge_fade = opt_f32(&table, "edge_fade")
                .map(|v| v.clamp(0.0, 200.0))
                .or_else(|| opt_bool(&table, "shadows").then_some(21.0));
            Ok(ViewNode::Scroll {
                height: opt_height(&table).or_else(|| style.height.map(|h| h.clamp(40.0, 10_000.0))),
                edge_fade,
                style,
                children: parse_children_with(&table, depth, count, limits, parse_custom)?,
            })
        }
        "spacer" => Ok(ViewNode::Spacer {
            size: opt_f32(&table, "size").map(|s| s.clamp(0.0, 1_000.0)),
        }),
        "card" | "section" => Ok(ViewNode::Card {
            title: opt_string(&table, "title"),
            subtitle: opt_string(&table, "subtitle"),
            badge: opt_string(&table, "badge"),
            icon: opt_string(&table, "icon"),
            tone: opt_tone(&table),
            style: opt_style(&table),
            children: parse_children_with(&table, depth, count, limits, parse_custom)?,
        }),
        "collapsible" | "disclosure" | "accordion" => Ok(ViewNode::Collapsible {
            id: opt_string(&table, "id").unwrap_or_else(|| "collapsible".into()),
            title: opt_string(&table, "title").unwrap_or_default(),
            badge: opt_string(&table, "badge"),
            open: opt_bool_opt(&table, "open"),
            default_open: opt_bool(&table, "default_open"),
            action: opt_string(&table, "action"),
            children: parse_children_with(&table, depth, count, limits, parse_custom)?,
        }),
        "heading" | "h1" | "h2" | "h3" | "h4" => {
            let default_level = match normalized.as_str() {
                "h1" => 1,
                "h2" => 2,
                "h3" => 3,
                "h4" => 4,
                _ => 2,
            };
            let level = opt_f32(&table, "level")
                .map(|l| (l.round() as u8).clamp(1, 4))
                .unwrap_or(default_level);
            Ok(ViewNode::Heading {
                level,
                text: opt_string(&table, "text").unwrap_or_default(),
            })
        }
        "text" | "p" | "paragraph" | "muted" => {
            let tone = if normalized == "muted" {
                Tone::Muted
            } else {
                opt_tone(&table)
            };
            Ok(ViewNode::Text {
                text: opt_string(&table, "text").unwrap_or_default(),
                tone,
                bold: opt_bool(&table, "bold"),
                italic: opt_bool(&table, "italic"),
                mono: opt_bool(&table, "mono"),
            })
        }
        "icon" => Ok(ViewNode::Icon {
            name: opt_string(&table, "name").unwrap_or_default(),
            tone: opt_tone(&table),
            size: opt_icon_size(&table),
        }),
        "badge" | "pill" | "tag" => Ok(ViewNode::Badge {
            text: opt_string(&table, "text").unwrap_or_default(),
            tone: opt_tone(&table),
        }),
        "stat" | "metric" | "kpi" => Ok(ViewNode::Stat {
            label: opt_string(&table, "label").unwrap_or_default(),
            value: opt_string(&table, "value").unwrap_or_default(),
            detail: opt_string(&table, "detail"),
            tone: opt_tone(&table),
        }),
        "progress" => Ok(ViewNode::Progress {
            value: opt_f32(&table, "value").unwrap_or(0.0).max(0.0),
            max: opt_f32(&table, "max").unwrap_or(100.0).max(0.0001),
            label: opt_string(&table, "label"),
            tone: opt_tone(&table),
        }),
        "kv" | "key_value" | "fields" => {
            let mut items = Vec::new();
            if let Ok(Value::Table(list)) = table.raw_get::<Value>("items") {
                for entry in list.sequence_values::<Table>() {
                    bump_count(count, limits)?;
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
            Ok(ViewNode::KeyValue { items })
        }
        "table" => {
            let mut headers = Vec::new();
            if let Ok(Value::Table(list)) = table.raw_get::<Value>("headers") {
                for h in list.sequence_values::<Value>() {
                    bump_count(count, limits)?;
                    if let Value::String(s) = h? {
                        headers.push(s.to_str()?.to_owned());
                    }
                }
            }
            let mut rows = Vec::new();
            if let Ok(Value::Table(list)) = table.raw_get::<Value>("rows") {
                for r in list.sequence_values::<Table>() {
                    bump_count(count, limits)?;
                    let mut cells = Vec::new();
                    for cell in r?.sequence_values::<Value>() {
                        bump_count(count, limits)?;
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
            Ok(ViewNode::Table { headers, rows })
        }
        "bar_chart" | "bars" | "chart" => {
            let mut items = Vec::new();
            if let Ok(Value::Table(list)) = table.raw_get::<Value>("items") {
                for entry in list.sequence_values::<Table>() {
                    bump_count(count, limits)?;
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
            Ok(ViewNode::BarChart { items })
        }
        "callout" | "alert" | "banner" => Ok(ViewNode::Callout {
            title: opt_string(&table, "title"),
            text: opt_string(&table, "text").unwrap_or_default(),
            icon: opt_string(&table, "icon"),
            tone: opt_tone(&table),
        }),
        "code" => Ok(ViewNode::Code {
            language: opt_string(&table, "language").or_else(|| opt_string(&table, "lang")),
            text: opt_string(&table, "text")
                .or_else(|| opt_string(&table, "code"))
                .unwrap_or_default(),
        }),
        "divider" | "hr" | "separator" => Ok(ViewNode::Divider),
        "empty" | "empty_state" => Ok(ViewNode::Empty {
            title: opt_string(&table, "title").unwrap_or_default(),
            detail: opt_string(&table, "detail"),
            icon: opt_string(&table, "icon"),
        }),
        "button" | "btn" => Ok(ViewNode::Button {
            label: opt_string(&table, "label")
                .or_else(|| opt_string(&table, "text"))
                .unwrap_or_else(|| "Action".into()),
            action: opt_string(&table, "action").unwrap_or_default(),
            payload: opt_string(&table, "payload"),
            icon: opt_string(&table, "icon"),
            tone: opt_tone(&table),
            subtle: opt_bool(&table, "subtle"),
            disabled: opt_bool(&table, "disabled"),
            tooltip: opt_string(&table, "tooltip").or_else(|| opt_style(&table).tooltip),
        }),
        "icon_button" | "icon_btn" => Ok(ViewNode::IconButton {
            icon: opt_string(&table, "icon").unwrap_or_default(),
            action: opt_string(&table, "action").unwrap_or_default(),
            payload: opt_string(&table, "payload"),
            tooltip: opt_string(&table, "tooltip").or_else(|| opt_style(&table).tooltip),
            disabled: opt_bool(&table, "disabled"),
        }),
        "input" | "text_input" | "search" => Ok(ViewNode::TextInput {
            id: opt_string(&table, "id").unwrap_or_else(|| "input".into()),
            label: opt_string(&table, "label"),
            placeholder: opt_string(&table, "placeholder"),
            value: opt_string(&table, "value").unwrap_or_default(),
            action: opt_string(&table, "action").unwrap_or_default(),
        }),
        "toggle" | "switch" => Ok(ViewNode::Toggle {
            label: opt_string(&table, "label").unwrap_or_default(),
            checked: opt_bool(&table, "checked"),
            action: opt_string(&table, "action").unwrap_or_default(),
        }),
        "checkbox" | "check" => Ok(ViewNode::Checkbox {
            label: opt_string(&table, "label").unwrap_or_default(),
            checked: opt_bool(&table, "checked"),
            action: opt_string(&table, "action").unwrap_or_default(),
        }),
        "slider" | "range" => {
            let min = opt_f32(&table, "min").unwrap_or(0.0);
            let max = opt_f32(&table, "max").unwrap_or(100.0).max(min + 0.0001);
            let step = opt_f32(&table, "step").unwrap_or(1.0).max(0.0001);
            Ok(ViewNode::Slider {
                id: opt_string(&table, "id").unwrap_or_else(|| "slider".into()),
                label: opt_string(&table, "label"),
                value: opt_f32(&table, "value").unwrap_or(min).clamp(min, max),
                min,
                max,
                step,
                action: opt_string(&table, "action").unwrap_or_default(),
            })
        }
        "select" | "dropdown" | "choice" => {
            let mut options = Vec::new();
            if let Ok(Value::Table(list)) = table.raw_get::<Value>("options") {
                for entry in list.sequence_values::<Value>() {
                    bump_count(count, limits)?;
                    match entry? {
                        Value::String(s) => {
                            let val = s.to_str()?.to_owned();
                            options.push(SelectOption {
                                id: val.clone(),
                                label: val,
                            });
                        }
                        Value::Table(opt) => {
                            let id = opt_string(&opt, "id")
                                .or_else(|| opt_string(&opt, "value"))
                                .unwrap_or_default();
                            let label = opt_string(&opt, "label").unwrap_or_else(|| id.clone());
                            options.push(SelectOption { id, label });
                        }
                        _ => {}
                    }
                }
            }
            Ok(ViewNode::Select {
                id: opt_string(&table, "id").unwrap_or_else(|| "select".into()),
                label: opt_string(&table, "label"),
                selected: opt_string(&table, "selected")
                    .or_else(|| opt_string(&table, "value"))
                    .unwrap_or_default(),
                options,
                action: opt_string(&table, "action").unwrap_or_default(),
            })
        }
        "tabs" => {
            let mut items = Vec::new();
            if let Ok(Value::Table(list)) = table.raw_get::<Value>("items") {
                for entry in list.sequence_values::<Table>() {
                    bump_count(count, limits)?;
                    let item = entry?;
                    let id = opt_string(&item, "id").unwrap_or_default();
                    let label = opt_string(&item, "label").unwrap_or_else(|| id.clone());
                    items.push(TabItem { id, label });
                }
            }
            Ok(ViewNode::Tabs {
                active: opt_string(&table, "active").unwrap_or_default(),
                items,
                action: opt_string(&table, "action").unwrap_or_default(),
            })
        }
        "timeline" => {
            let mut items = Vec::new();
            if let Ok(Value::Table(list)) = table.raw_get::<Value>("items") {
                for entry in list.sequence_values::<Table>() {
                    bump_count(count, limits)?;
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
            Ok(ViewNode::Timeline { items })
        }
        "countdown" => Ok(ViewNode::Countdown {
            seconds: opt_f64(&table, "seconds")
                .map(|n| n.round().clamp(i64::MIN as f64, i64::MAX as f64) as i64)
                .unwrap_or(0),
            duration: opt_f64(&table, "duration")
                .map(|n| n.round().clamp(1.0, u32::MAX as f64) as u32)
                .unwrap_or(1),
            label: opt_string(&table, "label").unwrap_or_default(),
            running: opt_bool(&table, "running"),
        }),
        other => Ok(ViewNode::Custom(parse_custom(other, &table, depth, count)?)),
    }
}

/// Copies option keys into a node table using `raw_set`, refusing to overwrite `"type"`.
pub fn merge_opts(node: &Table, opts: Option<Table>) -> mlua::Result<()> {
    if let Some(opts) = opts {
        for pair in opts.pairs::<Value, Value>() {
            let (k, v) = pair?;
            if matches!(&k, Value::String(s) if s.to_str().ok().as_deref() == Some("type")) {
                continue;
            }
            node.raw_set(k, v)?;
        }
    }
    Ok(())
}

/// Creates a node table with protected `"type"`, optional merged opts, and the fluent chainable
/// metatable attached.
pub fn make_node_table(lua: &Lua, kind: &str, opts: Option<Table>) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.raw_set("type", kind)?;
    merge_opts(&t, opts)?;
    attach_node_meta(lua, &t)?;
    Ok(t)
}

fn ensure_node_meta(lua: &Lua) -> mlua::Result<Table> {
    if let Ok(meta) = lua.named_registry_value::<Table>(NODE_META_KEY) {
        return Ok(meta);
    }
    let methods = lua.create_table()?;

    let setter = |name: &'static str, key: &'static str, in_style: bool| -> mlua::Result<Function> {
        let _ = name;
        lua.create_function(move |lua, (this, val): (Table, Value)| {
            if in_style {
                let style = match this.raw_get::<Value>("style")? {
                    Value::Table(existing) => existing,
                    _ => {
                        let s = lua.create_table()?;
                        this.raw_set("style", s.clone())?;
                        s
                    }
                };
                style.raw_set(key, val)?;
            } else {
                this.raw_set(key, val)?;
            }
            Ok(this)
        })
    };

    methods.raw_set("gap", setter("gap", "gap", true)?)?;
    methods.raw_set("pad", setter("pad", "padding", true)?)?;
    methods.raw_set("padding", setter("padding", "padding", true)?)?;
    methods.raw_set("px", setter("px", "px", true)?)?;
    methods.raw_set("py", setter("py", "py", true)?)?;
    methods.raw_set("width", setter("width", "width", true)?)?;
    methods.raw_set("height", setter("height", "height", true)?)?;
    methods.raw_set("min_width", setter("min_width", "min_width", true)?)?;
    methods.raw_set("max_width", setter("max_width", "max_width", true)?)?;
    methods.raw_set("flex", setter("flex", "flex", true)?)?;
    methods.raw_set("align", setter("align", "align", true)?)?;
    methods.raw_set("justify", setter("justify", "justify", true)?)?;
    methods.raw_set("surface", setter("surface", "surface", true)?)?;
    methods.raw_set("border", setter("border", "border", true)?)?;
    methods.raw_set("edge_fade", setter("edge_fade", "edge_fade", false)?)?;
    methods.raw_set("tone", setter("tone", "tone", false)?)?;
    methods.raw_set("tooltip", setter("tooltip", "tooltip", true)?)?;
    methods.raw_set("id", setter("id", "id", false)?)?;
    methods.raw_set("disabled", setter("disabled", "disabled", false)?)?;

    methods.raw_set(
        "style",
        lua.create_function(|lua, (this, opts): (Table, Option<Table>)| {
            if let Some(opts) = opts {
                let style = match this.raw_get::<Value>("style")? {
                    Value::Table(existing) => existing,
                    _ => {
                        let s = lua.create_table()?;
                        this.raw_set("style", s.clone())?;
                        s
                    }
                };
                for pair in opts.pairs::<Value, Value>() {
                    let (k, v) = pair?;
                    style.raw_set(k, v)?;
                }
            }
            Ok(this)
        })?,
    )?;

    let meta = lua.create_table()?;
    meta.raw_set("__index", methods)?;
    lua.set_named_registry_value(NODE_META_KEY, meta.clone())?;
    Ok(meta)
}

/// Attaches the shared fluent chainable metatable to a Lua/Luau UI node table.
pub fn attach_node_meta(lua: &Lua, table: &Table) -> mlua::Result<()> {
    let meta = ensure_node_meta(lua)?;
    table.set_metatable(Some(meta))?;
    Ok(())
}

/// Helper to register a host-specific builder function onto a `ui` module table.
pub fn attach_builder(lua: &Lua, ui: &Table, name: &str, func: Function) -> mlua::Result<()> {
    let _ = lua;
    ui.raw_set(name, func)?;
    Ok(())
}

type CustomBuilderHook = Box<dyn Fn(&Lua, &Table) -> mlua::Result<()>>;

/// Builder for creating a `ui` Lua/Luau module table with optional host custom builders.
#[derive(Default)]
pub struct UiModuleBuilder {
    hooks: Vec<CustomBuilderHook>,
}

impl UiModuleBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_hook(
        mut self,
        hook: impl Fn(&Lua, &Table) -> mlua::Result<()> + 'static,
    ) -> Self {
        self.hooks.push(Box::new(hook));
        self
    }

    pub fn build(self, lua: &Lua) -> mlua::Result<Table> {
        let ui = register_ui_module(lua)?;
        for hook in self.hooks {
            hook(lua, &ui)?;
        }
        Ok(ui)
    }
}

/// Registers ergonomic `ui.*` declarative builders (plus fluent chainable methods) in Lua or Luau.
pub fn register_ui_module(lua: &Lua) -> mlua::Result<Table> {
    let ui = lua.create_table()?;

    ui.raw_set(
        "column",
        lua.create_function(|lua, (children, opts): (Table, Option<Table>)| {
            let t = make_node_table(lua, "column", None)?;
            t.raw_set("children", children)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "row",
        lua.create_function(|lua, (children, opts): (Table, Option<Table>)| {
            let t = make_node_table(lua, "row", None)?;
            t.raw_set("children", children)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "grid",
        lua.create_function(|lua, (columns, children, opts): (u8, Table, Option<Table>)| {
            let t = make_node_table(lua, "grid", None)?;
            t.raw_set("columns", columns)?;
            t.raw_set("children", children)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "box",
        lua.create_function(|lua, (first, second): (Option<Table>, Option<Table>)| {
            let t = make_node_table(lua, "box", None)?;
            let first_is_children = first
                .as_ref()
                .is_some_and(|tbl| tbl.raw_len() > 0 && !matches!(tbl.raw_get::<Value>("action"), Ok(Value::String(_))));
            if first_is_children {
                if let Some(children) = first {
                    t.raw_set("children", children)?;
                }
                merge_opts(&t, second)?;
            } else {
                merge_opts(&t, first)?;
                if let Some(children) = second {
                    t.raw_set("children", children)?;
                }
            }
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "scroll",
        lua.create_function(|lua, (children, opts): (Table, Option<Table>)| {
            let t = make_node_table(lua, "scroll", None)?;
            t.raw_set("children", children)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "spacer",
        lua.create_function(|lua, size: Option<f64>| {
            let t = make_node_table(lua, "spacer", None)?;
            if let Some(s) = size {
                t.raw_set("size", s)?;
            }
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "card",
        lua.create_function(|lua, (first, second): (Option<Table>, Option<Table>)| {
            let t = make_node_table(lua, "card", None)?;
            let first_is_children = first.as_ref().is_some_and(|tbl| {
                let has_card_opt = ["title", "subtitle", "badge", "icon", "tone", "children"]
                    .iter()
                    .any(|k| !matches!(tbl.raw_get::<Value>(*k), Ok(Value::Nil) | Err(_)));
                !has_card_opt && tbl.raw_len() > 0
            });
            if first_is_children {
                if let Some(children) = first {
                    t.raw_set("children", children)?;
                }
                merge_opts(&t, second)?;
            } else {
                merge_opts(&t, first)?;
                if let Some(children) = second {
                    t.raw_set("children", children)?;
                }
            }
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "collapsible",
        lua.create_function(
            |lua, (id, title, children, opts): (String, String, Table, Option<Table>)| {
                let t = make_node_table(lua, "collapsible", None)?;
                t.raw_set("id", id)?;
                t.raw_set("title", title)?;
                t.raw_set("children", children)?;
                merge_opts(&t, opts)?;
                Ok(t)
            },
        )?,
    )?;

    ui.raw_set(
        "heading",
        lua.create_function(|lua, (level, text): (u8, String)| {
            let t = make_node_table(lua, "heading", None)?;
            t.raw_set("level", level)?;
            t.raw_set("text", text)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "text",
        lua.create_function(|lua, (text, opts): (String, Option<Table>)| {
            let t = make_node_table(lua, "text", None)?;
            t.raw_set("text", text)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "muted",
        lua.create_function(|lua, text: String| {
            let t = make_node_table(lua, "muted", None)?;
            t.raw_set("text", text)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "icon",
        lua.create_function(|lua, (name, opts): (String, Option<Table>)| {
            let t = make_node_table(lua, "icon", None)?;
            t.raw_set("name", name)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "badge",
        lua.create_function(|lua, (text, tone): (String, Option<String>)| {
            let t = make_node_table(lua, "badge", None)?;
            t.raw_set("text", text)?;
            if let Some(tone) = tone {
                t.raw_set("tone", tone)?;
            }
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "stat",
        lua.create_function(|lua, (label, value, opts): (String, Value, Option<Table>)| {
            let t = make_node_table(lua, "stat", None)?;
            t.raw_set("label", label)?;
            t.raw_set("value", value)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "progress",
        lua.create_function(|lua, (value, max, opts): (f64, f64, Option<Table>)| {
            let t = make_node_table(lua, "progress", None)?;
            t.raw_set("value", value)?;
            t.raw_set("max", max)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "kv",
        lua.create_function(|lua, items: Table| {
            let t = make_node_table(lua, "kv", None)?;
            t.raw_set("items", items)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "table",
        lua.create_function(|lua, (headers, rows): (Table, Table)| {
            let t = make_node_table(lua, "table", None)?;
            t.raw_set("headers", headers)?;
            t.raw_set("rows", rows)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "bar_chart",
        lua.create_function(|lua, items: Table| {
            let t = make_node_table(lua, "bar_chart", None)?;
            t.raw_set("items", items)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "callout",
        lua.create_function(|lua, (text, opts): (String, Option<Table>)| {
            let t = make_node_table(lua, "callout", None)?;
            t.raw_set("text", text)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "code",
        lua.create_function(|lua, (text, language): (String, Option<String>)| {
            let t = make_node_table(lua, "code", None)?;
            t.raw_set("text", text)?;
            if let Some(language) = language {
                t.raw_set("language", language)?;
            }
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "divider",
        lua.create_function(|lua, ()| make_node_table(lua, "divider", None))?,
    )?;

    ui.raw_set(
        "empty",
        lua.create_function(|lua, (title, opts): (String, Option<Table>)| {
            let t = make_node_table(lua, "empty", None)?;
            t.raw_set("title", title)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "button",
        lua.create_function(|lua, (label, action, opts): (String, String, Option<Table>)| {
            let t = make_node_table(lua, "button", None)?;
            t.raw_set("label", label)?;
            t.raw_set("action", action)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "icon_button",
        lua.create_function(|lua, (icon, action, opts): (String, String, Option<Table>)| {
            let t = make_node_table(lua, "icon_button", None)?;
            t.raw_set("icon", icon)?;
            t.raw_set("action", action)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "input",
        lua.create_function(
            |lua, (id, value, action, opts): (String, String, String, Option<Table>)| {
                let t = make_node_table(lua, "input", None)?;
                t.raw_set("id", id)?;
                t.raw_set("value", value)?;
                t.raw_set("action", action)?;
                merge_opts(&t, opts)?;
                Ok(t)
            },
        )?,
    )?;

    ui.raw_set(
        "toggle",
        lua.create_function(|lua, (label, checked, action): (String, bool, String)| {
            let t = make_node_table(lua, "toggle", None)?;
            t.raw_set("label", label)?;
            t.raw_set("checked", checked)?;
            t.raw_set("action", action)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "checkbox",
        lua.create_function(|lua, (label, checked, action): (String, bool, String)| {
            let t = make_node_table(lua, "checkbox", None)?;
            t.raw_set("label", label)?;
            t.raw_set("checked", checked)?;
            t.raw_set("action", action)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "slider",
        lua.create_function(|lua, (id, value, action, opts): (String, f64, String, Option<Table>)| {
            let t = make_node_table(lua, "slider", None)?;
            t.raw_set("id", id)?;
            t.raw_set("value", value)?;
            t.raw_set("action", action)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "select",
        lua.create_function(
            |lua, (id, selected, options, action, opts): (String, String, Table, String, Option<Table>)| {
                let t = make_node_table(lua, "select", None)?;
                t.raw_set("id", id)?;
                t.raw_set("selected", selected)?;
                t.raw_set("options", options)?;
                t.raw_set("action", action)?;
                merge_opts(&t, opts)?;
                Ok(t)
            },
        )?,
    )?;

    ui.raw_set(
        "tabs",
        lua.create_function(|lua, (active, items, action): (String, Table, String)| {
            let t = make_node_table(lua, "tabs", None)?;
            t.raw_set("active", active)?;
            t.raw_set("items", items)?;
            t.raw_set("action", action)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "timeline",
        lua.create_function(|lua, items: Table| {
            let t = make_node_table(lua, "timeline", None)?;
            t.raw_set("items", items)?;
            Ok(t)
        })?,
    )?;

    ui.raw_set(
        "countdown",
        lua.create_function(|lua, opts: Option<Table>| make_node_table(lua, "countdown", opts))?,
    )?;

    ui.raw_set(
        "custom",
        lua.create_function(
            |lua, (kind, props, children): (String, Option<Table>, Option<Table>)| {
                let t = make_node_table(lua, "custom", None)?;
                t.raw_set("kind", kind)?;
                if let Some(p) = props {
                    t.raw_set("props", p)?;
                }
                if let Some(c) = children {
                    t.raw_set("children", c)?;
                }
                Ok(t)
            },
        )?,
    )?;

    ui.raw_set(
        "has_icon",
        lua.create_function(|_, name: String| Ok(parse_icon_name(&name).is_some()))?,
    )?;

    let icons = lua.create_table()?;
    for (idx, name) in known_icon_names().iter().enumerate() {
        icons.raw_set(idx + 1, *name)?;
    }
    ui.raw_set("icons", icons)?;

    let tones = lua.create_table()?;
    for (idx, name) in Tone::ALL.iter().enumerate() {
        tones.raw_set(idx + 1, *name)?;
    }
    ui.raw_set("tones", tones)?;

    Ok(ui)
}

#[cfg(all(test, feature = "lua54"))]
mod tests {
    use super::*;

    fn eval_node(script: &str) -> Result<ViewNode<CustomNode>> {
        let lua = Lua::new();
        let ui = register_ui_module(&lua)?;
        lua.globals().set("ui", ui)?;
        let val: Value = lua.load(script).eval()?;
        parse_view_node(val, ParseLimits::default())
    }

    #[test]
    fn fluent_modifiers_and_raw_get_do_not_collide() {
        let node = eval_node(
            r#"
            return ui.row({
                ui.button("Run", "run"):tooltip("Execute"),
                ui.spacer(),
                ui.badge("Ready", "success"),
            }):gap(12):pad(8):justify("between"):align("center"):surface("card"):border(true)
        "#,
        )
        .unwrap();

        match node {
            ViewNode::Row { style, children, .. } => {
                assert_eq!(style.gap, Some(12.0));
                assert_eq!(style.padding, Some(8.0));
                assert_eq!(style.justify, Some(Justify::Between));
                assert_eq!(style.align, Some(Align::Center));
                assert_eq!(style.surface, Some(SurfaceKind::Card));
                assert!(style.border);
                assert_eq!(children.len(), 3);
                assert!(matches!(
                    &children[0],
                    ViewNode::Button { tooltip: Some(t), .. } if t == "Execute"
                ));
                assert!(matches!(&children[1], ViewNode::Spacer { size: None }));
            }
            other => panic!("expected row, got {other:?}"),
        }

        // Missing option keys must NOT resolve to fluent metatable functions (raw_get).
        let text = eval_node(r#"return ui.text("hello")"#).unwrap();
        assert!(matches!(
            text,
            ViewNode::Text {
                tone: Tone::Neutral,
                ..
            }
        ));
        let box_node = eval_node(r#"return ui.box({ ui.text("inside") }):gap(4)"#).unwrap();
        assert!(matches!(
            box_node,
            ViewNode::Box {
                action: None,
                children,
                ..
            } if children.len() == 1
        ));
    }

    #[test]
    fn extended_controls_custom_nodes_and_limits() {
        let tree = eval_node(
            r#"
            assert(ui.has_icon("sparkles"))
            assert(not ui.has_icon("not-an-icon-xyz"))
            return ui.column({
                ui.slider("vol", 50, "set_vol", { min = 0, max = 100, step = 5, label = "Volume" }),
                ui.checkbox("Mute", false, "set_mute"),
                ui.select("mode", "a", { { id = "a", label = "Alpha" }, "Beta" }, "set_mode", { label = "Mode" }),
                ui.icon_button("settings", "open_settings", { tooltip = "Settings" }),
                ui.collapsible("sec1", "Details", { ui.empty("Nothing yet", { detail = "Try adding an item", icon = "inbox" }) }, { default_open = true }),
                ui.scroll({ ui.text("scrollable") }, { height = 180, edge_fade = 28 }),
                ui.scroll({ ui.text("chained") }):edge_fade(16),
                ui.custom("my_chart", { points = { 1, 2, 3 } }, { ui.muted("fallback") }),
            })
        "#,
        )
        .unwrap();

        let ViewNode::Column { children, .. } = tree else {
            panic!("expected column");
        };
        assert_eq!(children.len(), 8);
        assert!(matches!(&children[0], ViewNode::Slider { value: 50.0, .. }));
        assert!(matches!(&children[1], ViewNode::Checkbox { checked: false, .. }));
        assert!(matches!(&children[2], ViewNode::Select { options, .. } if options.len() == 2));
        assert!(matches!(&children[3], ViewNode::IconButton { tooltip: Some(t), .. } if t == "Settings"));
        assert!(matches!(&children[4], ViewNode::Collapsible { default_open: true, .. }));
        assert!(matches!(&children[5], ViewNode::Scroll { height: Some(180.0), edge_fade: Some(28.0), .. }));
        assert!(matches!(&children[6], ViewNode::Scroll { edge_fade: Some(16.0), .. }));
        assert!(matches!(
            &children[7],
            ViewNode::Custom(CustomNode { kind, children, .. }) if kind == "my_chart" && children.len() == 1
        ));

        // merge_opts protects node type.
        let forged = eval_node(r#"return ui.text("hello", { type = "divider" })"#).unwrap();
        assert!(matches!(forged, ViewNode::Text { .. }));

        // Limits enforced.
        let deep = r#"
            local node = ui.text("leaf")
            for i = 1, 40 do node = ui.column({ node }) end
            return node
        "#;
        assert!(eval_node(deep).is_err());

        let wide = r#"
            local rows = {}
            for i = 1, 2100 do rows[i] = { "cell" } end
            return ui.table({ "Col" }, rows)
        "#;
        assert!(eval_node(wide).is_err());
    }
}
