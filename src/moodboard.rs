use contwr::canvas::dist_to_segment;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::vault::{normalized_join, portable_path, relative_path};

pub const MOODBOARD_FILE: &str = "board.toml";
pub const MOODBOARDS_FOLDER: &str = "Boards";
pub const COLUMN_HEADER_H: f32 = 42.0;
pub const COLUMN_PAD: f32 = 12.0;
pub const COLUMN_GAP: f32 = 10.0;
pub const DEFAULT_COLUMN_W: f32 = 296.0;
const MAX_HISTORY: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoardCamera {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

impl Default for BoardCamera {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            zoom: 1.0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoardColumn {
    pub id: String,
    pub title: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub items: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BoardItemKind {
    #[default]
    Note,
    Asset,
    Doc,
    Board,
    Checklist,
    Swatch,
    Link,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChecklistEntry {
    pub text: String,
    pub checked: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoardItem {
    pub id: String,
    pub kind: BoardItemKind,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub checklist: Vec<ChecklistEntry>,
    #[serde(skip_serializing_if = "is_false")]
    pub locked: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConnectorAnchor {
    Top,
    Bottom,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl ConnectorAnchor {
    pub const ALL: [Self; 8] = [
        Self::Top,
        Self::Bottom,
        Self::Left,
        Self::Right,
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
    ];
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ConnectorEndpoint {
    Attached {
        item: String,
        anchor: ConnectorAnchor,
    },
    Free {
        point: (f32, f32),
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoardConnector {
    pub id: String,
    pub from: ConnectorEndpoint,
    pub to: ConnectorEndpoint,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FreehandStroke {
    pub id: String,
    pub color: String,
    pub width: f32,
    pub points: Vec<(f32, f32)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Moodboard {
    pub version: u32,
    pub title: String,
    pub description: String,
    pub camera: BoardCamera,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<BoardColumn>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<BoardItem>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<BoardConnector>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub strokes: Vec<FreehandStroke>,
}

impl Default for Moodboard {
    fn default() -> Self {
        Self {
            version: 1,
            title: String::new(),
            description: String::new(),
            camera: BoardCamera::default(),
            columns: Vec::new(),
            items: Vec::new(),
            links: Vec::new(),
            strokes: Vec::new(),
        }
    }
}

impl Moodboard {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            version: 1,
            title: title.into(),
            ..Self::default()
        }
    }

    pub fn parse(raw: &str) -> Result<Self> {
        let mut board: Self = toml::from_str(raw).context("Parse moodboard manifest")?;
        if board.version == 0 {
            board.version = 1;
        }
        Ok(board)
    }

    pub fn to_toml(&self) -> Result<String> {
        toml::to_string_pretty(self).context("Serialize moodboard manifest")
    }

    pub fn next_id(&self, prefix: &str) -> String {
        let mut n = 1usize;
        loop {
            let candidate = format!("{prefix}-{n}");
            let taken = self.items.iter().any(|i| i.id == candidate)
                || self.columns.iter().any(|c| c.id == candidate)
                || self.links.iter().any(|l| l.id == candidate)
                || self.strokes.iter().any(|s| s.id == candidate);
            if !taken {
                return candidate;
            }
            n += 1;
        }
    }

    pub fn content_bounds(&self) -> Option<(f32, f32, f32, f32)> {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut expand = |x: f32, y: f32| {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        };
        for item in &self.items {
            expand(item.x, item.y);
            expand(item.x + item.w, item.y + item.h);
        }
        for i in 0..self.columns.len() {
            let (x, y, w, h) = self.column_rect(i);
            expand(x, y);
            expand(x + w, y + h);
        }
        for link in &self.links {
            if let ConnectorEndpoint::Free { point } = link.from {
                expand(point.0, point.1);
            }
            if let ConnectorEndpoint::Free { point } = link.to {
                expand(point.0, point.1);
            }
        }
        for stroke in &self.strokes {
            for &(x, y) in &stroke.points {
                expand(x, y);
            }
        }
        if !min_x.is_finite() {
            return None;
        }
        Some((min_x, min_y, (max_x - min_x).max(40.0), (max_y - min_y).max(40.0)))
    }

    pub fn column_of_item(&self, item_id: &str) -> Option<usize> {
        self.columns
            .iter()
            .position(|col| col.items.iter().any(|id| id == item_id))
    }

    pub fn column_rect(&self, col_idx: usize) -> (f32, f32, f32, f32) {
        let col = &self.columns[col_idx];
        let width = if col.width > 80.0 {
            col.width
        } else {
            DEFAULT_COLUMN_W
        };
        let mut height = COLUMN_HEADER_H + COLUMN_PAD;
        let mut count = 0usize;
        for id in &col.items {
            if let Some(item) = self.items.iter().find(|i| &i.id == id) {
                if count > 0 {
                    height += COLUMN_GAP;
                }
                height += item.h.max(40.0);
                count += 1;
            }
        }
        if count == 0 {
            height = 128.0;
        }
        (col.x, col.y, width, height)
    }

    pub fn layout_column(&mut self, col_id: &str) {
        let Some(col_idx) = self.columns.iter().position(|c| c.id == col_id) else {
            return;
        };
        let existing_ids: std::collections::HashSet<String> =
            self.items.iter().map(|i| i.id.clone()).collect();
        let col_x = self.columns[col_idx].x;
        let col_y = self.columns[col_idx].y;
        let col_w = if self.columns[col_idx].width > 80.0 {
            self.columns[col_idx].width
        } else {
            DEFAULT_COLUMN_W
        };
        self.columns[col_idx].width = col_w;
        self.columns[col_idx]
            .items
            .retain(|id| existing_ids.contains(id));
        let member_ids = self.columns[col_idx].items.clone();
        let inner_w = (col_w - COLUMN_PAD * 2.0).max(160.0);
        let mut y = col_y + COLUMN_HEADER_H;
        for id in member_ids {
            if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
                item.x = col_x + COLUMN_PAD;
                item.y = y;
                item.w = inner_w;
                y += item.h.max(40.0) + COLUMN_GAP;
            }
        }
    }

    #[allow(dead_code)]
    pub fn layout_all_columns(&mut self) {
        let ids: Vec<String> = self.columns.iter().map(|c| c.id.clone()).collect();
        for id in ids {
            self.layout_column(&id);
        }
    }

    pub fn add_column(&mut self, title: impl Into<String>, x: f32, y: f32) -> String {
        let id = self.next_id("col");
        self.columns.push(BoardColumn {
            id: id.clone(),
            title: title.into(),
            x,
            y,
            width: DEFAULT_COLUMN_W,
            items: Vec::new(),
        });
        id
    }

    pub fn attach_item_to_column(
        &mut self,
        item_id: &str,
        col_id: &str,
        insert_index: Option<usize>,
    ) -> bool {
        if !self.items.iter().any(|i| i.id == item_id)
            || !self.columns.iter().any(|c| c.id == col_id)
        {
            return false;
        }
        let mut affected = Vec::new();
        for col in &mut self.columns {
            if let Some(pos) = col.items.iter().position(|id| id == item_id) {
                col.items.remove(pos);
                affected.push(col.id.clone());
            }
        }
        let target = self.columns.iter_mut().find(|c| c.id == col_id).unwrap();
        let at = insert_index.map_or(target.items.len(), |i| i.min(target.items.len()));
        target.items.insert(at, item_id.to_owned());
        affected.push(col_id.to_owned());
        for id in affected {
            self.layout_column(&id);
        }
        true
    }

    pub fn detach_item_from_columns(&mut self, item_id: &str) -> bool {
        let mut affected = Vec::new();
        for col in &mut self.columns {
            if let Some(pos) = col.items.iter().position(|id| id == item_id) {
                col.items.remove(pos);
                affected.push(col.id.clone());
            }
        }
        let changed = !affected.is_empty();
        for id in affected {
            self.layout_column(&id);
        }
        changed
    }

    pub fn column_drop_target(&self, item_id: &str, pt: (f32, f32)) -> Option<(String, usize)> {
        for (idx, col) in self.columns.iter().enumerate() {
            let (cx, cy, cw, ch) = self.column_rect(idx);
            if pt.0 >= cx && pt.0 <= cx + cw && pt.1 >= cy && pt.1 <= cy + ch {
                let mut insert = 0usize;
                for other_id in &col.items {
                    if other_id == item_id {
                        continue;
                    }
                    if let Some(item) = self.items.iter().find(|i| &i.id == other_id) {
                        if pt.1 < item.y + item.h * 0.5 {
                            break;
                        }
                        insert += 1;
                    }
                }
                return Some((col.id.clone(), insert));
            }
        }
        None
    }

    pub fn move_column(&mut self, col_id: &str, dx: f32, dy: f32) -> bool {
        let Some(col) = self.columns.iter_mut().find(|c| c.id == col_id) else {
            return false;
        };
        col.x += dx;
        col.y += dy;
        self.layout_column(col_id);
        true
    }

    pub fn delete_column(&mut self, col_id: &str) -> bool {
        let before = self.columns.len();
        self.columns.retain(|c| c.id != col_id);
        self.columns.len() != before
    }

    pub fn add_item(&mut self, mut item: BoardItem) -> String {
        if item.id.trim().is_empty() {
            item.id = self.next_id("item");
        }
        let id = item.id.clone();
        self.items.push(item);
        id
    }

    pub fn delete_item(&mut self, item_id: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|i| i.id != item_id);
        if self.items.len() == before {
            return false;
        }
        self.detach_item_from_columns(item_id);
        self.links.retain(|link| {
            let from_hit = matches!(&link.from, ConnectorEndpoint::Attached { item, .. } if item == item_id);
            let to_hit = matches!(&link.to, ConnectorEndpoint::Attached { item, .. } if item == item_id);
            !from_hit && !to_hit
        });
        true
    }

    pub fn toggle_checklist_entry(&mut self, item_id: &str, idx: usize) -> bool {
        let Some(item) = self.items.iter_mut().find(|i| i.id == item_id) else {
            return false;
        };
        let Some(entry) = item.checklist.get_mut(idx) else {
            return false;
        };
        entry.checked = !entry.checked;
        true
    }

    pub fn add_checklist_entry(&mut self, item_id: &str, text: String) -> bool {
        let text = text.trim().to_owned();
        if text.is_empty() {
            return false;
        }
        let Some(item) = self.items.iter_mut().find(|i| i.id == item_id) else {
            return false;
        };
        item.checklist.push(ChecklistEntry {
            text,
            checked: false,
        });
        item.h = (item.h.max(120.0)).max(84.0 + item.checklist.len() as f32 * 28.0);
        if let Some(col_idx) = self.column_of_item(item_id) {
            let col_id = self.columns[col_idx].id.clone();
            self.layout_column(&col_id);
        }
        true
    }

    #[allow(dead_code)]
    pub fn remove_checklist_entry(&mut self, item_id: &str, idx: usize) -> bool {
        let Some(item) = self.items.iter_mut().find(|i| i.id == item_id) else {
            return false;
        };
        if idx >= item.checklist.len() {
            return false;
        }
        item.checklist.remove(idx);
        true
    }

    pub fn resolve_endpoint(&self, endpoint: &ConnectorEndpoint) -> Option<(f32, f32)> {
        match endpoint {
            ConnectorEndpoint::Free { point } => Some(*point),
            ConnectorEndpoint::Attached { item, anchor } => {
                let target = self.items.iter().find(|i| &i.id == item)?;
                Some(anchor_point(target, *anchor))
            }
        }
    }

    pub fn connector_points(&self, link: &BoardConnector) -> Option<((f32, f32), (f32, f32))> {
        Some((
            self.resolve_endpoint(&link.from)?,
            self.resolve_endpoint(&link.to)?,
        ))
    }

    pub fn hit_test_connector(&self, pt: (f32, f32), tol: f32) -> Option<String> {
        let mut best: Option<(f32, String)> = None;
        for link in &self.links {
            let Some((a, b)) = self.connector_points(link) else {
                continue;
            };
            let d = dist_to_segment(pt, a, b);
            if d <= tol && best.as_ref().is_none_or(|(bd, _)| d < *bd) {
                best = Some((d, link.id.clone()));
            }
        }
        best.map(|(_, id)| id)
    }

    pub fn hit_test_stroke(&self, pt: (f32, f32), tol: f32) -> Option<String> {
        let mut best: Option<(f32, String)> = None;
        for stroke in &self.strokes {
            let reach = tol + stroke.width * 0.5;
            if stroke.points.len() == 1 {
                let p = stroke.points[0];
                let d = ((pt.0 - p.0).powi(2) + (pt.1 - p.1).powi(2)).sqrt();
                if d <= reach && best.as_ref().is_none_or(|(bd, _)| d < *bd) {
                    best = Some((d, stroke.id.clone()));
                }
                continue;
            }
            for seg in stroke.points.windows(2) {
                let d = dist_to_segment(pt, seg[0], seg[1]);
                if d <= reach && best.as_ref().is_none_or(|(bd, _)| d < *bd) {
                    best = Some((d, stroke.id.clone()));
                }
            }
        }
        best.map(|(_, id)| id)
    }

    pub fn delete_connector(&mut self, id: &str) -> bool {
        let before = self.links.len();
        self.links.retain(|l| l.id != id);
        self.links.len() != before
    }

    pub fn delete_stroke(&mut self, id: &str) -> bool {
        let before = self.strokes.len();
        self.strokes.retain(|s| s.id != id);
        self.strokes.len() != before
    }

    pub fn stroke_bounds(&self, id: &str) -> Option<(f32, f32, f32, f32)> {
        let stroke = self.strokes.iter().find(|s| s.id == id)?;
        let first = *stroke.points.first()?;
        let (mut min_x, mut max_x) = (first.0, first.0);
        let (mut min_y, mut max_y) = (first.1, first.1);
        for &(x, y) in &stroke.points[1..] {
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        Some((min_x, min_y, (max_x - min_x).max(4.0), (max_y - min_y).max(4.0)))
    }

    pub fn referenced_paths(&self, manifest_path: &Path) -> Vec<PathBuf> {
        let Some(base) = manifest_path.parent() else {
            return Vec::new();
        };
        let mut refs = Vec::new();
        for item in &self.items {
            let Some(raw) = item.path.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            if let Some(resolved) = normalized_join(base, Path::new(raw)) {
                refs.push(resolved);
            }
        }
        refs
    }

    /// Rewrites relative `item.path` entries when either the manifest or a referenced file moves.
    /// Returns `true` if any item path changed.
    pub fn rewrite_paths(
        &mut self,
        manifest_from: &Path,
        manifest_to: &Path,
        moves: &BTreeMap<PathBuf, PathBuf>,
    ) -> bool {
        let Some(from_base) = manifest_from.parent() else {
            return false;
        };
        let mut changed = false;
        for item in &mut self.items {
            let Some(raw) = item.path.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let Some(old_target) = normalized_join(from_base, Path::new(raw)) else {
                continue;
            };
            let new_target = moves.get(&old_target).unwrap_or(&old_target);
            if manifest_from == manifest_to && new_target == &old_target {
                continue;
            }
            let rel = relative_path(manifest_to, new_target);
            let next = portable_path(&rel).into_owned();
            if item.path.as_deref() != Some(next.as_str()) {
                item.path = Some(next);
                changed = true;
            }
        }
        changed
    }
}

pub fn anchor_point(item: &BoardItem, anchor: ConnectorAnchor) -> (f32, f32) {
    let left = item.x;
    let right = item.x + item.w;
    let top = item.y;
    let bottom = item.y + item.h;
    let cx = item.x + item.w * 0.5;
    let cy = item.y + item.h * 0.5;
    match anchor {
        ConnectorAnchor::Top => (cx, top),
        ConnectorAnchor::Bottom => (cx, bottom),
        ConnectorAnchor::Left => (left, cy),
        ConnectorAnchor::Right => (right, cy),
        ConnectorAnchor::TopLeft => (left, top),
        ConnectorAnchor::TopRight => (right, top),
        ConnectorAnchor::BottomLeft => (left, bottom),
        ConnectorAnchor::BottomRight => (right, bottom),
    }
}

/// Snaps `point` to the nearest corner or midpoint across `items` within `threshold`.
pub fn snap_endpoint(
    point: (f32, f32),
    items: &[BoardItem],
    threshold: f32,
) -> ConnectorEndpoint {
    let max_dist_sq = threshold.max(0.0) * threshold.max(0.0);
    let mut best: Option<(f32, String, ConnectorAnchor)> = None;
    for item in items {
        for anchor in ConnectorAnchor::ALL {
            let (ax, ay) = anchor_point(item, anchor);
            let dx = point.0 - ax;
            let dy = point.1 - ay;
            let dist_sq = dx * dx + dy * dy;
            if dist_sq <= max_dist_sq && best.as_ref().is_none_or(|(d, _, _)| dist_sq < *d) {
                best = Some((dist_sq, item.id.clone(), anchor));
            }
        }
    }
    match best {
        Some((_, item, anchor)) => ConnectorEndpoint::Attached { item, anchor },
        None => ConnectorEndpoint::Free { point },
    }
}

#[derive(Clone, Debug, Default)]
pub struct BoardHistory {
    head: Option<Moodboard>,
    undo: Vec<Moodboard>,
    redo: Vec<Moodboard>,
}

impl BoardHistory {
    pub fn push(&mut self, previous: Moodboard, current: &Moodboard) {
        // A pin, link rewrite or other edit outside this history starts a new sequence.
        if self.head.as_ref() != Some(&previous) {
            self.undo.clear();
        }
        self.head = Some(current.clone());
        if self.undo.len() >= MAX_HISTORY {
            self.undo.remove(0);
        }
        self.undo.push(previous);
        self.redo.clear();
    }

    pub fn undo(&mut self, current: &Moodboard) -> Option<Moodboard> {
        if self.head.as_ref() != Some(current) {
            self.clear();
            return None;
        }
        let prev = self.undo.pop()?;
        self.head = Some(prev.clone());
        self.redo.push(current.clone());
        Some(prev)
    }

    pub fn redo(&mut self, current: &Moodboard) -> Option<Moodboard> {
        if self.head.as_ref() != Some(current) {
            self.clear();
            return None;
        }
        let next = self.redo.pop()?;
        self.head = Some(next.clone());
        self.undo.push(current.clone());
        Some(next)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    fn clear(&mut self) {
        self.head = None;
        self.undo.clear();
        self.redo.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_item(id: &str, x: f32, y: f32, w: f32, h: f32) -> BoardItem {
        BoardItem {
            id: id.into(),
            kind: BoardItemKind::Note,
            x,
            y,
            w,
            h,
            ..Default::default()
        }
    }

    #[test]
    fn toml_round_trip_and_unknown_field_tolerance() {
        let mut board = Moodboard::new("Combat Moodboard");
        board.description = "Feel and silhouette".into();
        board.columns.push(BoardColumn {
            id: "col-1".into(),
            title: "References".into(),
            x: 10.0,
            y: 20.0,
            width: 300.0,
            items: vec!["item-1".into()],
        });
        board.items.push(BoardItem {
            id: "item-1".into(),
            kind: BoardItemKind::Asset,
            x: 10.0,
            y: 60.0,
            w: 240.0,
            h: 160.0,
            path: Some("../../Assets/forest.png".into()),
            ..Default::default()
        });
        board.links.push(BoardConnector {
            id: "lnk-1".into(),
            from: ConnectorEndpoint::Attached {
                item: "item-1".into(),
                anchor: ConnectorAnchor::Right,
            },
            to: ConnectorEndpoint::Free {
                point: (420.0, 140.0),
            },
            label: Some("inspires".into()),
            color: None,
        });
        board.strokes.push(FreehandStroke {
            id: "str-1".into(),
            color: "#e06c75".into(),
            width: 2.5,
            points: vec![(0.0, 0.0), (12.0, 18.0)],
        });

        let raw = board.to_toml().unwrap();
        let parsed = Moodboard::parse(&raw).unwrap();
        assert_eq!(parsed, board);

        let with_unknown = format!("{raw}\nfuture_sync_rev = 42\n");
        let parsed_unknown = Moodboard::parse(&with_unknown).unwrap();
        assert_eq!(parsed_unknown, board);
    }

    #[test]
    fn magnetic_snap_hits_corners_midpoints_and_falls_back_free() {
        let items = vec![sample_item("a", 100.0, 100.0, 200.0, 100.0)];
        assert_eq!(
            snap_endpoint((296.0, 152.0), &items, 12.0),
            ConnectorEndpoint::Attached {
                item: "a".into(),
                anchor: ConnectorAnchor::Right,
            }
        );
        assert_eq!(
            snap_endpoint((103.0, 98.0), &items, 10.0),
            ConnectorEndpoint::Attached {
                item: "a".into(),
                anchor: ConnectorAnchor::TopLeft,
            }
        );
        assert_eq!(
            snap_endpoint((500.0, 500.0), &items, 12.0),
            ConnectorEndpoint::Free {
                point: (500.0, 500.0)
            }
        );
    }

    #[test]
    fn references_and_path_rewriting_handle_moves_and_traversal() {
        let mut board = Moodboard::new("Art");
        board.items.push(BoardItem {
            id: "ok".into(),
            kind: BoardItemKind::Asset,
            path: Some("../../Assets/hero.png".into()),
            ..Default::default()
        });
        board.items.push(BoardItem {
            id: "escape".into(),
            kind: BoardItemKind::Asset,
            path: Some("../../../../etc/passwd".into()),
            ..Default::default()
        });

        let manifest = Path::new("Boards/Art/board.toml");
        assert_eq!(
            board.referenced_paths(manifest),
            vec![PathBuf::from("Assets/hero.png")]
        );

        let moves = BTreeMap::from([(
            PathBuf::from("Assets/hero.png"),
            PathBuf::from("Assets/Characters/hero.png"),
        )]);
        assert!(board.rewrite_paths(manifest, manifest, &moves));
        assert_eq!(
            board.items[0].path.as_deref(),
            Some("../../Assets/Characters/hero.png")
        );
        assert_eq!(
            board.items[1].path.as_deref(),
            Some("../../../../etc/passwd")
        );
        assert!(!board.rewrite_paths(manifest, manifest, &moves));
    }

    #[test]
    fn columns_auto_stack_move_detach_delete_and_drop_target() {
        let mut board = Moodboard::new("Layout");
        assert!(board.content_bounds().is_none());
        let col = board.add_column("Refs", 100.0, 50.0);
        let a = board.add_item(sample_item("", 0.0, 0.0, 120.0, 80.0));
        let b = board.add_item(sample_item("", 0.0, 0.0, 120.0, 100.0));

        assert!(board.attach_item_to_column(&a, &col, None));
        assert!(board.attach_item_to_column(&b, &col, None));
        assert_eq!(board.column_of_item(&a), Some(0));
        assert_eq!(board.items[0].x, 100.0 + COLUMN_PAD);
        assert_eq!(board.items[0].y, 50.0 + COLUMN_HEADER_H);
        assert_eq!(board.items[1].y, 50.0 + COLUMN_HEADER_H + 80.0 + COLUMN_GAP);
        assert_eq!(board.items[0].w, DEFAULT_COLUMN_W - COLUMN_PAD * 2.0);

        // Drop target between a and b resolves to index 1.
        assert_eq!(
            board.column_drop_target("new", (140.0, board.items[1].y + 10.0)),
            Some((col.clone(), 1))
        );

        // Moving column drags stacked items cleanly.
        assert!(board.move_column(&col, 50.0, 25.0));
        assert_eq!(board.items[0].x, 150.0 + COLUMN_PAD);
        assert_eq!(board.items[0].y, 75.0 + COLUMN_HEADER_H);

        // Detach preserves item on canvas and re-layouts remaining item.
        assert!(board.detach_item_from_columns(&a));
        assert_eq!(board.items[1].y, 75.0 + COLUMN_HEADER_H);

        // Deleting column preserves remaining items on canvas.
        assert!(board.delete_column(&col));
        assert_eq!(board.items.len(), 2);
        assert!(board.content_bounds().is_some());
    }

    #[test]
    fn connectors_strokes_hit_tests_cleanup_and_history() {
        let mut board = Moodboard::new("Links");
        let a = board.add_item(sample_item("a", 0.0, 0.0, 100.0, 100.0));
        let b = board.add_item(sample_item("b", 200.0, 0.0, 100.0, 100.0));
        board.links.push(BoardConnector {
            id: "l1".into(),
            from: ConnectorEndpoint::Attached {
                item: a.clone(),
                anchor: ConnectorAnchor::Right,
            },
            to: ConnectorEndpoint::Attached {
                item: b.clone(),
                anchor: ConnectorAnchor::Left,
            },
            label: None,
            color: None,
        });
        board.strokes.push(FreehandStroke {
            id: "s1".into(),
            color: "#e06c75".into(),
            width: 3.0,
            points: vec![(0.0, 200.0), (100.0, 200.0)],
        });
        assert_eq!(
            board.connector_points(&board.links[0]),
            Some(((100.0, 50.0), (200.0, 50.0)))
        );
        assert_eq!(board.hit_test_connector((150.0, 54.0), 8.0), Some("l1".into()));
        assert_eq!(board.hit_test_connector((150.0, 90.0), 8.0), None);
        assert_eq!(board.hit_test_stroke((50.0, 202.0), 4.0), Some("s1".into()));
        assert_eq!(board.hit_test_stroke((50.0, 250.0), 4.0), None);

        let mut history = BoardHistory::default();
        let previous = board.clone();
        assert!(board.delete_item(&a));
        history.push(previous, &board);
        assert!(board.links.is_empty());
        let restored = history.undo(&board).unwrap();
        assert_eq!(restored.items.len(), 2);
        assert_eq!(restored.links.len(), 1);
        let redone = history.redo(&restored).unwrap();
        assert_eq!(redone.items.len(), 1);
        assert!(redone.links.is_empty());
        let mut external = redone;
        external.title.push_str(" changed elsewhere");
        assert!(history.undo(&external).is_none());
        assert!(!history.can_undo());
    }
}
