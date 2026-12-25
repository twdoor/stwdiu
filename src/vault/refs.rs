use std::{
    collections::{HashMap, HashSet},
    path::{Component, Path, PathBuf},
};

use percent_encoding::percent_decode_str;
use pulldown_cmark::{Event, Tag};

use super::{Kind, Vault, append_md, markdown, normalized_join, wiki_facts};
use crate::kanban::KanbanCard;

#[derive(Clone, Debug, Eq, PartialEq, Hash, PartialOrd, Ord)]
pub enum RefSource {
    Document(PathBuf),
    WikiEntry(PathBuf),
    KanbanCard(PathBuf),
    Moodboard(PathBuf),
}

impl RefSource {
    pub fn path(&self) -> &Path {
        match self {
            Self::Document(path)
            | Self::WikiEntry(path)
            | Self::KanbanCard(path)
            | Self::Moodboard(path) => path,
        }
    }
}

impl Vault {
    /// Resolves a link target against Markdown entries, Moodboards, Kanbans, and Assets.
    pub fn resolve_any(&self, from: &Path, target: &str, wiki: bool) -> Option<PathBuf> {
        if let Some(path) = self.resolve(from, target, wiki) {
            return Some(path);
        }
        let target = target.split_once('#').map_or(target, |(path, _)| path);
        if target.is_empty() || (!wiki && target.contains(':')) {
            return None;
        }
        let decoded;
        let target = if wiki {
            target
        } else {
            decoded = percent_decode_str(target).decode_utf8().ok()?;
            &decoded
        };
        let from_folder = from.parent().unwrap_or(Path::new(""));
        let target_path = Path::new(target);
        let explicit_relative = matches!(
            target_path.components().next(),
            Some(Component::CurDir | Component::ParentDir)
        );
        for base in [from_folder, Path::new("")]
            .into_iter()
            .take(if explicit_relative { 1 } else { 2 })
        {
            let Some(path) = normalized_join(base, target_path) else {
                continue;
            };
            if self.moodboards.contains_key(&path)
                || self.kanbans.contains_key(&path)
                || self.assets.contains_key(&path)
                || self.entries.contains_key(&path)
            {
                return Some(path);
            }
            if wiki {
                let with_md = append_md(&path);
                if self.entries.contains_key(&with_md) {
                    return Some(with_md);
                }
            }
        }
        None
    }

    /// Resolves a path or wiki-link target inside a native embed block, optionally
    /// appending a default manifest file (e.g. `board.toml` or `kanban.toml`) when
    /// given a folder shorthand like `Boards/Bosses`.
    pub fn resolve_embed_target(
        &self,
        from: &Path,
        raw: &str,
        default_manifest: Option<&str>,
    ) -> Option<PathBuf> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let (cleaned, wiki) = if let Some(inner) = trimmed
            .strip_prefix("[[")
            .and_then(|s| s.strip_suffix("]]"))
        {
            (inner.split_once('|').map_or(inner, |(t, _)| t).trim(), true)
        } else {
            (trimmed, false)
        };
        if let Some(found) = self.resolve_any(from, cleaned, wiki) {
            return Some(found);
        }
        if let Some(manifest) = default_manifest {
            let trimmed_dir = cleaned.trim_end_matches('/');
            if !trimmed_dir.is_empty() && !trimmed_dir.ends_with(manifest) {
                let candidate = format!("{trimmed_dir}/{manifest}");
                if let Some(found) = self.resolve_any(from, &candidate, false) {
                    return Some(found);
                }
            }
        }
        None
    }

    /// Returns all vault items (documents, wiki entries, kanban cards, moodboards) that
    /// reference `target`. Cached until `invalidate_references()`.
    pub fn incoming_refs(&self, target: &Path) -> Vec<RefSource> {
        let mut cache = self.incoming_refs.borrow_mut();
        let map = cache.get_or_insert_with(|| self.build_incoming_refs());
        map.get(target).cloned().unwrap_or_default()
    }

    fn build_incoming_refs(&self) -> HashMap<PathBuf, Vec<RefSource>> {
        let mut index: HashMap<PathBuf, HashSet<RefSource>> = HashMap::new();
        let mut record = |target: PathBuf, source: &RefSource| {
            if source.path() == target.as_path() {
                return;
            }
            index.entry(target).or_default().insert(source.clone());
        };

        for (from, entry) in &self.entries {
            let source = match entry.kind {
                Kind::Wiki => RefSource::WikiEntry(from.clone()),
                Kind::Card => RefSource::KanbanCard(from.clone()),
                _ => RefSource::Document(from.clone()),
            };
            for link in &entry.links {
                if let Some(target) = self.resolve_any(from, &link.target, link.wiki) {
                    record(target, &source);
                } else if let Some(target) = self.resolve_link(from, link) {
                    record(target, &source);
                }
            }
            for (event, _) in markdown(&entry.text) {
                if let Event::Start(Tag::Image { dest_url, .. }) = event
                    && let Some(target) = self.resolve_any(from, &dest_url, false)
                {
                    record(target, &source);
                }
            }
            for mention in self.mentions(from, &entry.text) {
                record(mention.target, &source);
            }
            if entry.kind == Kind::Card
                && let Ok(card) = KanbanCard::parse(&entry.text, "")
            {
                for target in card.referenced_paths(from) {
                    record(target, &source);
                }
            }
            if entry.kind == Kind::Wiki {
                for fact in wiki_facts(&entry.text) {
                    if let Some(target) = self.wiki_fact_target(from, fact.value) {
                        record(target, &source);
                    }
                }
            }
            for (raw_target, manifest) in crate::gdd::embed_referenced_targets(&entry.text) {
                if let Some(target) = self.resolve_embed_target(from, &raw_target, manifest) {
                    record(target, &source);
                }
            }
        }

        for (board_path, (board, _)) in &self.moodboards {
            let source = RefSource::Moodboard(board_path.clone());
            for target in board.referenced_paths(board_path) {
                record(target, &source);
            }
        }

        index
            .into_iter()
            .map(|(target, sources)| {
                let mut sorted: Vec<_> = sources.into_iter().collect();
                sorted.sort();
                (target, sorted)
            })
            .collect()
    }
}
