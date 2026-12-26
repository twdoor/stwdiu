use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::vault::{normalized_join, portable_path, relative_path};

pub const KANBAN_FILE: &str = "kanban.toml";
pub const KANBANS_FOLDER: &str = "Kanban";
pub const KANBAN_CARDS_DIR: &str = "cards";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KanbanColumn {
    pub id: String,
    pub title: String,
    pub wip_limit: usize,
    pub collapsed: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cards: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KanbanLabel {
    pub id: String,
    pub name: String,
    pub color: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KanbanMilestone {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KanbanBoard {
    pub version: u32,
    pub title: String,
    pub description: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<KanbanColumn>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<KanbanLabel>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub milestones: Vec<KanbanMilestone>,
}

impl Default for KanbanBoard {
    fn default() -> Self {
        Self {
            version: 1,
            title: String::new(),
            description: String::new(),
            columns: Vec::new(),
            labels: Vec::new(),
            milestones: Vec::new(),
        }
    }
}

impl KanbanBoard {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            version: 1,
            title: title.into(),
            description: String::new(),
            columns: vec![
                KanbanColumn {
                    id: "backlog".into(),
                    title: "Backlog".into(),
                    ..Default::default()
                },
                KanbanColumn {
                    id: "in-progress".into(),
                    title: "In Progress".into(),
                    ..Default::default()
                },
                KanbanColumn {
                    id: "done".into(),
                    title: "Done".into(),
                    ..Default::default()
                },
            ],
            labels: Vec::new(),
            milestones: Vec::new(),
        }
    }

    pub fn parse(raw: &str) -> Result<Self> {
        let mut board: Self = toml::from_str(raw).context("Parse kanban manifest")?;
        if board.version == 0 {
            board.version = 1;
        }
        Ok(board)
    }

    pub fn to_toml(&self) -> Result<String> {
        toml::to_string_pretty(self).context("Serialize kanban manifest")
    }

    pub fn total_cards(&self) -> usize {
        self.columns.iter().map(|col| col.cards.len()).sum()
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn would_exceed_wip(&self, column_id: &str, adding: usize) -> bool {
        self.columns
            .iter()
            .find(|col| col.id == column_id)
            .is_some_and(|col| col.wip_limit > 0 && col.cards.len() + adding > col.wip_limit)
    }

    pub fn add_column(&mut self, title: &str) -> Result<String> {
        let title = title.trim();
        ensure!(!title.is_empty(), "Enter a column title");
        let base = slugify_card_id(title);
        let mut id = base.clone();
        let mut suffix = 2usize;
        while self.columns.iter().any(|col| col.id == id) {
            id = format!("{base}-{suffix}");
            suffix += 1;
        }
        self.columns.push(KanbanColumn {
            id: id.clone(),
            title: title.to_owned(),
            ..Default::default()
        });
        Ok(id)
    }

    pub fn rename_column(&mut self, column_id: &str, title: &str) -> Result<()> {
        let title = title.trim();
        ensure!(!title.is_empty(), "Enter a column title");
        let col = self
            .columns
            .iter_mut()
            .find(|col| col.id == column_id)
            .with_context(|| format!("Column '{column_id}' does not exist"))?;
        col.title = title.to_owned();
        Ok(())
    }

    pub fn reorder_column(&mut self, column_id: &str, to_index: usize) -> Result<()> {
        let from = self
            .columns
            .iter()
            .position(|col| col.id == column_id)
            .with_context(|| format!("Column '{column_id}' does not exist"))?;
        let col = self.columns.remove(from);
        let dest = to_index.min(self.columns.len());
        self.columns.insert(dest, col);
        Ok(())
    }

    pub fn set_column_wip(&mut self, column_id: &str, wip_limit: usize) -> Result<()> {
        let col = self
            .columns
            .iter_mut()
            .find(|col| col.id == column_id)
            .with_context(|| format!("Column '{column_id}' does not exist"))?;
        col.wip_limit = wip_limit;
        Ok(())
    }

    pub fn toggle_column_collapsed(&mut self, column_id: &str) -> Result<bool> {
        let col = self
            .columns
            .iter_mut()
            .find(|col| col.id == column_id)
            .with_context(|| format!("Column '{column_id}' does not exist"))?;
        col.collapsed = !col.collapsed;
        Ok(col.collapsed)
    }

    pub fn delete_column(
        &mut self,
        column_id: &str,
        move_cards_to: Option<&str>,
    ) -> Result<Vec<String>> {
        let from = self
            .columns
            .iter()
            .position(|col| col.id == column_id)
            .with_context(|| format!("Column '{column_id}' does not exist"))?;
        if let Some(dest) = move_cards_to {
            ensure!(dest != column_id, "Choose a different destination column");
            ensure!(
                self.columns.iter().any(|col| col.id == dest),
                "Column '{dest}' does not exist"
            );
            let moved = self.columns.remove(from).cards;
            if let Some(target) = self.columns.iter_mut().find(|col| col.id == dest) {
                for id in &moved {
                    if !target.cards.contains(id) {
                        target.cards.push(id.clone());
                    }
                }
            }
            Ok(moved)
        } else {
            ensure!(
                self.columns[from].cards.is_empty(),
                "Move or delete cards before deleting this column"
            );
            self.columns.remove(from);
            Ok(Vec::new())
        }
    }

    pub fn upsert_label(&mut self, name: &str, color: &str) -> Result<String> {
        let name = name.trim();
        ensure!(!name.is_empty(), "Enter a label name");
        let color = if color.trim().is_empty() {
            "blue"
        } else {
            color.trim()
        };
        if let Some(existing) = self
            .labels
            .iter_mut()
            .find(|label| label.name.eq_ignore_ascii_case(name))
        {
            existing.color = color.to_owned();
            return Ok(existing.id.clone());
        }
        let base = slugify_card_id(name);
        let mut id = base.clone();
        let mut suffix = 2usize;
        while self.labels.iter().any(|label| label.id == id) {
            id = format!("{base}-{suffix}");
            suffix += 1;
        }
        self.labels.push(KanbanLabel {
            id: id.clone(),
            name: name.to_owned(),
            color: color.to_owned(),
        });
        Ok(id)
    }

    pub fn remove_label(&mut self, id: &str) {
        self.labels.retain(|label| label.id != id);
    }

    pub fn upsert_milestone(&mut self, name: &str, due: Option<String>) -> Result<String> {
        let name = name.trim();
        ensure!(!name.is_empty(), "Enter a milestone name");
        let due = due.map(|d| d.trim().to_owned()).filter(|d| !d.is_empty());
        if let Some(existing) = self
            .milestones
            .iter_mut()
            .find(|m| m.name.eq_ignore_ascii_case(name))
        {
            existing.due = due;
            return Ok(existing.id.clone());
        }
        let base = slugify_card_id(name);
        let mut id = base.clone();
        let mut suffix = 2usize;
        while self.milestones.iter().any(|m| m.id == id) {
            id = format!("{base}-{suffix}");
            suffix += 1;
        }
        self.milestones.push(KanbanMilestone {
            id: id.clone(),
            name: name.to_owned(),
            due,
        });
        Ok(id)
    }

    pub fn remove_milestone(&mut self, id: &str) {
        self.milestones.retain(|m| m.id != id);
    }

    pub fn move_card(
        &mut self,
        card_id: &str,
        to_column: &str,
        index: Option<usize>,
    ) -> Result<()> {
        if !self.columns.iter().any(|col| col.id == to_column) {
            bail!("Column '{to_column}' does not exist");
        }
        for col in &mut self.columns {
            col.cards.retain(|id| id != card_id);
        }
        let target = self
            .columns
            .iter_mut()
            .find(|col| col.id == to_column)
            .unwrap();
        let insert_at = index.map_or(target.cards.len(), |i| i.min(target.cards.len()));
        target.cards.insert(insert_at, card_id.to_owned());
        Ok(())
    }

    pub fn matches_filter(card: &KanbanCard, filter: &CardFilter) -> bool {
        if let Some(priority) = filter.priority
            && card.meta.priority != priority
        {
            return false;
        }
        if let Some(kind) = filter.kind
            && card.meta.kind != kind
        {
            return false;
        }
        if let Some(milestone) = filter.milestone.as_deref()
            && card.meta.milestone.as_deref() != Some(milestone)
        {
            return false;
        }
        if !filter
            .labels
            .iter()
            .all(|label| card.meta.labels.contains(label))
        {
            return false;
        }
        let query = filter.query.trim().to_lowercase();
        query.is_empty()
            || card.meta.title.to_lowercase().contains(&query)
            || card.body.to_lowercase().contains(&query)
            || card.meta.id.to_lowercase().contains(&query)
    }

    pub fn column_cards<'a>(
        &self,
        column_id: &str,
        cards: &'a BTreeMap<String, KanbanCard>,
        filter: &CardFilter,
        sort: CardSort,
    ) -> Vec<&'a KanbanCard> {
        if let Some(only) = filter.column.as_deref()
            && column_id != only
        {
            return Vec::new();
        }
        let Some(col) = self.columns.iter().find(|col| col.id == column_id) else {
            return Vec::new();
        };
        let mut matched: Vec<&'a KanbanCard> = col
            .cards
            .iter()
            .filter_map(|id| cards.get(id))
            .filter(|card| Self::matches_filter(card, filter))
            .collect();
        sort_cards(&mut matched, sort);
        matched
    }

    pub fn filter_cards<'a>(
        &self,
        cards: &'a BTreeMap<String, KanbanCard>,
        filter: &CardFilter,
    ) -> Vec<&'a KanbanCard> {
        let mut matched = Vec::new();
        for col in &self.columns {
            if let Some(only) = filter.column.as_deref()
                && col.id != only
            {
                continue;
            }
            for id in &col.cards {
                let Some(card) = cards.get(id) else { continue };
                if Self::matches_filter(card, filter) {
                    matched.push(card);
                }
            }
        }
        matched
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CardPriority {
    Low,
    #[default]
    Normal,
    High,
    Urgent,
}

impl CardPriority {
    pub const ALL: [Self; 4] = [Self::Urgent, Self::High, Self::Normal, Self::Low];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Normal => "Normal",
            Self::High => "High",
            Self::Urgent => "Urgent",
        }
    }

    pub const fn rank(self) -> u8 {
        match self {
            Self::Urgent => 3,
            Self::High => 2,
            Self::Normal => 1,
            Self::Low => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CardKind {
    #[default]
    Feature,
    Bug,
    Asset,
    Sound,
    Polish,
    Note,
}

impl CardKind {
    pub const ALL: [Self; 6] = [
        Self::Feature,
        Self::Bug,
        Self::Asset,
        Self::Sound,
        Self::Polish,
        Self::Note,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Feature => "Feature",
            Self::Bug => "Bug",
            Self::Asset => "Asset",
            Self::Sound => "Sound",
            Self::Polish => "Polish",
            Self::Note => "Note",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CardSort {
    #[default]
    Manual,
    Priority,
    DueDate,
    Title,
    Kind,
}

impl CardSort {
    pub const ALL: [Self; 5] = [
        Self::Manual,
        Self::Priority,
        Self::DueDate,
        Self::Title,
        Self::Kind,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Manual => "Manual",
            Self::Priority => "Priority",
            Self::DueDate => "Due date",
            Self::Title => "Title",
            Self::Kind => "Type",
        }
    }
}

pub fn sort_cards(cards: &mut [&KanbanCard], sort: CardSort) {
    match sort {
        CardSort::Manual => {}
        CardSort::Priority => cards.sort_by(|a, b| {
            b.meta
                .priority
                .rank()
                .cmp(&a.meta.priority.rank())
                .then_with(|| a.meta.title.to_lowercase().cmp(&b.meta.title.to_lowercase()))
        }),
        CardSort::DueDate => cards.sort_by(|a, b| {
            let da = a.meta.due.as_deref().filter(|d| !d.trim().is_empty());
            let db = b.meta.due.as_deref().filter(|d| !d.trim().is_empty());
            match (da, db) {
                (Some(x), Some(y)) => x
                    .cmp(y)
                    .then_with(|| a.meta.title.to_lowercase().cmp(&b.meta.title.to_lowercase())),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => a.meta.title.to_lowercase().cmp(&b.meta.title.to_lowercase()),
            }
        }),
        CardSort::Title => {
            cards.sort_by_key(|a| a.meta.title.to_lowercase())
        }
        CardSort::Kind => cards.sort_by(|a, b| {
            a.meta
                .kind
                .label()
                .cmp(b.meta.kind.label())
                .then_with(|| a.meta.title.to_lowercase().cmp(&b.meta.title.to_lowercase()))
        }),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KanbanCardMeta {
    pub id: String,
    pub title: String,
    pub column: String,
    pub kind: CardKind,
    pub priority: CardPriority,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub milestone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimate: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_category: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KanbanCard {
    pub meta: KanbanCardMeta,
    pub body: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CardFilter {
    pub query: String,
    pub labels: Vec<String>,
    pub priority: Option<CardPriority>,
    pub milestone: Option<String>,
    pub kind: Option<CardKind>,
    pub column: Option<String>,
}

impl CardFilter {
    pub fn is_empty(&self) -> bool {
        self.query.trim().is_empty()
            && self.labels.is_empty()
            && self.priority.is_none()
            && self.milestone.is_none()
            && self.kind.is_none()
            && self.column.is_none()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardChecklistItem {
    pub index: usize,
    pub checked: bool,
    pub text: String,
}

impl CardChecklistItem {
    pub fn display_text(&self) -> String {
        clean_checklist_label(&self.text)
    }
}

/// Converts raw Markdown/wiki-link checklist text (such as
/// `[[../../../Wikis/Enemies/Frost.md|Frost]]` or `[Spec](../Spec.md)`)
/// into a clean human-readable label for compact checkbox rows.
pub fn clean_checklist_label(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw.trim();
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("[[")
            && let Some(end) = after.find("]]")
        {
            let inner = &after[..end];
            let label = match inner.split_once('|') {
                Some((_, alias)) if !alias.trim().is_empty() => alias.trim(),
                _ => Path::new(inner.trim())
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(inner.trim()),
            };
            out.push_str(label);
            rest = &after[end + 2..];
            continue;
        }
        if let Some(after) = rest.strip_prefix('[')
            && let Some(mid) = after.find("](")
            && let Some(close) = after[mid + 2..].find(')')
        {
            out.push_str(after[..mid].trim());
            rest = &after[mid + 2 + close + 1..];
            continue;
        }
        let ch = rest.chars().next().unwrap();
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    out.trim().to_owned()
}

impl KanbanCard {
    /// Parses a card file with optional leading `+++` TOML frontmatter.
    /// Falls back cleanly to plain Markdown if no valid frontmatter fence is present.
    pub fn parse(raw: &str, fallback_id: &str) -> Result<Self> {
        if let Some((front, body)) = split_toml_frontmatter(raw) {
            let mut meta: KanbanCardMeta =
                toml::from_str(front).context("Parse kanban card frontmatter")?;
            if meta.id.is_empty() {
                meta.id = fallback_id.to_owned();
            }
            if meta.title.is_empty() {
                meta.title = fallback_id.to_owned();
            }
            let body = body.trim_start_matches(['\r', '\n']).to_owned();
            Ok(Self { meta, body })
        } else {
            Ok(Self {
                meta: KanbanCardMeta {
                    id: fallback_id.to_owned(),
                    title: fallback_id.to_owned(),
                    ..Default::default()
                },
                body: raw.to_owned(),
            })
        }
    }

    pub fn to_markdown(&self) -> Result<String> {
        let mut front = toml::to_string_pretty(&self.meta).context("Serialize card frontmatter")?;
        if !front.ends_with('\n') {
            front.push('\n');
        }
        if self.body.is_empty() {
            Ok(format!("+++\n{front}+++\n"))
        } else {
            Ok(format!("+++\n{front}+++\n\n{}", self.body))
        }
    }

    pub fn cover_path(&self, card_path: &Path) -> Option<PathBuf> {
        let cover = self
            .meta
            .cover
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())?;
        normalized_join(card_path.parent()?, Path::new(cover))
    }

    pub fn checklist_items(&self) -> Vec<CardChecklistItem> {
        let mut items = Vec::new();
        let mut fence: Option<(u8, usize)> = None;
        for line in self.body.split('\n') {
            let trimmed = line.trim_end_matches('\r');
            if update_code_fence(trimmed, &mut fence) || fence.is_some() {
                continue;
            }
            if let Some((check_offset, checked, text_start)) = parse_checkbox_line(trimmed) {
                let _ = check_offset;
                items.push(CardChecklistItem {
                    index: items.len(),
                    checked,
                    text: trimmed[text_start..].to_owned(),
                });
            }
        }
        items
    }

    pub fn checklist_progress(&self) -> (usize, usize) {
        let items = self.checklist_items();
        let done = items.iter().filter(|item| item.checked).count();
        (done, items.len())
    }

    pub fn toggle_checklist_item(&mut self, item_index: usize) -> bool {
        let mut seen = 0usize;
        let mut fence: Option<(u8, usize)> = None;
        let mut offset = 0usize;
        let mut target_byte: Option<(usize, u8)> = None;
        for chunk in self.body.split_inclusive('\n') {
            let trimmed = chunk.trim_end_matches(['\r', '\n']);
            if !update_code_fence(trimmed, &mut fence)
                && fence.is_none()
                && let Some((check_offset, checked, _)) = parse_checkbox_line(trimmed)
            {
                if seen == item_index {
                    target_byte = Some((offset + check_offset, if checked { b' ' } else { b'x' }));
                    break;
                }
                seen += 1;
            }
            offset += chunk.len();
        }
        let Some((pos, byte)) = target_byte else {
            return false;
        };
        // SAFETY: replacing an ASCII byte (' ' / 'x' / 'X') with an ASCII byte preserves UTF-8.
        unsafe {
            self.body.as_bytes_mut()[pos] = byte;
        }
        true
    }

    pub fn referenced_paths(&self, card_path: &Path) -> Vec<PathBuf> {
        let Some(base) = card_path.parent() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let Some(cover) = self
            .meta
            .cover
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && let Some(resolved) = normalized_join(base, Path::new(cover))
        {
            out.push(resolved);
        }
        for raw in &self.meta.links {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(resolved) = normalized_join(base, Path::new(trimmed)) {
                out.push(resolved);
            }
        }
        out
    }

    pub fn rewrite_paths(
        &mut self,
        card_from: &Path,
        card_to: &Path,
        moves: &BTreeMap<PathBuf, PathBuf>,
    ) -> bool {
        let Some(from_base) = card_from.parent() else {
            return false;
        };
        let mut changed = false;
        let rewrite_one = |raw: &mut String| -> bool {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return false;
            }
            let Some(old_target) = normalized_join(from_base, Path::new(trimmed)) else {
                return false;
            };
            let new_target = moves.get(&old_target).unwrap_or(&old_target);
            if card_from == card_to && new_target == &old_target {
                return false;
            }
            let next = portable_path(&relative_path(card_to, new_target)).into_owned();
            if *raw != next {
                *raw = next;
                true
            } else {
                false
            }
        };
        if let Some(cover) = self.meta.cover.as_mut()
            && rewrite_one(cover)
        {
            changed = true;
        }
        if let Some(cat) = self.meta.source_category.as_mut()
            && rewrite_one(cat)
        {
            changed = true;
        }
        for link in &mut self.meta.links {
            if rewrite_one(link) {
                changed = true;
            }
        }
        changed
    }

    pub fn source_category_path(&self, card_path: &Path) -> Option<PathBuf> {
        let raw = self
            .meta
            .source_category
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())?;
        normalized_join(card_path.parent()?, Path::new(raw))
    }

    /// Syncs a wiki-category checklist card against the current entries of its category folder.
    /// Preserves existing checkbox states and any manual notes, updates renamed entry labels,
    /// and appends new category entries as unchecked items.
    pub fn sync_wiki_category_entries(
        &mut self,
        card_path: &Path,
        category_folder: &Path,
        entries: &[(PathBuf, String)],
    ) -> bool {
        let Some(card_dir) = card_path.parent() else {
            return false;
        };
        let mut changed = false;
        let expected_cat = portable_path(&relative_path(card_path, category_folder)).into_owned();
        if self.meta.source_category.as_deref() != Some(expected_cat.as_str()) {
            self.meta.source_category = Some(expected_cat);
            changed = true;
        }

        let mut entry_by_path: BTreeMap<PathBuf, (&str, String)> = BTreeMap::new();
        for (path, title) in entries {
            let rel = portable_path(&relative_path(card_path, path)).into_owned();
            entry_by_path.insert(path.clone(), (title.as_str(), rel));
        }

        let mut seen_targets: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
        let mut out_lines: Vec<String> = Vec::new();
        let mut fence: Option<(u8, usize)> = None;
        let had_trailing_newline = self.body.ends_with('\n');
        let had_body = !self.body.is_empty();

        for raw_line in self.body.split('\n') {
            let line = raw_line.trim_end_matches('\r');
            if update_code_fence(line, &mut fence) || fence.is_some() {
                out_lines.push(line.to_owned());
                continue;
            }
            if let Some((_, _, text_start)) = parse_checkbox_line(line)
                && let Some((target_raw, span)) = first_wikilink(&line[text_start..])
                && let Some(resolved) = normalized_join(card_dir, Path::new(target_raw))
            {
                seen_targets.insert(resolved.clone());
                if let Some((title, rel)) = entry_by_path.get(&resolved) {
                    // Only the generated link belongs to the category. Keep task text,
                    // whitespace, checkbox style and any other links on the same line.
                    let mut expected = line.to_owned();
                    expected.replace_range(
                        text_start + span.start..text_start + span.end,
                        &format!("[[{rel}|{title}]]"),
                    );
                    if line != expected {
                        changed = true;
                    }
                    out_lines.push(expected);
                    continue;
                }
            }
            out_lines.push(line.to_owned());
        }

        if had_body && had_trailing_newline && out_lines.last().is_some_and(|l| l.is_empty()) {
            out_lines.pop();
        }
        if !had_body {
            out_lines.clear();
        }

        for (entry_path, entry_title) in entries {
            let rel = portable_path(&relative_path(card_path, entry_path)).into_owned();
            if !self.meta.links.iter().any(|existing| {
                normalized_join(card_dir, Path::new(existing.trim())).as_ref() == Some(entry_path)
            }) {
                self.meta.links.push(rel.clone());
                changed = true;
            }
            if !seen_targets.contains(entry_path) {
                out_lines.push(format!("- [ ] [[{rel}|{entry_title}]]"));
                seen_targets.insert(entry_path.clone());
                changed = true;
            }
        }

        if changed {
            self.body = if out_lines.is_empty() {
                String::new()
            } else {
                format!("{}\n", out_lines.join("\n"))
            };
        }
        changed
    }
}

fn first_wikilink(text: &str) -> Option<(&str, std::ops::Range<usize>)> {
    let start = text.find("[[")?;
    let after = &text[start + 2..];
    let end = after.find("]]")?;
    let inner = &after[..end];
    let target = inner.split_once('|').map_or(inner, |(t, _)| t).trim();
    (!target.is_empty()).then_some((target, start..start + end + 4))
}

fn split_toml_frontmatter(source: &str) -> Option<(&str, &str)> {
    let mut lines = source.split_inclusive('\n');
    let first = lines.next()?;
    let first_trimmed = first
        .trim_end_matches(['\r', '\n'])
        .trim_end_matches([' ', '\t']);
    if first_trimmed != "+++" {
        return None;
    }
    let body_start = first.len();
    let mut offset = body_start;
    for line in lines {
        let trimmed = line
            .trim_end_matches(['\r', '\n'])
            .trim_end_matches([' ', '\t']);
        if trimmed == "+++" {
            let front = &source[body_start..offset];
            let rest = &source[offset + line.len()..];
            return Some((front, rest));
        }
        offset += line.len();
    }
    None
}

fn update_code_fence(trimmed: &str, fence: &mut Option<(u8, usize)>) -> bool {
    let leading_spaces = trimmed.bytes().take_while(|&b| b == b' ').count();
    if leading_spaces > 3 {
        return false;
    }
    let content = &trimmed[leading_spaces..];
    if let Some(&(ch, len)) = fence.as_ref() {
        let run = content.bytes().take_while(|&b| b == ch).count();
        if run >= len && content[run..].trim().is_empty() {
            *fence = None;
            return true;
        }
    } else if let Some(&ch) = content.as_bytes().first().filter(|&&b| b == b'`' || b == b'~') {
        let run = content.bytes().take_while(|&b| b == ch).count();
        if run >= 3 && (ch == b'~' || !content[run..].contains('`')) {
            *fence = Some((ch, run));
            return true;
        }
    }
    false
}

fn parse_checkbox_line(line: &str) -> Option<(usize, bool, usize)> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
        i += 1;
    }
    if bytes.len() < i + 6 {
        return None;
    }
    if !matches!(bytes[i], b'-' | b'*' | b'+')
        || bytes[i + 1] != b' '
        || bytes[i + 2] != b'['
        || !matches!(bytes[i + 3], b' ' | b'x' | b'X')
        || bytes[i + 4] != b']'
        || bytes[i + 5] != b' '
    {
        return None;
    }
    Some((i + 3, matches!(bytes[i + 3], b'x' | b'X'), i + 6))
}

pub fn build_category_checklist_card(
    card_path: &Path,
    card_id: &str,
    category_name: &str,
    category_folder: Option<&Path>,
    entries: &[(PathBuf, String)],
    column_id: &str,
) -> KanbanCard {
    let mut links = Vec::with_capacity(entries.len());
    let mut lines = Vec::with_capacity(entries.len());
    for (entry_path, entry_title) in entries {
        let rel = portable_path(&relative_path(card_path, entry_path)).into_owned();
        links.push(rel.clone());
        lines.push(format!("- [ ] [[{rel}|{entry_title}]]"));
    }
    let body = if lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", lines.join("\n"))
    };
    let source_category = category_folder
        .map(|folder| portable_path(&relative_path(card_path, folder)).into_owned());
    KanbanCard {
        meta: KanbanCardMeta {
            id: card_id.to_owned(),
            title: category_name.to_owned(),
            column: column_id.to_owned(),
            kind: CardKind::Note,
            links,
            source_category,
            ..Default::default()
        },
        body,
    }
}

pub fn slugify_card_id(title: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = true;
    for ch in title.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash {
            slug.push('-');
            last_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "card".into()
    } else {
        slug
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn board_round_trip_move_wip_and_filter() {
        let mut board = KanbanBoard::new("Alpha");
        assert_eq!(board.columns.len(), 3);
        board.columns[1].wip_limit = 1;
        board.columns[0].cards.extend(["c1".into(), "c2".into()]);
        board.labels.push(KanbanLabel {
            id: "combat".into(),
            name: "Combat".into(),
            color: "rose".into(),
        });

        let raw = board.to_toml().unwrap();
        let parsed = KanbanBoard::parse(&format!("{raw}\nextra_field = true\n")).unwrap();
        assert_eq!(parsed, board);

        assert!(!board.would_exceed_wip("in-progress", 1));
        board.move_card("c1", "in-progress", Some(0)).unwrap();
        assert!(board.would_exceed_wip("in-progress", 1));
        assert_eq!(board.columns[0].cards, vec!["c2"]);
        assert_eq!(board.columns[1].cards, vec!["c1"]);
        assert_eq!(board.total_cards(), 2);

        let cards = BTreeMap::from([
            (
                "c1".into(),
                KanbanCard {
                    meta: KanbanCardMeta {
                        id: "c1".into(),
                        title: "Boss Parry".into(),
                        column: "in-progress".into(),
                        priority: CardPriority::High,
                        labels: vec!["combat".into()],
                        ..Default::default()
                    },
                    body: "Tune iframe window".into(),
                },
            ),
            (
                "c2".into(),
                KanbanCard {
                    meta: KanbanCardMeta {
                        id: "c2".into(),
                        title: "Menu Font".into(),
                        column: "backlog".into(),
                        kind: CardKind::Polish,
                        priority: CardPriority::Low,
                        ..Default::default()
                    },
                    body: "Adjust kerning".into(),
                },
            ),
        ]);
        let filtered = board.filter_cards(
            &cards,
            &CardFilter {
                query: "iframe".into(),
                labels: vec!["combat".into()],
                priority: Some(CardPriority::High),
                ..Default::default()
            },
        );
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].meta.id, "c1");
    }

    #[test]
    fn card_toml_frontmatter_round_trip_and_plain_fallback() {
        let card = KanbanCard {
            meta: KanbanCardMeta {
                id: "boss-phase-2".into(),
                title: "Boss Phase 2".into(),
                column: "backlog".into(),
                kind: CardKind::Feature,
                priority: CardPriority::Urgent,
                labels: vec!["combat".into(), "boss".into()],
                milestone: Some("m1".into()),
                due: Some("2027-02-01".into()),
                cover: Some("../../../Assets/boss.png".into()),
                links: vec!["../../../Wikis/Game/Enemies/Frost.md".into()],
                estimate: Some(3),
                source_category: None,
            },
            body: "- [ ] Roar transition\n".into(),
        };
        let md = card.to_markdown().unwrap();
        assert!(md.starts_with("+++\n"));
        let reparsed = KanbanCard::parse(&md, "fallback").unwrap();
        assert_eq!(reparsed, card);

        let plain = KanbanCard::parse("Just notes", "plain-card").unwrap();
        assert_eq!(plain.meta.id, "plain-card");
        assert_eq!(plain.meta.title, "plain-card");
        assert_eq!(plain.body, "Just notes");
    }

    #[test]
    fn card_paths_rewrite_and_category_checklist_builder() {
        let card_path = Path::new("Kanban/Alpha/cards/enemies.md");
        let entries = vec![
            (PathBuf::from("Wikis/Game/Enemies/Frost.md"), "Frost".into()),
            (PathBuf::from("Wikis/Game/Enemies/Slime.md"), "Slime".into()),
        ];
        let mut card = build_category_checklist_card(
            card_path,
            "enemies",
            "Enemies",
            Some(Path::new("Wikis/Game/Enemies")),
            &entries,
            "backlog",
        );
        assert!(
            card.body
                .contains("- [ ] [[../../../Wikis/Game/Enemies/Frost.md|Frost]]")
        );
        assert_eq!(
            card.referenced_paths(card_path),
            vec![
                PathBuf::from("Wikis/Game/Enemies/Frost.md"),
                PathBuf::from("Wikis/Game/Enemies/Slime.md"),
            ]
        );
        let moves = BTreeMap::from([(
            PathBuf::from("Wikis/Game/Enemies/Frost.md"),
            PathBuf::from("Wikis/Game/Bosses/Frost.md"),
        )]);
        assert!(card.rewrite_paths(card_path, card_path, &moves));
        assert_eq!(card.meta.links[0], "../../../Wikis/Game/Bosses/Frost.md");
        assert_eq!(slugify_card_id("Boss Phase 2: Ice!"), "boss-phase-2-ice");
        assert_eq!(slugify_card_id("!!!"), "card");
    }

    #[test]
    fn column_crud_taxonomy_and_sorting() {
        let mut board = KanbanBoard::new("Prod");
        let qa = board.add_column("QA").unwrap();
        assert_eq!(qa, "qa");
        let qa2 = board.add_column("QA").unwrap();
        assert_eq!(qa2, "qa-2");
        board.rename_column(&qa2, "Review").unwrap();
        board.reorder_column(&qa2, 1).unwrap();
        assert_eq!(board.columns[1].id, qa2);
        board.set_column_wip(&qa2, 2).unwrap();
        assert!(board.toggle_column_collapsed(&qa2).unwrap());
        assert!(!board.toggle_column_collapsed(&qa2).unwrap());

        let lbl = board.upsert_label("Bug", "rose").unwrap();
        let ms = board.upsert_milestone("Demo", Some("2027-03-01".into())).unwrap();
        assert_eq!(board.labels[0].id, lbl);
        assert_eq!(board.milestones[0].id, ms);
        board.remove_label(&lbl);
        board.remove_milestone(&ms);
        assert!(board.labels.is_empty());
        assert!(board.milestones.is_empty());

        board.columns[0].cards = vec!["a".into(), "b".into(), "c".into()];
        let cards = BTreeMap::from([
            (
                "a".into(),
                KanbanCard {
                    meta: KanbanCardMeta {
                        id: "a".into(),
                        title: "Zebra".into(),
                        priority: CardPriority::Low,
                        due: None,
                        kind: CardKind::Polish,
                        ..Default::default()
                    },
                    body: String::new(),
                },
            ),
            (
                "b".into(),
                KanbanCard {
                    meta: KanbanCardMeta {
                        id: "b".into(),
                        title: "Alpha".into(),
                        priority: CardPriority::Urgent,
                        due: Some("2027-02-01".into()),
                        kind: CardKind::Bug,
                        ..Default::default()
                    },
                    body: String::new(),
                },
            ),
            (
                "c".into(),
                KanbanCard {
                    meta: KanbanCardMeta {
                        id: "c".into(),
                        title: "Middle".into(),
                        priority: CardPriority::High,
                        due: Some("2027-01-15".into()),
                        kind: CardKind::Asset,
                        ..Default::default()
                    },
                    body: String::new(),
                },
            ),
        ]);
        let filter = CardFilter::default();
        assert_eq!(
            board
                .column_cards("backlog", &cards, &filter, CardSort::Priority)
                .iter()
                .map(|c| c.meta.id.as_str())
                .collect::<Vec<_>>(),
            vec!["b", "c", "a"]
        );
        assert_eq!(
            board
                .column_cards("backlog", &cards, &filter, CardSort::DueDate)
                .iter()
                .map(|c| c.meta.id.as_str())
                .collect::<Vec<_>>(),
            vec!["c", "b", "a"]
        );
        assert_eq!(
            board
                .column_cards("backlog", &cards, &filter, CardSort::Title)
                .iter()
                .map(|c| c.meta.id.as_str())
                .collect::<Vec<_>>(),
            vec!["b", "c", "a"]
        );
        assert_eq!(
            board
                .column_cards("backlog", &cards, &filter, CardSort::Kind)
                .iter()
                .map(|c| c.meta.id.as_str())
                .collect::<Vec<_>>(),
            vec!["c", "b", "a"]
        );

        assert!(board.delete_column("backlog", None).is_err());
        let moved = board.delete_column("backlog", Some("done")).unwrap();
        assert_eq!(moved, vec!["a", "b", "c"]);
        assert!(board.columns.iter().all(|c| c.id != "backlog"));
        assert!(board.delete_column(&qa, None).is_ok());
    }

    #[test]
    fn checklist_parses_toggles_and_ignores_code_fences() {
        let mut card = KanbanCard {
            meta: KanbanCardMeta {
                id: "c1".into(),
                title: "Checklist".into(),
                ..Default::default()
            },
            body: "- [ ] First\n```\n- [ ] Not a task\n```\n- [X] Second\n  * [ ] Nested\n".into(),
        };
        assert_eq!(card.checklist_progress(), (1, 3));
        let items = card.checklist_items();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].text, "First");
        assert!(!items[0].checked);
        assert!(items[1].checked);
        assert_eq!(items[2].text, "Nested");

        assert!(card.toggle_checklist_item(0));
        assert!(card.toggle_checklist_item(1));
        assert!(!card.toggle_checklist_item(9));
        assert_eq!(card.checklist_progress(), (1, 3));
        assert!(card.body.contains("```\n- [ ] Not a task\n```"));
        assert!(card.body.contains("- [x] First"));
        assert!(card.body.contains("- [ ] Second"));
    }
}
