use anyhow::{Result, bail, ensure};
use mlua::{Lua, Table, Value};
use serde::{Deserialize, Serialize};
use stwdiu_ui::canvas::{Topic as CanvasTopic, Viewport as CanvasViewport};
use stwdiu_ui::declarative::ViewNode;
use stwdiu_ui::lua::{
    ParseLimits, attach_builder, bump_count, make_node_table, merge_opts, opt_bool, opt_coord,
    opt_extent, opt_f32, opt_height, opt_string, opt_tone, parse_view_node_with,
    register_ui_module as register_base_ui_module,
};

pub(crate) use stwdiu_ui::theme::Tone as UiTone;

const MAX_WHITEBOARD_SHAPE_POINTS: usize = 2_000;
const MAX_WHITEBOARD_TOTAL_POINTS: usize = 20_000;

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
    pub(crate) fn to_canvas_topic(&self) -> CanvasTopic {
        let mut topic = CanvasTopic::new(self.key.clone(), self.text.clone());
        for child in &self.children {
            topic = topic.child(child.to_canvas_topic());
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
    pub(crate) fn to_canvas_viewport(self) -> CanvasViewport {
        CanvasViewport::new(self.x, self.y, self.zoom.clamp(0.2, 4.0))
    }
}

/// Stwdiu domain-specific plugin UI nodes plugged into `stwdiu_ui::declarative::ViewNode`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum StwdiuNode {
    Link {
        label: String,
        path: String,
        detail: Option<String>,
        beside: bool,
    },
    Markdown {
        source: String,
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
}

impl StwdiuNode {
    pub(crate) fn is_full_bleed(&self) -> bool {
        matches!(
            self,
            Self::Kanban { .. } | Self::Whiteboard { .. } | Self::MindMap { .. }
        )
    }
}

pub(crate) type UiNode = ViewNode<StwdiuNode>;

pub(crate) trait UiNodeExt {
    /// Returns true if this tree contains a full-bleed interactive surface
    /// (Kanban board, infinite Whiteboard, or Mind Map).
    fn has_full_bleed(&self) -> bool;
}

impl UiNodeExt for UiNode {
    fn has_full_bleed(&self) -> bool {
        self.any(&|node| matches!(node, ViewNode::Custom(ext) if ext.is_full_bleed()))
    }
}

pub(crate) fn parse_stwdiu_ui_node(value: Value) -> Result<UiNode> {
    let limits = ParseLimits::default();
    let mut custom = |kind: &str, table: &Table, _depth: usize, count: &mut usize| -> Result<StwdiuNode> {
        parse_stwdiu_node(kind, table, count, limits)
    };
    parse_view_node_with(value, limits, &mut custom)
}

fn parse_stwdiu_node(
    kind: &str,
    table: &Table,
    count: &mut usize,
    limits: ParseLimits,
) -> Result<StwdiuNode> {
    match kind {
        "link" | "doc_link" => Ok(StwdiuNode::Link {
            label: opt_string(table, "label")
                .or_else(|| opt_string(table, "title"))
                .or_else(|| opt_string(table, "path"))
                .unwrap_or_default(),
            path: opt_string(table, "path").unwrap_or_default(),
            detail: opt_string(table, "detail"),
            beside: opt_bool(table, "beside"),
        }),
        "markdown" | "md" => Ok(StwdiuNode::Markdown {
            source: opt_string(table, "source")
                .or_else(|| opt_string(table, "text"))
                .unwrap_or_default(),
        }),
        "kanban" | "board" => {
            let mut columns = Vec::new();
            if let Ok(Value::Table(list)) = table.raw_get::<Value>("columns") {
                for entry in list.sequence_values::<Table>() {
                    bump_count(count, limits)?;
                    let col = entry?;
                    let col_id = opt_string(&col, "id").unwrap_or_default();
                    let col_title = opt_string(&col, "title").unwrap_or_else(|| col_id.clone());
                    let mut cards = Vec::new();
                    if let Ok(Value::Table(card_list)) = col.raw_get::<Value>("cards") {
                        for card_entry in card_list.sequence_values::<Table>() {
                            bump_count(count, limits)?;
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
            Ok(StwdiuNode::Kanban {
                id: opt_string(table, "id").unwrap_or_else(|| "kanban".into()),
                columns,
                on_change: opt_string(table, "on_change").unwrap_or_default(),
                height: opt_height(table),
            })
        }
        "whiteboard" | "canvas" => {
            let mut board = WhiteboardBoardSpec::default();
            let board_tbl = match table.raw_get::<Value>("board") {
                Ok(Value::Table(t)) => Some(t),
                _ => None,
            };
            let src = board_tbl.as_ref().unwrap_or(table);
            let mut total_points = 0usize;
            if let Ok(Value::Table(shapes)) = src.raw_get::<Value>("shapes") {
                for entry in shapes.sequence_values::<Table>() {
                    bump_count(count, limits)?;
                    let s = entry?;
                    let key = opt_string(&s, "key")
                        .or_else(|| opt_string(&s, "id"))
                        .unwrap_or_default();
                    if key.is_empty() {
                        continue;
                    }
                    let mut points = Vec::new();
                    if let Ok(Value::Table(pts)) = s.raw_get::<Value>("points") {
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
                                let raw_x = pair.raw_get::<f64>(1).unwrap_or(0.0);
                                let raw_y = pair.raw_get::<f64>(2).unwrap_or(0.0);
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
            if let Ok(Value::Table(links)) = src.raw_get::<Value>("links") {
                for entry in links.sequence_values::<Table>() {
                    bump_count(count, limits)?;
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
            Ok(StwdiuNode::Whiteboard {
                id: opt_string(table, "id").unwrap_or_else(|| "whiteboard".into()),
                board,
                on_change: opt_string(table, "on_change"),
                height: opt_height(table),
            })
        }
        "mindmap" | "mind_map" => {
            let root = if let Ok(Value::Table(root_tbl)) = table.raw_get::<Value>("root") {
                parse_mindmap_topic(&root_tbl, 0, count, limits)?
            } else {
                MindMapTopicSpec {
                    key: "root".into(),
                    text: "Central Idea".into(),
                    children: Vec::new(),
                }
            };
            let viewport = if let Ok(Value::Table(vp)) = table.raw_get::<Value>("viewport") {
                Some(MindMapViewportSpec {
                    x: opt_coord(&vp, "x", -240.0),
                    y: opt_coord(&vp, "y", -180.0),
                    zoom: opt_f32(&vp, "zoom").unwrap_or(1.0).clamp(0.1, 8.0),
                })
            } else {
                None
            };
            Ok(StwdiuNode::MindMap {
                id: opt_string(table, "id").unwrap_or_else(|| "mindmap".into()),
                root,
                selected: opt_string(table, "selected"),
                viewport,
                on_select: opt_string(table, "on_select"),
                on_add: opt_string(table, "on_add"),
                on_remove: opt_string(table, "on_remove"),
                on_rename: opt_string(table, "on_rename"),
                on_viewport: opt_string(table, "on_viewport"),
                height: opt_height(table),
            })
        }
        other => bail!("Unknown plugin UI node type '{other}'"),
    }
}

fn parse_mindmap_topic(
    table: &Table,
    depth: usize,
    count: &mut usize,
    limits: ParseLimits,
) -> Result<MindMapTopicSpec> {
    ensure!(depth <= 16, "Mind map nesting exceeds limit");
    bump_count(count, limits)?;
    let key = opt_string(table, "key")
        .or_else(|| opt_string(table, "id"))
        .unwrap_or_else(|| format!("topic-{depth}"));
    let text = opt_string(table, "text")
        .or_else(|| opt_string(table, "title"))
        .unwrap_or_else(|| key.clone());
    let mut children = Vec::new();
    if let Ok(Value::Table(list)) = table.raw_get::<Value>("children") {
        for entry in list.sequence_values::<Table>() {
            children.push(parse_mindmap_topic(&entry?, depth + 1, count, limits)?);
        }
    }
    Ok(MindMapTopicSpec {
        key,
        text,
        children,
    })
}

/// Registers `stwdiu-ui`'s standard Lua/Luau builders plus Stwdiu's domain builders (`link`,
/// `markdown`, `kanban`, `whiteboard`, `mindmap`).
pub(crate) fn register_ui_module(lua: &Lua) -> mlua::Result<Table> {
    let ui = register_base_ui_module(lua)?;

    attach_builder(
        lua,
        &ui,
        "link",
        lua.create_function(|lua, (label, path, opts): (String, String, Option<Table>)| {
            let t = make_node_table(lua, "link", None)?;
            t.raw_set("label", label)?;
            t.raw_set("path", path)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    attach_builder(
        lua,
        &ui,
        "markdown",
        lua.create_function(|lua, source: String| {
            let t = make_node_table(lua, "markdown", None)?;
            t.raw_set("source", source)?;
            Ok(t)
        })?,
    )?;

    attach_builder(
        lua,
        &ui,
        "kanban",
        lua.create_function(|lua, (columns, opts): (Table, Option<Table>)| {
            let t = make_node_table(lua, "kanban", None)?;
            t.raw_set("columns", columns)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    attach_builder(
        lua,
        &ui,
        "whiteboard",
        lua.create_function(|lua, (board, opts): (Table, Option<Table>)| {
            let t = make_node_table(lua, "whiteboard", None)?;
            t.raw_set("board", board)?;
            merge_opts(&t, opts)?;
            Ok(t)
        })?,
    )?;

    attach_builder(
        lua,
        &ui,
        "mindmap",
        lua.create_function(|lua, (root, opts): (Table, Option<Table>)| {
            let t = make_node_table(lua, "mindmap", None)?;
            t.raw_set("root", root)?;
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
        parse_stwdiu_ui_node(val)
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
            ViewNode::Custom(StwdiuNode::Whiteboard { board, .. }) => {
                assert_eq!(board.shapes[0].points, vec![(3.0, 4.0)]);
            }
            other => panic!("expected whiteboard, got {other:?}"),
        }

        let forged = r#"return ui.text("hello", { type = "divider" })"#;
        assert!(matches!(eval_node(forged).unwrap(), UiNode::Text { .. }));
    }

    #[test]
    fn card_kanban_and_countdown_accept_ergonomic_signatures() {
        let c1 = eval_node(r#"return ui.card({ title = "A" }, { ui.text("x") })"#).unwrap();
        let c2 = eval_node(r#"return ui.card({ ui.text("x") }, { title = "B" })"#).unwrap();
        let c3 = eval_node(r#"return ui.card(nil, { ui.text("x") })"#).unwrap();
        assert!(matches!(c1, UiNode::Card { title: Some(ref t), ref children, .. } if t == "A" && children.len() == 1));
        assert!(matches!(c2, UiNode::Card { title: Some(ref t), ref children, .. } if t == "B" && children.len() == 1));
        assert!(matches!(c3, UiNode::Card { title: None, ref children, .. } if children.len() == 1));

        let kb = eval_node(r#"return ui.kanban({ { id = "1", title = "Todo", cards = {} } })"#).unwrap();
        assert!(matches!(kb, ViewNode::Custom(StwdiuNode::Kanban { ref on_change, .. }) if on_change.is_empty()));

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

        let deep = r#"
            local node = ui.text("leaf")
            for i = 1, 40 do
                node = ui.column({ node })
            end
            return node
        "#;
        assert!(eval_node(deep).is_err());

        let big_kv = r#"
            local items = {}
            for i = 1, 2100 do items[i] = { key = "k" .. i, value = "v" } end
            return ui.kv(items)
        "#;
        assert!(eval_node(big_kv).is_err());
    }
}
