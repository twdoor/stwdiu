use std::{
    cell::{OnceCell, RefCell},
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    io::{ErrorKind, Write},
    ops::Range,
    path::{Component, Path, PathBuf},
    rc::Rc,
    sync::LazyLock,
};

use anyhow::{Context, Result, bail, ensure};
use ely_documents::{markdown_tree, mdast::Node};
use percent_encoding::{
    AsciiSet, CONTROLS, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode,
};
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};
use regex::{Regex, RegexBuilder};
use walkdir::WalkDir;

use crate::{
    outline::{Outline, row_id, row_marker},
    templates::{self, CHAPTER_LIST, Template},
};

mod files;
mod manuscripts;

pub(crate) use manuscripts::{ManuscriptItem, PlannedChapter};
use manuscripts::{has_chapter_list, manuscript_chapter_link};

const BYOK_EXPORT: &str = "<!-- twome: byok export -->";
const BYOK_SNAPSHOTS: &str = "<!-- twome: byok snapshots ";

const TEXT_TITLE: &str = "<!-- twome: title ";
const TITLE_ESCAPES: &AsciiSet = &CONTROLS.add(b'%').add(b'<').add(b'>');

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub enum Kind {
    Text,
    Manuscript,
    Outline,
    Wiki,
}

impl Kind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Manuscript => "Manuscript",
            Self::Outline => "Outline",
            Self::Wiki => "Wiki entry",
        }
    }

    pub const fn folder(self) -> &'static str {
        match self {
            Self::Text => "Texts",
            Self::Manuscript => "Manuscripts",
            Self::Outline => "Outlines",
            Self::Wiki => "Wiki",
        }
    }

    fn preserve_at(self, path: &Path, mut source: String) -> String {
        if Self::detect(path, &source) != self {
            let marker = match self {
                Self::Text => "<!-- twome: text -->",
                Self::Outline => "<!-- twome: outline -->",
                Self::Wiki => "<!-- twome: wiki -->",
                Self::Manuscript => "<!-- twome: manuscript -->",
            };
            let start = text_title_end(&source).max(frontmatter_end(&source));
            source.insert_str(start, &format!("{marker}\n\n"));
        }
        source
    }

    fn detect(path: &Path, text: &str) -> Self {
        if path.parent().and_then(wiki_root).is_some() {
            return Self::Wiki;
        }
        if templates::binding(text).is_some() {
            return Self::Text;
        }
        let text = &text[text_title_end(text).max(frontmatter_end(text))..];
        for line in text.lines().take(12).map(str::trim) {
            match line {
                "<!-- twome: manuscript -->" => return Self::Manuscript,
                "<!-- twome: outline -->" => return Self::Outline,
                "<!-- twome: wiki -->" => return Self::Wiki,
                "<!-- twome: text -->" => return Self::Text,
                _ => {}
            }
        }

        if path.starts_with("Texts") {
            return Self::Text;
        }

        let stem = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        if outline_field(text).is_some()
            || ((path.starts_with("Manuscripts")
                || stem == "manuscript"
                || stem.ends_with(" manuscript"))
                && section(text, "Chapters").is_some())
        {
            return Self::Manuscript;
        }
        if path.starts_with("Outlines")
            || stem == "outline"
            || stem.ends_with(" outline")
            || stem.starts_with("outline_")
        {
            return Self::Outline;
        }
        Self::Text
    }
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct Entry {
    pub title: String,
    pub kind: Kind,
    pub text: String,
    pub draft_words: usize,
    links: Vec<Link>,
}

impl Entry {
    pub(crate) fn read(path: &Path, text: String) -> Self {
        let kind = Kind::detect(path, &text);
        Self::parse(path, text, kind)
    }

    fn parse(path: &Path, text: String, kind: Kind) -> Self {
        let title = text_title(&text)
            .or_else(|| (kind == Kind::Wiki).then(|| wiki_title(&text)).flatten())
            .unwrap_or_else(|| file_title(path));
        let links = if kind == Kind::Outline {
            explicit_links(&text)
        } else {
            written_links(&text)
        };
        let draft_words = if kind == Kind::Text {
            word_count(path, &title, &text)
        } else {
            0
        };
        Self {
            title,
            kind,
            draft_words,
            text,
            links,
        }
    }
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct Link {
    pub span: Range<usize>,
    pub label_span: Range<usize>,
    pub target: String,
    pub label: String,
    pub wiki: bool,
}

#[derive(Clone, Debug)]
pub struct Mention {
    pub span: Range<usize>,
    pub target: PathBuf,
    pub label: String,
    pub automatic: bool,
}

impl Mention {
    pub(crate) fn url(&self) -> String {
        let prefix = if self.automatic {
            AUTOMATIC_MENTION_URL
        } else {
            INTERNAL_URL
        };
        let target = portable_path(&self.target);
        format!("{prefix}{}", utf8_percent_encode(&target, NON_ALPHANUMERIC))
    }
}

#[derive(Debug)]
pub struct Chapter {
    pub title: String,
    pub path: Option<PathBuf>,
    line: Range<usize>,
}

#[derive(Clone)]
pub struct ChapterCreation {
    pub path: PathBuf,
    text: String,
    changes: Vec<ChapterChange>,
}

#[derive(Clone)]
pub struct ChapterListEdit {
    changes: Vec<ChapterChange>,
}

impl ChapterListEdit {
    pub fn touches(&self, path: &Path) -> bool {
        self.changes.iter().any(|change| change.path == path)
    }
}

pub enum OpenedChapter {
    Attached {
        path: PathBuf,
        change: ChapterListEdit,
    },
    Created(ChapterCreation),
}

#[derive(Clone)]
struct ChapterChange {
    path: PathBuf,
    before: String,
    after: String,
}

impl ChapterCreation {
    pub fn touches(&self, path: &Path) -> bool {
        self.path == path || self.changes.iter().any(|change| change.path == path)
    }

    pub fn restore_selection(&mut self, at: usize, text: &str) {
        // Splits record the source chapter first.
        self.changes[0].before.insert_str(at, text);
    }
}

#[derive(Clone)]
struct ExportBook {
    sources: Vec<PathBuf>,
    outline: Option<PathBuf>,
}

pub(crate) const WIKI_CATEGORY_FILE: &str = ".twome-category.toml";

#[derive(Clone, Debug, Default, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct WikiCategory {
    pub description: String,
    pub facts: Vec<String>,
}

pub struct WikiFact<'a> {
    pub name: &'a str,
    pub value: &'a str,
    span: Range<usize>,
}

#[derive(Clone)]
struct EditorReferences {
    source: String,
    mentions: Rc<[Mention]>,
}

// Edits are applied from right to left within each pass. Index their final positions
// so rendering and hit testing can translate an offset without scanning every link.
#[derive(Clone)]
struct MarkdownEdit {
    output: Range<usize>,
    input: Range<usize>,
    input_label: Range<usize>,
    output_label_start: usize,
}

fn index_markdown_edits(edits: &mut [MarkdownEdit]) {
    edits.reverse();
    let mut input_end = 0;
    let mut output_end = 0;
    for edit in edits {
        let start = output_end + (edit.input.start - input_end);
        edit.output = start..start + edit.output.len();
        input_end = edit.input.end;
        output_end = edit.output.end;
    }
}

fn markdown_input_offset(edits: &[MarkdownEdit], offset: usize) -> usize {
    let at = edits.partition_point(|edit| edit.output.start <= offset);
    let Some(edit) = at.checked_sub(1).map(|at| &edits[at]) else {
        return offset;
    };
    if offset >= edit.output.end {
        return edit.input.end + (offset - edit.output.end);
    }
    if offset == edit.output.start {
        return edit.input.start;
    }
    let label = (offset - edit.output.start).saturating_sub(edit.output_label_start);
    edit.input_label.start + label.min(edit.input_label.len())
}

#[derive(Clone)]
pub struct Vault {
    pub root: PathBuf,
    // A provider operation runs the normal vault code in an isolated directory.
    // Its clones share the directory until the operation has finished.
    scratch: Option<Rc<tempfile::TempDir>>,
    pub entries: BTreeMap<PathBuf, Entry>,
    pub skipped: usize,
    exports: HashMap<PathBuf, ExportBook>,
    pub exported_copies: HashSet<PathBuf>,
    pub folders: BTreeSet<PathBuf>,
    pub wiki_folders: BTreeSet<PathBuf>,
    pub(crate) wiki_categories: BTreeMap<PathBuf, (WikiCategory, String)>,
    wiki_names: HashMap<String, Vec<PathBuf>>,
    wiki_pattern: Option<Regex>,
    wiki_mentions: RefCell<HashMap<PathBuf, HashSet<PathBuf>>>,
    editor_references: RefCell<HashMap<PathBuf, EditorReferences>>,
    pub(crate) reference_revision: Rc<()>,
}

impl Vault {
    pub(crate) fn empty(path: &Path) -> Result<Self> {
        let root = path
            .canonicalize()
            .with_context(|| format!("Open {}", path.display()))?;
        ensure!(root.is_dir(), "{} is not a folder", root.display());

        Ok(Self {
            root,
            scratch: None,
            entries: BTreeMap::new(),
            skipped: 0,
            folders: BTreeSet::new(),
            wiki_folders: BTreeSet::new(),
            wiki_categories: BTreeMap::new(),
            exports: HashMap::new(),
            exported_copies: HashSet::new(),
            wiki_names: HashMap::new(),
            wiki_pattern: None,
            wiki_mentions: Default::default(),
            editor_references: Default::default(),
            reference_revision: Default::default(),
        })
    }

    pub(crate) fn scratch(parent: &Path) -> Result<Self> {
        let dir = tempfile::tempdir_in(parent)?;
        let mut vault = Self::empty(dir.path())?;
        vault.scratch = Some(Rc::new(dir));
        Ok(vault)
    }

    pub fn open(path: &Path) -> Result<Self> {
        let mut vault = Self::empty(path)?;
        for item in WalkDir::new(&vault.root).into_iter().filter_entry(|item| {
            item.depth() == 0 || !item.file_name().to_string_lossy().starts_with('.')
        }) {
            let Ok(item) = item else {
                vault.skipped += 1;
                continue;
            };
            let relative = item.path().strip_prefix(&vault.root)?.to_owned();
            if item.file_type().is_dir() {
                vault.folders.insert(relative.clone());
            }
            if item.file_type().is_dir() && wiki_root(&relative).is_some() {
                let metadata = item.path().join(WIKI_CATEGORY_FILE);
                match fs::symlink_metadata(&metadata) {
                    Ok(info) if info.is_file() => {
                        match fs::read_to_string(&metadata).ok().and_then(|raw| {
                            let category = toml::from_str(&raw).ok()?;
                            Some((category, raw))
                        }) {
                            Some(category) => {
                                vault.wiki_categories.insert(relative.clone(), category);
                            }
                            None => vault.skipped += 1,
                        }
                    }
                    Ok(_) => vault.skipped += 1,
                    Err(error) if error.kind() == ErrorKind::NotFound => {}
                    Err(_) => vault.skipped += 1,
                }
                vault.wiki_folders.insert(relative);
                continue;
            }
            if !item.file_type().is_file() || !is_markdown(item.path()) {
                continue;
            }
            match fs::read_to_string(item.path()) {
                Ok(text) => vault.index_entry(relative, text),
                Err(_) => vault.skipped += 1,
            }
        }
        vault.index_wiki();
        vault.index_exports();
        Ok(vault)
    }

    pub(crate) fn index_exports(&mut self) {
        for path in self.exports.keys() {
            if let Some(entry) = self.entries.get_mut(path) {
                entry.kind = Kind::detect(path, &entry.text);
            }
        }
        self.exports.clear();
        self.exported_copies.clear();
        let mut exports = Vec::new();
        for (path, entry) in &self.entries {
            if entry.kind == Kind::Manuscript
                && entry.text.contains(BYOK_EXPORT)
                && let Some(folder) = byok_snapshot_folder(&entry.text)
            {
                self.exported_copies.extend(
                    self.entries
                        .keys()
                        .filter(|copy| {
                            copy.parent() == Some(folder.as_path())
                                && numbered_snapshot(copy).is_some()
                        })
                        .cloned(),
                );
                continue;
            }
            let Some(folder) = path.parent() else {
                continue;
            };
            if !matches!(entry.kind, Kind::Text | Kind::Manuscript)
                || templates::binding(&entry.text).is_some()
                || folder.file_name() != path.file_stem()
            {
                continue;
            }
            let mut copies = Vec::new();
            let mut sources = Vec::new();
            let mut combined = Vec::new();
            for (copy, content) in self
                .entries
                .iter()
                .filter(|(file, _)| file.parent() == Some(folder))
            {
                let Some((number, title)) = numbered_snapshot(copy) else {
                    continue;
                };
                copies.push((number, copy.clone(), title, &content.text));
            }
            copies.sort_by_key(|(number, _, _, _)| *number);
            for (_, _, title, body) in &copies {
                let mut matches = self.entries.iter().filter(|(other, original)| {
                    other.parent() != Some(folder)
                        && original.kind == Kind::Text
                        && file_title(other) == *title
                });
                let Some((original, _)) = matches.next() else {
                    break;
                };
                if matches.next().is_some() {
                    break;
                }
                sources.push(original.clone());
                combined.push(format!("# {title}\n\n{}", body.trim()));
            }
            if sources.is_empty() || sources.len() != copies.len() {
                continue;
            }
            if entry.kind == Kind::Manuscript && entry.text.contains(BYOK_EXPORT) {
                exports.push((
                    path.clone(),
                    None,
                    copies
                        .into_iter()
                        .map(|(_, copy, _, _)| copy)
                        .collect::<Vec<_>>(),
                ));
                continue;
            }
            if entry.text[text_title_end(&entry.text)..].trim() != combined.join("\n\n") {
                continue;
            }
            let mut outlines = self.entries.iter().filter(|(outline, e)| {
                e.kind == Kind::Outline && {
                    let links = self.outline_chapters(outline);
                    sources.iter().all(|source| links.contains(source))
                }
            });
            let outline = outlines
                .next()
                .map(|(path, _)| path.clone())
                .filter(|_| outlines.next().is_none());
            exports.push((
                path.clone(),
                Some(ExportBook { sources, outline }),
                copies
                    .into_iter()
                    .map(|(_, copy, _, _)| copy)
                    .collect::<Vec<_>>(),
            ));
        }
        for (path, book, copies) in exports {
            self.entries.get_mut(&path).unwrap().kind = Kind::Manuscript;
            if let Some(book) = book {
                self.exports.insert(path, book);
            }
            self.exported_copies.extend(copies);
        }
    }

    pub fn is_export(&self, path: &Path) -> bool {
        self.exports.contains_key(path)
    }

    pub fn convert_export(&mut self, path: &Path) -> Result<()> {
        let export = self
            .exports
            .get(path)
            .context("This manuscript is already linked")?;
        let mut text = templates::builtin(Kind::Manuscript)
            .start(&self.entries[path].title)
            .replace(
                "<!-- twome: manuscript -->",
                &format!("<!-- twome: manuscript -->\n{BYOK_EXPORT}"),
            );
        self.remember_snapshots(path, &mut text);
        let outline_change = export.outline.as_ref().map(|outline| {
            let structure = Outline::read(self, outline);
            let updated = structure.with_row_ids(&self.entries[outline].text);
            self.chapter_change(outline, updated)
        });
        if let Some(change) = &outline_change {
            let link = self.wikilink(path, &change.path)?;
            set_outline_field(&mut text, &link);
        }
        let plan = outline_change
            .as_ref()
            .map(|change| Outline::parse(self, &change.path, &change.after));
        for chapter in self.chapters(path) {
            let Some(chapter_path) = chapter.path else {
                continue;
            };
            let id = plan
                .as_ref()
                .zip(outline_change.as_ref())
                .and_then(|(plan, change)| {
                    self.match_outline_row(plan, &change.after, &chapter_path)
                });
            let link = manuscript_chapter_link(path, &chapter_path, &chapter.title, id.as_deref());
            insert_manuscript_link(&mut text, &link);
        }
        if let Some(title) = text_title(&self.entries[path].text) {
            text = with_document_title(&text, &title);
        }
        let mut changes = vec![self.chapter_change(path, text)];
        changes.extend(outline_change);
        self.save_chapter_changes(&changes)?;
        self.exports.remove(path);
        Ok(())
    }

    fn remember_snapshots(&self, book: &Path, text: &mut String) {
        if byok_snapshot_folder(text).is_none()
            && let Some(parent) = book.parent()
            && self
                .exported_copies
                .iter()
                .any(|copy| copy.parent() == Some(parent))
            && let Some(at) = text.find(BYOK_EXPORT)
        {
            let parent = portable_path(parent);
            let escaped = utf8_percent_encode(&parent, NON_ALPHANUMERIC);
            text.insert_str(
                at + BYOK_EXPORT.len(),
                &format!("\n{BYOK_SNAPSHOTS}{escaped} -->"),
            );
        }
    }

    fn index_entry(&mut self, path: PathBuf, text: String) {
        let entry = if self.is_export(&path) {
            Entry::parse(&path, text, Kind::Manuscript)
        } else {
            Entry::read(&path, text)
        };
        if self
            .entries
            .get(&path)
            .is_none_or(|old| old.title != entry.title || old.kind != entry.kind)
        {
            self.invalidate_references();
        } else {
            self.wiki_mentions.get_mut().remove(&path);
        }
        self.entries.insert(path, entry);
    }

    fn invalidate_references(&mut self) {
        self.wiki_mentions.get_mut().clear();
        self.editor_references.get_mut().clear();
        self.reference_revision = Rc::new(());
    }

    pub(crate) fn index_wiki(&mut self) {
        self.invalidate_references();
        let mut names = HashMap::<String, Vec<PathBuf>>::new();
        for (path, entry) in &self.entries {
            if entry.kind != Kind::Wiki {
                continue;
            }
            for name in std::iter::once(entry.title.clone())
                .chain(std::iter::once(file_title(path)))
                .chain(wiki_title(&entry.text))
                .chain(wiki_aliases(&entry.text))
            {
                let candidates = names.entry(name.to_lowercase()).or_default();
                if candidates.last() != Some(path) {
                    candidates.push(path.clone());
                }
            }
        }

        self.wiki_names = names;
        let mut names: Vec<_> = self.wiki_names.keys().collect();
        names.sort_by(|a, b| {
            b.chars()
                .count()
                .cmp(&a.chars().count())
                .then_with(|| a.cmp(b))
        });
        self.wiki_pattern = if names.is_empty() {
            None
        } else {
            let pattern = names
                .into_iter()
                .map(|name| regex::escape(name))
                .collect::<Vec<_>>()
                .join("|");
            RegexBuilder::new(&pattern)
                .case_insensitive(true)
                .size_limit(32 << 20)
                .build()
                .ok()
        };
    }

    fn match_wiki_name(&self, from: &Path, name: &str) -> Option<&PathBuf> {
        let candidates = self.wiki_names.get(&name.to_lowercase())?;
        if let Some(root) = from.parent().and_then(wiki_root) {
            let mut local = candidates.iter().filter(|path| path.starts_with(&root));
            if let Some(first) = local.next() {
                return local.next().is_none().then_some(first);
            }
        }
        (candidates.len() == 1).then(|| &candidates[0])
    }

    pub fn resolve(&self, from: &Path, target: &str, wiki: bool) -> Option<PathBuf> {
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
        let target = Path::new(target);
        let explicit_relative = matches!(
            target.components().next(),
            Some(Component::CurDir | Component::ParentDir)
        );
        for base in [from_folder, Path::new("")]
            .into_iter()
            .take(if explicit_relative { 1 } else { 2 })
        {
            let Some(path) = normalized_join(base, target) else {
                continue;
            };
            if self.entries.contains_key(&path) {
                return Some(path);
            }
            let with_md = append_md(&path);
            if wiki && self.entries.contains_key(&with_md) {
                return Some(with_md);
            }
        }
        if !wiki || explicit_relative || target.components().count() != 1 {
            return None;
        }
        let name = target.to_str()?.trim();
        if let Some(root) = wiki_root(from_folder)
            && let Some(candidate) = self.match_wiki_name(from, name)
            && candidate.starts_with(root)
        {
            return Some(candidate.clone());
        }
        let lowered = name.to_lowercase();
        let mut files = self.entries.iter().filter(|(path, entry)| {
            (entry.kind != Kind::Text && entry.title.to_lowercase() == lowered)
                || file_title(path).to_lowercase() == lowered
        });
        match (files.next(), files.next()) {
            (Some((path, _)), None) => Some(path.clone()),
            (None, _) => self.match_wiki_name(from, name).cloned(),
            _ => None,
        }
    }

    fn resolve_link(&self, from: &Path, link: &Link) -> Option<PathBuf> {
        if !link.wiki && link.target.starts_with("#wiki-") {
            self.resolve(from, &link.label, true)
                .filter(|target| self.entries[target].kind == Kind::Wiki)
        } else {
            self.resolve(from, &link.target, link.wiki)
        }
    }

    pub fn wiki_link_between(&self, from: &Path, to: &Path) -> Result<String> {
        self.link_with_selection(from, to, "")
    }

    pub(crate) fn link_with_selection(
        &self,
        from: &Path,
        to: &Path,
        selection: &str,
    ) -> Result<String> {
        let entry = self.entries.get(to).context("The linked file is missing")?;
        let label = selection.trim();
        ensure!(
            !label.contains(['\n', '\r']),
            "Select a single line of text for the link"
        );
        let link = if label.is_empty() {
            if entry.kind == Kind::Wiki {
                self.wikilink(from, to)?
            } else {
                self.link_between(from, to)?
            }
        } else if entry.kind == Kind::Wiki {
            self.wikilink_with_label(from, to, Some(label))?
        } else {
            markdown_link(label, &relative_url(from, to))
        };
        if label.is_empty() {
            return Ok(link);
        }
        Ok(selection.replacen(label, &link, 1))
    }

    pub fn wikilink(&self, from: &Path, to: &Path) -> Result<String> {
        self.wikilink_with_label(from, to, None)
    }

    pub(crate) fn wikilink_with_label(
        &self,
        from: &Path,
        to: &Path,
        label: Option<&str>,
    ) -> Result<String> {
        let entry = self.entries.get(to).context("The linked file is missing")?;
        if text_title_line(&entry.text).is_none()
            && self.resolve(from, &entry.title, true).as_deref() == Some(to)
            && !entry.title.contains(['[', ']', '|', '#'])
            && label.is_none_or(|label| !label.contains([']', '|', '[']))
        {
            return Ok(match label {
                Some(label) => format!("[[{}|{label}]]", entry.title),
                None => format!("[[{}]]", entry.title),
            });
        }
        Ok(full_wikilink(from, to, label.unwrap_or(&entry.title)))
    }

    pub fn rename_document(&mut self, path: &Path, title: &str) -> Result<()> {
        let entry = self.entries.get(path).context("The document is missing")?;
        let title = title.trim();
        ensure!(
            !title.is_empty() && !title.chars().any(char::is_control),
            "Enter a title on one line"
        );
        let text = with_document_title(&entry.text, title);
        if entry.kind != Kind::Text {
            return self.save(path, text);
        }
        let mut changes = vec![self.chapter_change(path, text)];
        for (document, entry) in &self.entries {
            let mut updated = entry.text.clone();
            match entry.kind {
                Kind::Outline => {
                    let structure = Outline::read(self, document);
                    for (row, item) in structure.rows.iter().enumerate().rev() {
                        if item.chapters.first().is_some_and(|chapter| chapter == path) {
                            updated = structure.rename(&updated, row, title)?;
                        }
                    }
                }
                Kind::Manuscript if !self.is_export(document) => {
                    for chapter in self.explicit_chapters(document).into_iter().rev() {
                        if chapter.path.as_deref() == Some(path)
                            && let Some(link) = written_links(&entry.text[chapter.line.clone()])
                                .into_iter()
                                .next()
                        {
                            let start = chapter.line.start;
                            updated.replace_range(
                                start + link.span.start..start + link.span.end,
                                &full_wikilink(document, path, title),
                            );
                        }
                    }
                }
                _ => continue,
            }
            if updated != entry.text {
                changes.push(self.chapter_change(document, updated));
            }
        }
        self.save_chapter_changes(&changes)
    }

    pub fn normalize_wiki_links(&self, from: &Path, text: &str) -> String {
        let mut normalized = text.to_owned();
        for (span, replacement) in self.legacy_wiki_link_edits(from, text) {
            normalized.replace_range(span, &replacement);
        }
        normalized
    }

    fn legacy_wiki_link_edits<'a>(
        &'a self,
        from: &'a Path,
        text: &str,
    ) -> impl Iterator<Item = (Range<usize>, String)> + 'a {
        written_links(text)
            .into_iter()
            .rev()
            .filter(|link| link.target.starts_with("#wiki-"))
            .filter_map(move |link| {
                let path = self.resolve_link(from, &link)?;
                Some((link.span, self.wiki_link_between(from, &path).ok()?))
            })
    }

    pub fn relations(&self, path: &Path, relation: usize) -> Vec<PathBuf> {
        if relation == 2 {
            let mut seen = HashSet::new();
            return self.entries[path]
                .links
                .iter()
                .filter_map(|link| self.resolve_link(path, link))
                .filter(|target| target != path && seen.insert(target.clone()))
                .collect();
        }
        let mut mentions = self.wiki_mentions.borrow_mut();
        self.entries
            .iter()
            .filter(|(from, _)| {
                *from != path && !self.exported_copies.contains(*from) && !self.is_export(from)
            })
            .filter_map(|(from, entry)| {
                let matches = if relation == 0 {
                    entry
                        .links
                        .iter()
                        .any(|link| self.resolve_link(from, link).as_deref() == Some(path))
                } else {
                    mentions
                        .entry(from.clone())
                        .or_insert_with(|| {
                            self.mentions(from, &entry.text)
                                .into_iter()
                                .filter(|mention| {
                                    !entry.text[mention.span.clone()].starts_with(['[', '→'])
                                })
                                .map(|mention| mention.target)
                                .collect()
                        })
                        .contains(path)
                };
                matches.then(|| from.clone())
            })
            .collect()
    }

    pub fn mentions(&self, from: &Path, text: &str) -> Vec<Mention> {
        let mut mentions = Vec::new();
        let in_math = math_intersections(text);
        let mut omitted = 0usize;
        let mut explicit = None;
        for (event, span) in markdown(text) {
            match event {
                Event::Start(Tag::Link {
                    link_type: LinkType::WikiLink { .. },
                    dest_url,
                    ..
                }) if omitted == 0 && !in_math(span.start..span.start + 1) => {
                    explicit = self.resolve(from, &dest_url, true).map(|target| Mention {
                        label: wiki_label(&text[span.clone()]).to_owned(),
                        span,
                        target,
                        automatic: false,
                    });
                    omitted += 1;
                }
                Event::Start(
                    Tag::Link { .. } | Tag::Image { .. } | Tag::CodeBlock(_) | Tag::HtmlBlock,
                ) => omitted += 1,
                Event::End(
                    TagEnd::Link | TagEnd::Image | TagEnd::CodeBlock | TagEnd::HtmlBlock,
                ) => {
                    omitted = omitted.saturating_sub(1);
                    if omitted == 0 {
                        mentions.extend(explicit.take());
                    }
                }
                Event::Text(_) if omitted == 0 => {
                    let Some(pattern) = &self.wiki_pattern else {
                        continue;
                    };
                    let segment = &text[span.clone()];
                    for found in pattern.find_iter(segment) {
                        let range = span.start + found.start()..span.start + found.end();
                        let left = text[..range.start].chars().next_back();
                        let right = text[range.end..].chars().next();
                        if left.is_some_and(word_char)
                            || right.is_some_and(word_char)
                            || in_math(range.clone())
                        {
                            continue;
                        }
                        if let Some(target) = self.match_wiki_name(from, found.as_str())
                            && target != from
                        {
                            mentions.push(Mention {
                                span: range,
                                target: target.clone(),
                                label: found.as_str().to_owned(),
                                automatic: true,
                            });
                        }
                    }
                }
                _ => {}
            }
        }
        // BYOK exports outline attachments as arrow-prefixed text.
        if self
            .entries
            .get(from)
            .is_some_and(|entry| entry.kind == Kind::Outline)
        {
            for link in legacy_outline_links(text) {
                if let Some(target) = self.resolve(from, &link.target, true) {
                    mentions.retain(|mention| !ranges_overlap(&mention.span, &link.span));
                    mentions.push(Mention {
                        span: link.span,
                        target,
                        label: link.label,
                        automatic: false,
                    });
                }
            }
        }
        mentions.sort_by_key(|mention| mention.span.start);
        mentions
    }

    pub fn editor_references(&self, from: &Path, text: &str) -> Rc<[Mention]> {
        let mut cache = self.editor_references.borrow_mut();
        if let Some(cached) = cache.get(from)
            && cached.source == text
        {
            return cached.mentions.clone();
        }
        let mut references = self.mentions(from, text);
        for mention in &mut references {
            mention.span = reference_label_span(text, mention.span.clone());
        }
        references.extend(written_links(text).into_iter().filter_map(|link| {
            if link.wiki {
                return None;
            }
            Some(Mention {
                target: self.resolve_link(from, &link)?,
                span: link.label_span,
                label: link.label,
                automatic: false,
            })
        }));
        let mentions: Rc<[Mention]> = references.into();
        cache.insert(
            from.to_owned(),
            EditorReferences {
                source: text.to_owned(),
                mentions: mentions.clone(),
            },
        );
        mentions
    }

    pub fn reading_markdown(&self, from: &Path, text: &str) -> String {
        self.render_markdown(from, text, |_, _| {})
    }

    pub fn reading_markdown_with_offsets(
        &self,
        from: &Path,
        text: &str,
    ) -> (String, impl Fn(usize) -> usize + use<>) {
        let mut edits = [Vec::new(), Vec::new()];
        let rendered = self.render_markdown(from, text, |pass, edit| edits[pass].push(edit));
        edits.iter_mut().for_each(|pass| index_markdown_edits(pass));
        let original = text.to_owned();
        (rendered, move |offset| {
            let offset = markdown_input_offset(&edits[1], offset);
            let offset = markdown_input_offset(&edits[0], offset);
            original.floor_char_boundary(offset.min(original.len()))
        })
    }

    fn render_markdown(
        &self,
        from: &Path,
        text: &str,
        mut record: impl FnMut(usize, MarkdownEdit),
    ) -> String {
        let mut rendered = text.to_owned();
        let mut replace =
            |pass, rendered: &mut String, input: Range<usize>, replacement: String, label_start| {
                record(
                    pass,
                    MarkdownEdit {
                        output: 0..replacement.len(),
                        input_label: reference_label_span(rendered, input.clone()),
                        input: input.clone(),
                        output_label_start: label_start,
                    },
                );
                rendered.replace_range(input, &replacement);
            };
        for (span, replacement) in self.legacy_wiki_link_edits(from, text) {
            let label_start = reference_label_span(&replacement, 0..replacement.len()).start;
            replace(0, &mut rendered, span, replacement, label_start);
        }
        for mention in self.mentions(from, &rendered).into_iter().rev() {
            let link = markdown_link(&mention.label, &mention.url());
            replace(1, &mut rendered, mention.span, link, 1);
        }
        rendered
    }

    pub fn chapters(&self, path: &Path) -> Vec<Chapter> {
        if self
            .entries
            .get(path)
            .is_some_and(|entry| has_chapter_list(&entry.text))
            && !self.is_export(path)
        {
            return self.explicit_chapters(path);
        }
        let outline_path = self.outline(path);
        let originals = if outline_path.is_some() {
            let mut seen = HashSet::new();
            self.outlines(path)
                .iter()
                .flat_map(|outline| self.outline_chapters(outline))
                .filter(|chapter| seen.insert(chapter.clone()))
                .collect()
        } else if let Some(export) = self.exports.get(path) {
            export.sources.clone()
        } else {
            Vec::new()
        };
        let outline = outline_path
            .as_ref()
            .map(|path| (Outline::read(self, path), self.entries[path].text.as_str()));
        let mut chapters: Vec<_> = originals
            .iter()
            .map(|path| Chapter {
                title: text_title(&self.entries[path].text)
                    .or_else(|| {
                        outline
                            .as_ref()
                            .and_then(|(outline, source)| {
                                let row = outline.chapter_row(path)?;
                                // A row can own several drafts. Its title names the primary chapter.
                                (outline.rows[row].chapters.first()? == path)
                                    .then(|| outline.title(row, source))
                            })
                            .filter(|title| !title.is_empty())
                    })
                    .unwrap_or_else(|| self.entries[path].title.clone()),
                path: Some(path.clone()),
                line: 0..0,
            })
            .collect();
        chapters.extend(self.explicit_chapters(path).into_iter().filter(|chapter| {
            chapter
                .path
                .as_ref()
                .is_none_or(|path| !originals.contains(path))
        }));
        chapters
    }

    fn planned_chapter_path(&self, folder: &Path, title: &str) -> Result<PathBuf> {
        let stem = title.replace(['/', '\\'], " - ");
        let stem = visible_path(&stem)
            .ok()
            .and_then(Path::to_str)
            .unwrap_or("Chapter");
        let wanted = folder.join(format!("{stem}.md"));
        let folder = if Kind::detect(&wanted, "") == Kind::Text {
            folder
        } else {
            Path::new(Kind::Text.folder())
        };
        std::iter::once(folder.join(format!("{stem}.md")))
            .chain((2..).map(|n| folder.join(format!("{stem} - {n}.md"))))
            .find(|path| self.chapter_path_available(path))
            .context("No free name for the chapter")
    }

    fn explicit_chapters(&self, path: &Path) -> Vec<Chapter> {
        let Some(entry) = self.entries.get(path) else {
            return Vec::new();
        };
        self.explicit_chapters_in(path, &entry.text)
    }

    fn explicit_chapters_in(&self, path: &Path, source: &str) -> Vec<Chapter> {
        let old_format = section(source, "Chapters");
        let section = old_format.clone().unwrap_or(0..source.len());
        let mut offset = section.start;
        let mut chapters = Vec::new();
        for line in source[section].split_inclusive('\n') {
            let line_span = offset..offset + line.len();
            offset = line_span.end;
            if (old_format.is_none() || has_chapter_list(source))
                && chapter_list_prefix(line).is_none()
            {
                continue;
            }
            if let Some(link) = written_links(line).into_iter().next() {
                let target = self
                    .resolve(path, &link.target, link.wiki)
                    .filter(|target| self.entries[target].kind == Kind::Text);
                chapters.push(Chapter {
                    title: target
                        .as_ref()
                        .and_then(|path| {
                            let entry = &self.entries[path];
                            if link.wiki && link.label == link.target {
                                Some(entry.title.clone())
                            } else {
                                text_title(&entry.text)
                            }
                        })
                        .unwrap_or(link.label),
                    path: target,
                    line: line_span,
                });
            }
        }
        chapters
    }

    pub fn outline(&self, manuscript: &Path) -> Option<PathBuf> {
        self.outlines(manuscript).into_iter().next()
    }

    pub fn outlines(&self, manuscript: &Path) -> Vec<PathBuf> {
        if let Some(export) = self.exports.get(manuscript) {
            return export.outline.iter().cloned().collect();
        }
        let Some(entry) = self.entries.get(manuscript) else {
            return Vec::new();
        };
        let mut seen = HashSet::new();
        outline_field(&entry.text)
            .or_else(|| section(&entry.text, "Outline"))
            .into_iter()
            .flat_map(|span| written_links(&entry.text[span]))
            .filter_map(|link| {
                let path = self.resolve(manuscript, &link.target, link.wiki)?;
                (self.entries[&path].kind == Kind::Outline && seen.insert(path.clone()))
                    .then_some(path)
            })
            .collect()
    }

    pub fn outline_manuscripts<'a>(
        &'a self,
        outline: &'a Path,
    ) -> impl Iterator<Item = &'a PathBuf> {
        self.entries.iter().filter_map(move |(book, entry)| {
            (entry.kind == Kind::Manuscript
                && !self.exported_copies.contains(book)
                && self.outlines(book).iter().any(|path| path == outline))
            .then_some(book)
        })
    }

    pub fn outline_chapters(&self, path: &Path) -> Vec<PathBuf> {
        let Some(entry) = self.entries.get(path) else {
            return Vec::new();
        };
        let mut seen = HashSet::new();
        entry
            .links
            .iter()
            .filter_map(|link| {
                let target = self.resolve(path, &link.target, link.wiki)?;
                (self.entries[&target].kind == Kind::Text && seen.insert(target.clone()))
                    .then_some(target)
            })
            .collect()
    }

    pub fn backlinks(&self, path: &Path) -> Vec<PathBuf> {
        self.entries
            .iter()
            .filter(|(from, _)| *from != path)
            .filter_map(|(from, entry)| {
                let explicit = entry
                    .links
                    .iter()
                    .any(|link| self.resolve_link(from, link).as_deref() == Some(path));
                let implicit = self.entries[path].kind == Kind::Wiki
                    && self
                        .mentions(from, &entry.text)
                        .iter()
                        .any(|mention| mention.target == path);
                (explicit || implicit).then(|| from.clone())
            })
            .collect()
    }

    #[cfg(test)]
    pub fn create(&mut self, kind: Kind, name: &str) -> Result<PathBuf> {
        self.create_in(kind, Path::new(kind.folder()), name)
    }

    #[cfg(test)]
    pub fn create_in(&mut self, kind: Kind, directory: &Path, name: &str) -> Result<PathBuf> {
        self.create_initialized(kind, directory, name, "")
    }

    pub fn create_initialized(
        &mut self,
        kind: Kind,
        directory: &Path,
        name: &str,
        initial: &str,
    ) -> Result<PathBuf> {
        self.create_from_template(templates::builtin(kind), directory, name, initial, None)
    }

    pub(crate) fn document_path(
        &self,
        kind: Kind,
        directory: &Path,
        name: &str,
    ) -> Result<PathBuf> {
        let mut path = directory.join(visible_path(name)?);
        if !is_markdown(&path) {
            path = append_md(&path);
        }
        ensure!(
            path.parent().and_then(wiki_root).is_none() || kind == Kind::Wiki,
            "Only wiki entries can be created inside wiki folders"
        );
        ensure!(
            !self.entries.contains_key(&path) && !self.folders.contains(&path),
            "{} already exists",
            path.display()
        );
        Ok(path)
    }

    pub(crate) fn prepare_document(
        &self,
        template: &Template,
        directory: &Path,
        name: &str,
        initial: &str,
    ) -> Result<(PathBuf, String)> {
        let kind = template.view.kind();
        let path = self.document_path(kind, directory, name)?;
        let mut text = template.start(&file_title(&path));
        if kind == Kind::Wiki
            && let Some(category) = path.parent().and_then(|folder| self.wiki_category(folder))
        {
            let at = metadata_line(&text, "Also known as")
                .map_or_else(|| wiki_prefix_end(&text), |(line, _)| line.end);
            let facts: String = category
                .facts
                .iter()
                .map(|name| format!("- **{name}** : \n"))
                .collect();
            if !facts.is_empty() {
                text.insert_str(at, &format!("\n{facts}"));
            }
        }
        if !initial.trim().is_empty() {
            append_line(&mut text, initial.trim_end());
        }
        let text = kind.preserve_at(&path, text);
        Ok((path, text))
    }

    pub(crate) fn create_from_template(
        &mut self,
        template: &Template,
        directory: &Path,
        name: &str,
        initial: &str,
        outline: Option<&Path>,
    ) -> Result<PathBuf> {
        let kind = template.view.kind();
        let (path, text) = self.prepare_document(template, directory, name, initial)?;
        if let Some(outline) = outline {
            ensure!(
                kind == Kind::Manuscript
                    && self
                        .entries
                        .get(outline)
                        .is_some_and(|entry| entry.kind == Kind::Outline),
                "Choose an existing outline"
            );
        }
        self.create_file(&path, text)?;
        if let Some(outline) = outline
            && let Err(error) = self.link_manuscript_outline(&path, outline)
        {
            return self.recover_new_file(&path, error);
        }
        if kind == Kind::Wiki {
            self.wiki_folders.extend(
                path.ancestors()
                    .skip(1)
                    .take_while(|folder| wiki_root(folder).is_some())
                    .map(Path::to_owned),
            );
        }
        Ok(path)
    }

    pub fn create_wiki(&mut self, name: &str, description: &str) -> Result<PathBuf> {
        self.create_wiki_directory(Path::new("Wikis"), name, description)
    }

    pub fn create_wiki_category(
        &mut self,
        parent: &Path,
        name: &str,
        description: &str,
    ) -> Result<PathBuf> {
        ensure!(
            self.wiki_folders.contains(parent),
            "This wiki category no longer exists"
        );
        self.create_wiki_directory(parent, name, description)
    }

    fn create_wiki_directory(
        &mut self,
        parent: &Path,
        name: &str,
        description: &str,
    ) -> Result<PathBuf> {
        let name = visible_path(name)?;
        ensure!(name.components().count() == 1, "Enter one folder name");
        let category = WikiCategory {
            description: description.trim().to_owned(),
            facts: Vec::new(),
        };
        let metadata = (!category.description.is_empty())
            .then(|| toml::to_string(&category))
            .transpose()?;
        let path = parent.join(name);
        let absolute = self.safe_file(&path, true)?;
        fs::create_dir(&absolute).with_context(|| format!("Create {}", absolute.display()))?;
        if let Some(raw) = metadata {
            if let Err(error) = atomic_write(&absolute.join(WIKI_CATEGORY_FILE), &raw, None) {
                fs::remove_dir(&absolute).with_context(|| {
                    format!("{error:#}. Could not remove {}", absolute.display())
                })?;
                return Err(error);
            }
            self.wiki_categories.insert(path.clone(), (category, raw));
        }
        self.folders.extend(path.ancestors().map(Path::to_owned));
        self.wiki_folders.insert(path.clone());
        Ok(path)
    }

    pub fn wikis(&self) -> impl Iterator<Item = &PathBuf> {
        self.wiki_folders
            .iter()
            .filter(|path| wiki_root(path).as_ref() == Some(path))
    }

    pub fn aliases(&self, path: &Path) -> impl Iterator<Item = String> + '_ {
        self.entries
            .get(path)
            .into_iter()
            .flat_map(|entry| wiki_aliases(&entry.text))
    }

    pub fn saved_tags(&self, path: &Path) -> Vec<String> {
        metadata(&self.entries[path].text, "Tags")
            .split(',')
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .map(|tag| tag.trim_start_matches('#').to_owned())
            .collect()
    }

    pub fn tags(&self, path: &Path) -> Vec<String> {
        static TAG: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?:^|[\s(])#([\pL\pN][\pL\pN_/-]*)").unwrap());
        let source = &self.entries[path].text;
        let mut tags = self.saved_tags(path);
        let mut seen: HashSet<_> = tags.iter().map(|tag| tag.to_lowercase()).collect();
        let mut skip: usize = 0;
        for (event, span) in markdown(source) {
            match event {
                Event::Start(Tag::CodeBlock(_) | Tag::Link { .. } | Tag::Image { .. }) => skip += 1,
                Event::End(TagEnd::CodeBlock | TagEnd::Link | TagEnd::Image) => {
                    skip = skip.saturating_sub(1)
                }
                Event::Text(_) if skip == 0 => {
                    for tag in TAG
                        .captures_iter(&source[span])
                        .filter_map(|capture| capture.get(1))
                    {
                        let name = tag.as_str();
                        if seen.insert(name.to_lowercase()) {
                            tags.push(name.to_owned());
                        }
                    }
                }
                _ => {}
            }
        }
        tags
    }

    pub fn wiki_category(&self, folder: &Path) -> Option<&WikiCategory> {
        self.wiki_categories
            .get(folder)
            .map(|(category, _)| category)
    }

    pub fn save_wiki_category(&mut self, folder: &Path, category: WikiCategory) -> Result<()> {
        ensure!(
            self.wiki_folders.contains(folder),
            "The wiki category is missing"
        );
        let path = self.safe_file(&folder.join(WIKI_CATEGORY_FILE), false)?;
        let raw = toml::to_string(&category)?;
        let expected = self
            .wiki_categories
            .get(folder)
            .map(|(_, raw)| raw.as_str());
        atomic_write(&path, &raw, expected)?;
        self.wiki_categories
            .insert(folder.to_owned(), (category, raw));
        Ok(())
    }

    pub fn wiki_fact_target(&self, path: &Path, value: &str) -> Option<PathBuf> {
        let target = self
            .resolve(path, value.trim(), true)
            .filter(|target| self.entries[target].kind == Kind::Wiki && target != path);
        target.or_else(|| {
            self.mentions(path, value).into_iter().find_map(|mention| {
                (mention.target != path && self.entries[&mention.target].kind == Kind::Wiki)
                    .then_some(mention.target)
            })
        })
    }

    pub fn set_wiki_fact(
        &mut self,
        path: &Path,
        index: Option<usize>,
        input: Option<&str>,
    ) -> Result<()> {
        let saved = self.entries.get(path).context("The wiki page is missing")?;
        ensure!(saved.kind == Kind::Wiki, "Choose a wiki entry");
        let source = &saved.text;
        let facts = wiki_facts(source);
        let mut updated = source.clone();
        let newline = if source.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        if let Some(index) = index {
            let fact = facts.get(index).context("The fact has changed")?;
            let replacement = input.map_or(String::new(), |value| {
                format!("- **{}** : {}{newline}", fact.name, value.trim())
            });
            updated.replace_range(fact.span.clone(), &replacement);
        } else if let Some(input) = input {
            let (name, value) = input.split_once(':').unwrap_or((input, ""));
            let name = wiki_fact_name(name)?;
            ensure!(
                !facts
                    .iter()
                    .any(|fact| fact.name.eq_ignore_ascii_case(name)),
                "That fact already exists"
            );
            let at = facts
                .last()
                .map_or_else(|| wiki_prefix_end(source), |fact| fact.span.end);
            let separator = if at > 0 && !source[..at].ends_with('\n') {
                newline
            } else {
                ""
            };
            updated.insert_str(
                at,
                &format!(
                    "{separator}- **{name}** : {}{newline}{newline}",
                    value.trim()
                ),
            );
        }
        self.save(path, updated)
    }

    pub fn editor_text(&self, path: &Path, source: &str) -> String {
        if self.entries[path].kind == Kind::Wiki {
            let body = wiki_body(source);
            self.normalize_wiki_links(path, &body[wiki_editor_start(&body)..])
        } else {
            self.normalize_wiki_links(path, templates::without_binding(source))
        }
    }

    pub fn editor_prefix_len(&self, path: &Path) -> usize {
        let Some(entry) = self.entries.get(path) else {
            return 0;
        };
        if entry.kind == Kind::Wiki {
            let body = wiki_body(&entry.text);
            self.normalize_wiki_links(path, &body[..wiki_editor_start(&body)])
                .len()
        } else {
            templates::prefix_len(&entry.text)
        }
    }

    pub fn save_editor_text(&mut self, path: &Path, mut text: String) -> Result<()> {
        if self.entries[path].kind == Kind::Wiki {
            let source = &self.entries[path].text;
            let body = wiki_body(source);
            let header = &body[..wiki_editor_start(&body)];
            if !header.is_empty() && !header.ends_with('\n') && !text.is_empty() {
                text.insert_str(0, "\n\n");
            }
            text.insert_str(0, header);
            let entered: HashSet<_> = wiki_fields(&text)
                .into_iter()
                .map(|span| text[span].trim_end())
                .collect();
            let mut fields: Vec<_> = wiki_fields(source)
                .into_iter()
                .filter(|span| !entered.contains(source[span.clone()].trim_end()))
                .collect();
            if !fields.is_empty() {
                let at = wiki_prefix_end(&text);
                let newline = if source.contains("\r\n") {
                    "\r\n"
                } else {
                    "\n"
                };
                let separator = if at > 0 && !text[..at].ends_with('\n') {
                    newline
                } else {
                    ""
                };
                let alias = metadata_line(source, "Also known as").map(|(range, _)| range);
                fields.sort_by_key(|span| (Some(span) != alias.as_ref(), span.start));
                let header: String = fields
                    .into_iter()
                    .map(|span| format!("{}{newline}", source[span].trim_end_matches(['\r', '\n'])))
                    .collect();
                text.insert_str(at, &format!("{separator}{header}{newline}"));
            }
        } else {
            templates::restore_binding(&self.entries[path].text, &mut text);
        }
        self.save(path, text)
    }

    pub fn set_metadata(&mut self, path: &Path, aliases: bool, input: &str) -> Result<()> {
        let key = if aliases { "Also known as" } else { "Tags" };
        let mut source = self.entries[path].text.clone();
        let newline = if source.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let replacement = format!(
            "*{key}: {}*{newline}",
            input
                .split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        );
        let line = metadata_line(&source, key).map(|(range, _)| range);
        if let Some(range) = line {
            source.replace_range(range, &replacement);
        } else {
            let start = text_title_end(&source).max(frontmatter_end(&source));
            let offset = if source[start..].starts_with("# ") {
                source[start..]
                    .find('\n')
                    .map_or(source.len(), |at| start + at + 1)
            } else {
                start
            };
            let separator = if offset > 0 && !source[..offset].ends_with('\n') {
                newline
            } else {
                ""
            };
            source.insert_str(
                offset,
                &format!("{separator}{newline}{replacement}{newline}"),
            );
        }
        self.save(path, source)
    }

    pub fn store_image(&mut self, extension: &str, bytes: &[u8]) -> Result<PathBuf> {
        let attachments = Path::new("Attachments");
        let destination = self.safe_file(&attachments.join("image"), true)?;
        let mut file = tempfile::Builder::new()
            .prefix("image-")
            .suffix(&format!(".{extension}"))
            .tempfile_in(destination.parent().unwrap())?;
        file.write_all(bytes)?;
        let (_, path) = file.keep()?;
        self.folders.insert(attachments.to_owned());
        Ok(attachments.join(path.file_name().unwrap()))
    }

    pub fn image_link(from: &Path, image: &Path, alt: &str) -> String {
        format!(
            "!{}",
            markdown_link(alt, &explicit_relative_url(from, image))
        )
    }

    pub(crate) fn wiki_cover_path(&self, path: &Path) -> Option<PathBuf> {
        let (_, url) = wiki_cover_line(&self.entries.get(path)?.text)?;
        let decoded = percent_decode_str(url).decode_utf8().ok()?;
        normalized_join(path.parent()?, Path::new(decoded.as_ref()))
    }

    pub fn wiki_cover(&self, path: &Path) -> Option<PathBuf> {
        self.safe_file(&self.wiki_cover_path(path)?, false).ok()
    }

    pub fn set_wiki_cover(&mut self, path: &Path, extension: &str, bytes: &[u8]) -> Result<()> {
        ensure!(
            self.entries
                .get(path)
                .is_some_and(|entry| entry.kind == Kind::Wiki),
            "Open a wiki entry"
        );
        let asset = self.store_image(extension, bytes)?;
        let mut source = self.entries[path].text.clone();
        let newline = if source.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let url = explicit_relative_url(path, &asset);
        let line = format!("![Cover]({url} \"twome:cover\"){newline}");
        if let Some((span, _)) = wiki_cover_line(&source) {
            source.replace_range(span, &line);
        } else {
            let at = wiki_prefix_end(&source);
            let separator = if at > 0 && !source[..at].ends_with('\n') {
                newline
            } else {
                ""
            };
            source.insert_str(at, &format!("{separator}{line}{newline}"));
        }
        if let Err(error) = self.save(path, source) {
            let _ = fs::remove_file(self.root.join(asset));
            return Err(error);
        }
        Ok(())
    }

    pub fn remove_wiki_cover(&mut self, path: &Path) -> Result<()> {
        let entry = self
            .entries
            .get(path)
            .context("The wiki entry is missing")?;
        let (span, _) = wiki_cover_line(&entry.text).context("The entry has no cover")?;
        let mut source = entry.text.clone();
        let end = span.end + blank_separator(&source[span.end..]);
        source.replace_range(span.start..end, "");
        self.save(path, source)
    }

    pub(crate) fn outline_links_in(&self, path: &Path, source: &str) -> Vec<(Link, PathBuf)> {
        explicit_links(source)
            .into_iter()
            .filter_map(|link| {
                let target = self.resolve(path, &link.target, link.wiki)?;
                (self.entries[&target].kind == Kind::Text).then_some((link, target))
            })
            .collect()
    }

    pub(crate) fn create_file(&mut self, path: &Path, text: String) -> Result<()> {
        let absolute = self.safe_file(path, true)?;
        atomic_write(&absolute, &text, None)?;
        self.index_entry(path.to_owned(), text);
        self.folders
            .extend(path.ancestors().skip(1).map(Path::to_owned));
        if self.entries[path].kind == Kind::Wiki {
            self.index_wiki();
        }
        Ok(())
    }

    pub fn save(&mut self, path: &Path, text: String) -> Result<()> {
        let old = self
            .entries
            .get(path)
            .context("The file is no longer indexed")?;
        if old.text == text {
            return Ok(());
        }
        let was_wiki = old.kind == Kind::Wiki;
        let is_wiki = Kind::detect(path, &text) == Kind::Wiki;
        let wiki_names_changed = was_wiki != is_wiki
            || (is_wiki
                && (wiki_title(&text) != wiki_title(&old.text)
                    || text_title(&text) != text_title(&old.text)
                    || !wiki_aliases(&text).eq(wiki_aliases(&old.text))));
        let absolute = self.safe_file(path, false)?;
        atomic_write(&absolute, &text, Some(&old.text))?;
        self.index_entry(path.to_owned(), text);
        if wiki_names_changed {
            self.index_wiki();
        }
        Ok(())
    }

    pub fn chapter_folder(manuscript: &Path) -> &Path {
        let parent = manuscript.parent().unwrap_or(Path::new(""));
        if parent == Path::new(Kind::Manuscript.folder()) {
            Path::new(Kind::Text.folder())
        } else {
            parent
        }
    }

    pub fn create_chapter(
        &mut self,
        manuscript: &Path,
        folder: &Path,
        title: &str,
        initial: &str,
    ) -> Result<PathBuf> {
        let chapter = self.create_initialized(Kind::Text, folder, title, initial)?;
        if let Err(error) = self.attach(manuscript, &chapter) {
            return self.recover_new_file(&chapter, error);
        }
        Ok(chapter)
    }

    pub fn create_outline_chapter(
        &mut self,
        outline: &Path,
        row: usize,
        folder: &Path,
        title: &str,
        initial: &str,
    ) -> Result<PathBuf> {
        let chapter = self.create_initialized(Kind::Text, folder, title, initial)?;
        let result = (|| {
            let link = self.wikilink(outline, &chapter)?;
            let plan = Outline::read(self, outline);
            let text = plan.attach(&self.entries[outline].text, row, &link)?;
            self.save_outline(outline, text)
        })();
        if let Err(error) = result {
            return self.recover_new_file(&chapter, error);
        }
        Ok(chapter)
    }

    pub fn attach(&mut self, parent: &Path, child: &Path) -> Result<()> {
        ensure!(
            !self.is_export(parent),
            "Convert the exported manuscript to chapter links first"
        );

        let entry = self
            .entries
            .get(parent)
            .context("The parent file is missing")?;
        let child_entry = self
            .entries
            .get(child)
            .context("The linked file is missing")?;
        ensure!(parent != child, "A document cannot attach to itself");
        let link = self.wikilink(parent, child)?;
        let text = &entry.text;
        match (entry.kind, child_entry.kind) {
            (Kind::Manuscript, Kind::Text) => return self.attach_manuscript_chapter(parent, child),
            (Kind::Manuscript, Kind::Outline) => {
                return self.link_manuscript_outline(parent, child);
            }
            (Kind::Outline, Kind::Text) => {
                ensure!(
                    !self.outline_chapters(parent).contains(&child.to_owned()),
                    "This chapter is already in the outline"
                );
                let text = Outline::read(self, parent).add(text, None, &link)?;
                return self.save_outline(parent, text);
            }
            _ => bail!("These documents cannot be attached here"),
        }
    }

    fn chapter_change(&self, path: &Path, after: String) -> ChapterChange {
        ChapterChange {
            path: path.to_owned(),
            before: self.entries[path].text.clone(),
            after,
        }
    }

    fn save_chapter_changes(&mut self, changes: &[ChapterChange]) -> Result<()> {
        for (index, change) in changes.iter().enumerate() {
            if let Err(error) = self.save(&change.path, change.after.clone()) {
                for saved in changes[..index].iter().rev() {
                    self.save(&saved.path, saved.before.clone())
                        .with_context(|| {
                            format!("{error:#}. Could not restore {}", saved.path.display())
                        })?;
                }
                return Err(error);
            }
        }
        Ok(())
    }

    pub fn link_between(&self, from: &Path, to: &Path) -> Result<String> {
        let entry = self.entries.get(to).context("The linked file is missing")?;
        Ok(markdown_link(&entry.title, &relative_url(from, to)))
    }

    pub fn split_chapter(
        &mut self,
        manuscript: &Path,
        chapter: &Path,
        head: String,
        tail: String,
    ) -> Result<ChapterCreation> {
        if !self.is_export(manuscript) {
            self.materialize_chapters(manuscript)?;
        }
        let chapters = self.chapters(manuscript);
        let index = chapters
            .iter()
            .position(|item| item.path.as_deref() == Some(chapter))
            .context("The chapter is no longer linked from the manuscript")?;
        let folder = chapter.parent().unwrap_or(Path::new(""));
        let mut number = index + 2;
        let (title, new_path) = loop {
            let title = format!("Chapter {number}");
            let path = folder.join(format!("{title}.md"));
            if self.chapter_path_available(&path) {
                break (title, path);
            }
            number += 1;
        };

        let mut changes = if chapters[index].line.is_empty() {
            let outline = self
                .outline(manuscript)
                .context("Convert the exported manuscript to chapter links first")?;
            let structure = Outline::read(self, &outline);
            let row = structure
                .chapter_row(chapter)
                .context("The chapter has no row in the linked outline")?;
            let source = &self.entries[&outline].text;
            let link = full_wikilink(&outline, &new_path, &title);
            let updated = structure.add_after(source, row, &format!("{title} {link}"))?;
            vec![self.chapter_change(&outline, updated)]
        } else {
            let mut source = self.entries[manuscript].text.clone();
            let mut changes = Vec::new();
            for outline in self.outlines(manuscript) {
                let (change, _) = self.attach_chapter_to_outline(&outline, &new_path, &title)?;
                changes.push(change);
            }
            let link = full_wikilink(manuscript, &new_path, &title);
            insert_chapter_after_line(&mut source, chapters[index].line.clone(), &link);
            changes.push(self.chapter_change(manuscript, source));
            changes
        };
        changes.push(self.chapter_change(chapter, head.clone()));
        self.create_linked_chapter(&changes, &new_path, tail.clone())?;
        changes.rotate_right(1);
        changes[0].before = format!("{head}{tail}");
        Ok(ChapterCreation {
            path: new_path,
            changes,
            text: tail,
        })
    }

    pub fn undo_chapter_creation(&mut self, creation: &ChapterCreation) -> Result<()> {
        self.unchanged_file(&creation.path, &creation.text)?;
        for change in &creation.changes {
            self.unchanged_file(&change.path, &change.after)?;
        }
        ensure!(
            !self.entries.iter().any(|(path, entry)| {
                !creation.touches(path)
                    && entry.links.iter().any(|link| {
                        self.resolve_link(path, link).as_deref() == Some(creation.path.as_path())
                    })
            }),
            "The new chapter is linked from another document"
        );
        for (index, change) in creation.changes.iter().enumerate() {
            if let Err(error) = self.save(&change.path, change.before.clone()) {
                return self.rollback_chapter_undo(&creation.changes[..index], error);
            }
        }
        if let Err(error) = self
            .unchanged_file(&creation.path, &creation.text)
            .and_then(|path| fs::remove_file(path).map_err(Into::into))
        {
            return self.rollback_chapter_undo(&creation.changes, error);
        }
        if self
            .entries
            .remove(&creation.path)
            .is_some_and(|entry| entry.kind == Kind::Wiki)
        {
            self.index_wiki();
        }
        Ok(())
    }

    pub fn redo_chapter_creation(&mut self, creation: &ChapterCreation) -> Result<()> {
        for change in &creation.changes {
            self.unchanged_file(&change.path, &change.before)?;
        }
        self.create_linked_chapter(&creation.changes, &creation.path, creation.text.clone())
    }

    pub fn remove_manuscript_chapter(
        &mut self,
        book: &Path,
        chapter: &Path,
    ) -> Result<ChapterListEdit> {
        ensure!(
            !self.is_export(book),
            "Convert the manuscript to chapter links first"
        );
        self.materialize_chapters(book)?;
        let book_source = &self.entries[book].text;
        let mut updated = book_source.clone();
        for item in self.explicit_chapters(book).into_iter().rev() {
            if item.path.as_deref() == Some(chapter) {
                updated.replace_range(item.line, "");
            }
        }
        let mut changes = Vec::new();
        if updated != *book_source {
            changes.push(self.chapter_change(book, updated));
        }
        ensure!(
            !changes.is_empty(),
            "This chapter is no longer in the manuscript"
        );
        self.save_chapter_changes(&changes)?;
        Ok(ChapterListEdit { changes })
    }

    pub fn apply_chapter_list_edit(&mut self, edit: &ChapterListEdit, redo: bool) -> Result<()> {
        if redo {
            for change in &edit.changes {
                self.unchanged_file(&change.path, &change.before)?;
            }
            self.save_chapter_changes(&edit.changes)
        } else {
            let mut changes = Vec::new();
            for change in &edit.changes {
                self.unchanged_file(&change.path, &change.after)?;
                changes.push(self.chapter_change(&change.path, change.before.clone()));
            }
            self.save_chapter_changes(&changes)
        }
    }

    fn unchanged_file(&self, path: &Path, expected: &str) -> Result<PathBuf> {
        let absolute = self.safe_file(path, false)?;
        ensure!(
            self.entries
                .get(path)
                .is_some_and(|entry| entry.text == expected)
                && fs::symlink_metadata(&absolute)?.is_file()
                && fs::read_to_string(&absolute)? == expected,
            "{} changed since the operation started",
            path.display()
        );
        Ok(absolute)
    }

    fn rollback_chapter_undo(
        &mut self,
        changes: &[ChapterChange],
        error: anyhow::Error,
    ) -> Result<()> {
        for change in changes.iter().rev() {
            self.save(&change.path, change.after.clone())
                .with_context(|| {
                    format!("{error:#}. Could not restore {}", change.path.display())
                })?;
        }
        Err(error)
    }

    fn chapter_path_available(&self, path: &Path) -> bool {
        !self.entries.contains_key(path) && !self.root.join(path).exists()
    }

    fn create_linked_chapter(
        &mut self,
        changes: &[ChapterChange],
        path: &Path,
        text: String,
    ) -> Result<()> {
        self.create_file(path, text)?;
        if let Err(error) = self.save_chapter_changes(changes) {
            if changes
                .iter()
                .any(|change| self.entries[&change.path].text != change.before)
            {
                return Err(error.context(format!(
                    "The new chapter was retained at {}",
                    path.display()
                )));
            }
            return self.recover_new_file(path, error);
        }
        Ok(())
    }

    fn recover_new_file<T>(&mut self, path: &Path, error: anyhow::Error) -> Result<T> {
        let cleanup = (|| {
            let absolute = self.safe_file(path, false)?;
            ensure!(
                fs::read_to_string(&absolute)? == self.entries[path].text,
                "The new file was changed"
            );
            fs::remove_file(absolute)?;
            self.entries.remove(path);
            self.invalidate_references();
            Ok::<_, anyhow::Error>(())
        })();
        if let Err(cleanup) = cleanup {
            bail!(
                "{error:#}. Could not remove {}: {cleanup:#}",
                path.display()
            );
        }
        Err(error)
    }

    fn safe_file(&self, path: &Path, create_parent: bool) -> Result<PathBuf> {
        let create_parent = create_parent || self.scratch.is_some();
        let parent = path.parent().context("Missing file folder")?;
        let mut folder = self.root.clone();
        for part in parent.components() {
            let Component::Normal(part) = part else {
                bail!("Invalid file path")
            };
            folder.push(part);
            match fs::symlink_metadata(&folder) {
                Ok(metadata) => ensure!(
                    metadata.is_dir() && !metadata.is_symlink(),
                    "Unsafe folder {}",
                    folder.display()
                ),
                Err(error) if create_parent && error.kind() == ErrorKind::NotFound => {
                    fs::create_dir(&folder)
                        .with_context(|| format!("Create {}", folder.display()))?
                }
                Err(error) => {
                    return Err(error).with_context(|| format!("Open {}", folder.display()));
                }
            }
        }
        let absolute = folder.join(path.file_name().context("Missing file name")?);
        // Materialize only the originals a structural edit touches. The live
        // editor's working copies, including unsent changes, stay independent.
        if self.scratch.is_some()
            && let Some(entry) = self.entries.get(path)
            && !absolute.try_exists()?
        {
            fs::write(&absolute, &entry.text)?;
        }
        Ok(absolute)
    }
}

pub fn wiki_root(path: &Path) -> Option<PathBuf> {
    let mut pieces = path.components();
    let first = pieces.next()?.as_os_str();
    let mut root = PathBuf::from(first);
    if first.eq_ignore_ascii_case("wikis") {
        root.push(pieces.next()?.as_os_str());
    } else if !first.eq_ignore_ascii_case("wiki") {
        return None;
    }
    Some(root)
}

// Paths written into Markdown and synced sessions always use forward slashes.
// On Unix a literal backslash is a valid part of a filename.
pub(crate) fn portable_path(path: &Path) -> std::borrow::Cow<'_, str> {
    let text = path.to_string_lossy();
    if cfg!(windows) && text.contains('\\') {
        return text.replace('\\', "/").into();
    }
    text
}

pub(crate) fn visible_path(name: &str) -> Result<&Path> {
    let name = name.trim();
    ensure!(!name.is_empty(), "Enter a name");
    let path = Path::new(name);
    ensure!(
        path.components()
            .all(|part| matches!(part, Component::Normal(_)))
            && !name
                .split(std::path::is_separator)
                .any(|part| part.starts_with('.') || part.is_empty())
            && !name.chars().any(char::is_control),
        "Use visible names inside the vault"
    );
    Ok(path)
}

fn atomic_write(path: &Path, text: &str, expected: Option<&str>) -> Result<()> {
    write_file(path, text, expected, None)
}

fn write_file(
    path: &Path,
    text: &str,
    expected: Option<&str>,
    permissions: Option<&fs::Permissions>,
) -> Result<()> {
    let write = || -> Result<()> {
        let mut temporary =
            tempfile::NamedTempFile::new_in(path.parent().context("Missing parent folder")?)?;
        temporary.write_all(text.as_bytes())?;
        if let Some(expected) = expected {
            let metadata = fs::symlink_metadata(path)?;
            ensure!(
                metadata.is_file() && !metadata.is_symlink(),
                "The original is no longer a regular file"
            );
            ensure!(
                fs::read_to_string(path)? == expected,
                "The file changed outside Twome. Your edits are still in the editor"
            );
            temporary
                .as_file()
                .set_permissions(metadata.permissions())?;
            temporary.as_file().sync_all()?;
            temporary.persist(path)?;
        } else {
            if let Some(permissions) = permissions {
                temporary.as_file().set_permissions(permissions.clone())?;
            }
            temporary.as_file().sync_all()?;
            temporary.persist_noclobber(path)?;
        }
        Ok(())
    };
    write().with_context(|| format!("Save {}", path.display()))
}

pub(crate) fn markdown(text: &str) -> impl Iterator<Item = (Event<'_>, Range<usize>)> {
    Parser::new_ext(
        text,
        Options::ENABLE_WIKILINKS
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TABLES
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_HEADING_ATTRIBUTES,
    )
    .into_offset_iter()
}

pub(crate) fn written_links(text: &str) -> Vec<Link> {
    let in_math = math_intersections(text);
    let mut links = Vec::new();
    let mut current: Option<Link> = None;
    for (event, span) in markdown(text) {
        match event {
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                ..
            }) if !in_math(span.start..span.start + 1) => {
                current = Some(Link {
                    label_span: span.start..span.start,
                    span,
                    target: dest_url.into_string(),
                    label: String::new(),
                    wiki: matches!(link_type, LinkType::WikiLink { .. }),
                });
            }
            Event::Text(text) | Event::Code(text) => {
                if let Some(link) = &mut current {
                    if link.label_span.is_empty() {
                        link.label_span.start = span.start;
                    }
                    link.label_span.end = span.end;
                    link.label.push_str(&text);
                }
            }
            Event::End(TagEnd::Link) => links.extend(current.take()),
            _ => {}
        }
    }
    links
}

pub(crate) fn math_spans(source: &str) -> Vec<Range<usize>> {
    fn collect(node: &Node, spans: &mut Vec<Range<usize>>) {
        if matches!(node, Node::InlineMath(_) | Node::Math(_)) {
            spans.push(node.position().clone());
        }
        for child in node.children().into_iter().flatten() {
            collect(child, spans);
        }
    }

    let mut spans = Vec::new();
    if source.contains('$') || source.contains(r"\(") || source.contains(r"\[") {
        collect(&markdown_tree(source), &mut spans);
    }
    spans
}

fn math_intersections(text: &str) -> impl Fn(Range<usize>) -> bool {
    let formulas = OnceCell::new();
    move |span| {
        let formulas = formulas.get_or_init(|| math_spans(text));
        let next = formulas.partition_point(|formula| formula.end <= span.start);
        formulas
            .get(next)
            .is_some_and(|formula| formula.start < span.end)
    }
}

fn explicit_links(text: &str) -> Vec<Link> {
    let mut links = written_links(text);
    links.extend(legacy_outline_links(text));
    links.sort_by_key(|link| link.span.start);
    links
}

fn legacy_outline_links(text: &str) -> impl Iterator<Item = Link> + '_ {
    static ATTACHMENT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?m)^[ \t]*[-*][ \t]+(→[ \t]+(.+?)[ \t]+\(text file\))[ \t]*\r?$").unwrap()
    });
    ATTACHMENT.captures_iter(text).filter_map(|captures| {
        let span = captures.get(1)?.range();
        let label = captures.get(2)?.as_str().to_owned();
        Some(Link {
            label_span: span.clone(),
            span,
            target: label.clone(),
            label,
            wiki: true,
        })
    })
}

pub fn wiki_title(text: &str) -> Option<String> {
    text.lines()
        .find_map(|line| line.strip_prefix("# ").map(str::trim))
        .filter(|title| !title.is_empty())
        .map(str::to_owned)
}

fn outline_field(text: &str) -> Option<Range<usize>> {
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        if let Some((key, _)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case("outline")
        {
            return Some(start..start + line.trim_end_matches(['\r', '\n']).len());
        }
    }
    None
}

fn set_outline_field(source: &mut String, link: &str) {
    let line = format!("outline = {link}");
    if let Some(range) = outline_field(source) {
        source.replace_range(range, &line);
    } else {
        append_line(source, &line);
    }
}

fn chapter_list_prefix(line: &str) -> Option<&str> {
    let item = line.trim_start_matches([' ', '\t']);
    let end = item.find([' ', '\t'])?;
    let marker = &item[..end];
    (matches!(marker, "-" | "+" | "*")
        || marker
            .strip_suffix(['.', ')'])
            .is_some_and(|value| value.parse::<usize>().is_ok()))
    .then(|| &line[..line.len() - item.len() + end + 1])
}

fn append_chapter(source: &mut String, link: &str) {
    let count = source
        .lines()
        .filter(|line| chapter_list_prefix(line).is_some())
        .count();
    if count == 0 && !source.ends_with("\n\n") {
        append_line(source, "");
    }
    append_line(source, &format!("{}. {link}", count + 1));
}

fn insert_manuscript_link(text: &mut String, link: &str) {
    if section(text, "Chapters").is_some() {
        insert_in_section(text, "Chapters", &format!("- {link}"));
    } else {
        append_chapter(text, link);
    }
}

fn insert_chapter_after_line(source: &mut String, line: Range<usize>, link: &str) {
    let prefix = chapter_list_prefix(&source[line.clone()]).unwrap_or("- ");
    let newline = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let separator = if source[..line.end].ends_with('\n') {
        ""
    } else {
        newline
    };
    source.insert_str(line.end, &format!("{separator}{prefix}{link}{newline}"));
}

fn with_document_title(source: &str, title: &str) -> String {
    let mut text = source.to_owned();
    let newline = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let encoded = utf8_percent_encode(title, TITLE_ESCAPES);
    let line = format!("{TEXT_TITLE}{encoded} -->{newline}");
    if let Some((range, _)) = text_title_line(source) {
        text.replace_range(range, &line);
    } else {
        let start = title_start(source);
        let separator = if start > 0 && !source[..start].ends_with('\n') {
            newline
        } else {
            ""
        };
        text.insert_str(start, &format!("{separator}{line}{newline}"));
    }
    text
}

fn title_start(text: &str) -> usize {
    let prefix = templates::prefix_len(text);
    prefix + frontmatter_end(&text[prefix..])
}

fn text_title_line(text: &str) -> Option<(Range<usize>, &str)> {
    let start = title_start(text);
    let line = text[start..].split_inclusive('\n').next()?;
    let value = line
        .trim_end()
        .strip_prefix(TEXT_TITLE)?
        .strip_suffix(" -->")?;
    Some((start..start + line.len(), value))
}

fn text_title(text: &str) -> Option<String> {
    let (_, title) = text_title_line(text)?;
    percent_decode_str(title)
        .decode_utf8()
        .ok()
        .map(|title| title.into_owned())
}

pub fn text_title_end(text: &str) -> usize {
    text_title_line(text).map_or_else(
        || templates::prefix_len(text),
        |(range, _)| text.len() - text[range.end..].trim_start_matches(['\r', '\n']).len(),
    )
}

pub(crate) fn body_without_title<'a>(text: &'a str, titles: &[&str]) -> &'a str {
    let text = &text[text_title_end(text)..];
    if let Some((heading, body)) = text.split_once('\n')
        && heading
            .trim_end()
            .strip_prefix("# ")
            .is_some_and(|heading| {
                titles
                    .iter()
                    .any(|title| heading.eq_ignore_ascii_case(title))
            })
    {
        return body.trim_start_matches(['\n', '\r']);
    }
    text
}

pub fn word_count(path: &Path, title: &str, text: &str) -> usize {
    let source = templates::without_binding(text);
    body_without_title(source, &[title, &file_title(path)])
        .split_whitespace()
        .count()
}

fn full_wikilink(from: &Path, to: &Path, title: &str) -> String {
    let relative = relative_path(from, to);
    let target = portable_path(&relative);
    if !target.contains(['[', ']', '|', '#']) && !title.contains(['[', ']', '|', '#']) {
        let prefix = if target.starts_with("../") { "" } else { "./" };
        format!("[[{prefix}{target}|{title}]]")
    } else {
        markdown_link(title, &explicit_relative_url(from, to))
    }
}

pub(crate) fn explicit_relative_url(from: &Path, to: &Path) -> String {
    let url = relative_url(from, to);
    if url.starts_with("../") {
        url
    } else {
        format!("./{url}")
    }
}

fn frontmatter_end(text: &str) -> usize {
    let mut lines = text.split_inclusive('\n');
    let Some(first) = lines.next().filter(|line| line.trim_end() == "---") else {
        return 0;
    };
    let mut offset = first.len();
    for line in lines {
        offset += line.len();
        if line.trim_end() == "---" {
            return offset;
        }
    }
    0
}

pub fn wiki_fact_name(name: &str) -> Result<&str> {
    let name = name.trim();
    ensure!(
        !name.is_empty() && !name.contains(['*', ':', '\n', '\r']),
        "Enter a fact name without a colon or asterisk"
    );
    Ok(name)
}

// Category facts are top-level definitions in the entry header.
static WIKI_FACT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[-*+] +\*\*([^*:]+?)(?::\*\*|\*\* *:) *(.*)$").unwrap());

pub fn wiki_facts(source: &str) -> Vec<WikiFact<'_>> {
    let mut at = wiki_prefix_end(source);
    let mut facts = Vec::new();
    for line in source[at..].split_inclusive('\n') {
        let start = at;
        at += line.len();
        let content = line.trim_end();
        if content.is_empty()
            || content == "<!-- twome: wiki -->"
            || metadata_line(content, "Also known as").is_some()
            || metadata_line(content, "Tags").is_some()
            || wiki_cover_url(content).is_some()
        {
            continue;
        }
        let Some(parts) = WIKI_FACT.captures(content) else {
            break;
        };
        facts.push(WikiFact {
            name: parts.get(1).unwrap().as_str().trim(),
            value: parts.get(2).unwrap().as_str().trim(),
            span: start..at,
        });
    }
    facts
}

fn wiki_prefix_end(source: &str) -> usize {
    let mut at = text_title_end(source).max(frontmatter_end(source));
    for line in source[at..].split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("# ") || trimmed == "<!-- twome: wiki -->" {
            at += line.len();
        } else {
            break;
        }
    }
    at
}

// The entry title and Twome's metadata are displayed above the body editor.
fn wiki_editor_start(body: &str) -> usize {
    let mut end = text_title_line(body).map_or_else(|| frontmatter_end(body), |(line, _)| line.end);
    let mut at = end;
    let mut title = false;
    for line in body[at..].split_inclusive('\n') {
        at += line.len();
        if !title && line.starts_with("# ") {
            title = true;
            end = at;
        } else if line.trim() == "<!-- twome: wiki -->" {
            end = at;
        } else if !line.trim_end_matches(['\r', '\n']).is_empty() {
            break;
        }
    }
    // Consume the header's one structural separator; additional lines belong to the draft.
    end + if end > 0 {
        blank_separator(&body[end..])
    } else {
        0
    }
}

fn blank_separator(text: &str) -> usize {
    if text.starts_with("\r\n") {
        2
    } else {
        usize::from(text.starts_with('\n'))
    }
}

fn wiki_fields(source: &str) -> Vec<Range<usize>> {
    let mut fields: Vec<_> = wiki_facts(source)
        .into_iter()
        .map(|fact| fact.span)
        .collect();
    fields.extend(
        ["Also known as", "Tags"]
            .into_iter()
            .filter_map(|key| metadata_line(source, key).map(|(span, _)| span)),
    );
    fields.extend(wiki_cover_line(source).map(|(range, _)| range));
    fields.sort_unstable_by_key(|range| range.start);
    fields
}

fn wiki_cover_url(line: &str) -> Option<&str> {
    line.trim_end()
        .strip_prefix("![Cover](")?
        .strip_suffix(" \"twome:cover\")")
}

fn wiki_cover_line(source: &str) -> Option<(Range<usize>, &str)> {
    let mut at = wiki_prefix_end(source);
    for line in source[at..].split_inclusive('\n') {
        let start = at;
        at += line.len();
        if let Some(url) = wiki_cover_url(line) {
            return Some((start..at, url));
        }
        if !line.trim().is_empty()
            && metadata_line(line, "Also known as").is_none()
            && metadata_line(line, "Tags").is_none()
            && !WIKI_FACT.is_match(line.trim_end())
        {
            break;
        }
    }
    None
}

pub fn wiki_body(source: &str) -> String {
    let fields = wiki_fields(source);
    let mut body = source.to_owned();
    for span in fields.into_iter().rev() {
        let end = span.end + blank_separator(&body[span.end..]);
        body.replace_range(span.start..end, "");
    }
    body
}

fn metadata_line<'a>(text: &'a str, key: &str) -> Option<(Range<usize>, &'a str)> {
    let mut offset = frontmatter_end(text);
    for line in text[offset..].split_inclusive('\n').take(18) {
        let range = offset..offset + line.len();
        offset = range.end;
        let clean = line.trim().trim_matches('*').trim();
        if let Some((label, value)) = clean.split_once(':')
            && label.trim_matches('*').trim().eq_ignore_ascii_case(key)
        {
            return Some((range, value.trim_matches('*').trim()));
        }
    }
    None
}

fn metadata<'a>(text: &'a str, key: &str) -> &'a str {
    metadata_line(text, key).map_or("", |(_, value)| value)
}

fn wiki_aliases(text: &str) -> impl Iterator<Item = String> + '_ {
    metadata(text, "Also known as")
        .split(',')
        .map(str::trim)
        .filter(|alias| !alias.is_empty())
        .map(str::to_owned)
}

pub(crate) fn reference_label_span(text: &str, span: Range<usize>) -> Range<usize> {
    let written = &text[span.clone()];
    if let Some(inner) = written
        .strip_prefix("[[")
        .and_then(|text| text.strip_suffix("]]"))
    {
        let start = inner
            .rsplit_once('|')
            .map_or(2, |(target, _)| 3 + target.len());
        return span.start + start..span.end - 2;
    }
    span
}

fn wiki_label(source: &str) -> &str {
    let inner = source
        .strip_prefix("[[")
        .and_then(|source| source.strip_suffix("]]"))
        .unwrap_or(source);
    inner.rsplit_once('|').map_or(inner, |(_, label)| label)
}

fn section(text: &str, name: &str) -> Option<Range<usize>> {
    use pulldown_cmark::HeadingLevel;
    let mut start = None;
    let mut heading = None;
    for (event, span) in markdown(text) {
        match event {
            Event::Start(Tag::Heading {
                level: HeadingLevel::H1 | HeadingLevel::H2,
                ..
            }) => {
                if let Some(start) = start {
                    return Some(start..span.start);
                }
                heading = Some(span);
            }
            Event::End(TagEnd::Heading(HeadingLevel::H1 | HeadingLevel::H2)) => {
                if let Some(range) = heading.take() {
                    let line = text[range.clone()].trim();
                    if line.strip_prefix("## ").is_some_and(|label| {
                        label
                            .trim_end_matches('#')
                            .trim()
                            .eq_ignore_ascii_case(name)
                    }) {
                        start = Some(range.end);
                    }
                }
            }
            _ => {}
        }
    }
    start.map(|start| start..text.len())
}

fn append_line(text: &mut String, line: &str) {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(line);
    text.push('\n');
}

fn insert_in_section(text: &mut String, name: &str, line: &str) {
    if let Some(range) = section(text, name) {
        let end = range.start + text[range.clone()].trim_end_matches(['\r', '\n']).len();
        let leading = if text[..end].ends_with('\n') {
            ""
        } else {
            "\n"
        };
        let trailing = if end < range.end { "" } else { "\n" };
        text.insert_str(end, &format!("{leading}{line}{trailing}"));
    } else {
        append_line(text, &format!("\n## {name}\n\n{line}"));
    }
}

pub(crate) fn normalized_join(base: &Path, path: &Path) -> Option<PathBuf> {
    let mut result = base.to_owned();
    for part in path.components() {
        match part {
            Component::Normal(name) => result.push(name),
            Component::CurDir => {}
            Component::ParentDir if result.pop() => {}
            _ => return None,
        }
    }
    Some(result)
}

pub fn file_title(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

pub(crate) fn is_markdown(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
}

fn numbered_snapshot(path: &Path) -> Option<(usize, String)> {
    let name = file_title(path);
    let (number, title) = name.split_once(' ')?;
    Some((number.parse().ok()?, title.to_owned()))
}

fn byok_snapshot_folder(source: &str) -> Option<PathBuf> {
    let folder = source.lines().find_map(|line| {
        line.trim()
            .strip_prefix(BYOK_SNAPSHOTS)?
            .strip_suffix(" -->")
    })?;
    let decoded = percent_decode_str(folder).decode_utf8().ok()?;
    Some(visible_path(&decoded).ok()?.to_owned())
}

fn append_md(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".md");
    name.into()
}

fn relative_path(from: &Path, to: &Path) -> PathBuf {
    let base: Vec<_> = from
        .parent()
        .unwrap_or(Path::new(""))
        .components()
        .collect();
    let target: Vec<_> = to.components().collect();
    let common = base
        .iter()
        .zip(&target)
        .take_while(|(left, right)| left == right)
        .count();
    let mut relative = PathBuf::new();
    for _ in common..base.len() {
        relative.push("..");
    }
    for part in &target[common..] {
        relative.push(part.as_os_str());
    }
    relative
}

fn relative_url(from: &Path, to: &Path) -> String {
    relative_path(from, to)
        .components()
        .map(|part| {
            if part == Component::ParentDir {
                "..".to_owned()
            } else {
                utf8_percent_encode(&part.as_os_str().to_string_lossy(), NON_ALPHANUMERIC)
                    .to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

pub(crate) fn markdown_link(label: &str, url: &str) -> String {
    let mut safe = String::new();
    for character in label.chars() {
        if matches!(
            character,
            '\\' | '[' | ']' | '*' | '_' | '`' | '<' | '>' | '&'
        ) {
            safe.push('\\');
        }
        safe.push(character);
    }
    format!("[{safe}]({url})")
}

const INTERNAL_URL: &str = "twome:";
const AUTOMATIC_MENTION_URL: &str = "twome:mention/";

pub(crate) fn is_automatic_mention(url: &str) -> bool {
    url.starts_with(AUTOMATIC_MENTION_URL)
}

pub fn internal_path(url: &str) -> Option<PathBuf> {
    let wrapped = url
        .strip_prefix(AUTOMATIC_MENTION_URL)
        .or_else(|| url.strip_prefix(INTERNAL_URL))?;
    let path = percent_decode_str(wrapped).decode_utf8().ok()?;
    Some(PathBuf::from(path.as_ref()))
}

fn ranges_overlap(left: &Range<usize>, right: &Range<usize>) -> bool {
    left.start < right.end && right.start < left.end
}

fn word_char(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wiki_links_use_portable_paths_across_folders() {
        let from = Path::new("Manuscripts").join("Novel.md");
        let to = Path::new("Texts").join("Act I").join("Dawn.md");
        assert_eq!(
            full_wikilink(&from, &to, "Dawn"),
            "[[../Texts/Act I/Dawn.md|Dawn]]"
        );
        assert!(
            visible_path(&format!("Texts{}{}", std::path::MAIN_SEPARATOR, ".private")).is_err()
        );
    }

    #[test]
    fn manuscript_uses_readable_titles_for_bare_paths_and_preserves_aliases() {
        let directory = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(directory.path()).unwrap();
        let book = vault.create(Kind::Manuscript, "Book").unwrap();
        vault.create(Kind::Text, "First Light").unwrap();
        vault.create(Kind::Text, "Arrival").unwrap();
        let source = "## Chapters\n- [[../Texts/First Light.md]]\n- [[../Texts/Arrival.md|Dawn]]\n- [[../Texts/Lost.md]]\n";
        let chapters = vault.explicit_chapters_in(&book, source);
        assert_eq!(chapters[0].title, "First Light");
        assert_eq!(chapters[1].title, "Dawn");
        assert_eq!(chapters[2].title, "../Texts/Lost.md");
        assert!(chapters[2].path.is_none());
    }

    #[test]
    fn wiki_prose_saves_keep_the_reference_index_and_offset_map() {
        let directory = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(directory.path()).unwrap();
        let page = vault.create(Kind::Wiki, "Draft").unwrap();
        let first = vault.create(Kind::Wiki, "Oak").unwrap();
        let second = vault.create(Kind::Wiki, "Willow").unwrap();
        let source = "\n\nRead [[Oak]] and then Willow.\n\nAnother paragraph.";
        vault.set_metadata(&page, true, "Notes").unwrap();
        let revision = vault.reference_revision.clone();
        vault.save_editor_text(&page, source.into()).unwrap();
        assert_eq!(vault.editor_text(&page, &vault.entries[&page].text), source);
        assert!(Rc::ptr_eq(&revision, &vault.reference_revision));
        assert_eq!(vault.resolve(&page, "Oak", true), Some(first.clone()));
        assert_eq!(vault.resolve(&page, "Willow", true), Some(second.clone()));

        let (rendered, offset) = vault.reading_markdown_with_offsets(&page, source);
        for (markup, original) in [("[Oak]", "Oak"), ("[Willow]", "Willow")] {
            assert_eq!(
                offset(rendered.find(markup).unwrap() + 1),
                source.find(original).unwrap()
            );
        }
        assert_eq!(
            offset(rendered.find("Another").unwrap()),
            source.find("Another").unwrap()
        );

        assert!(vault.relations(&first, 1).is_empty());
        assert_eq!(vault.relations(&second, 1), [page.clone()]);
        assert!(vault.wiki_mentions.borrow().contains_key(&page));
        vault
            .save_editor_text(&page, "Read [[Oak]].".into())
            .unwrap();
        assert!(!vault.wiki_mentions.borrow().contains_key(&page));
        assert!(vault.wiki_mentions.borrow().contains_key(&first));
        assert!(vault.relations(&second, 1).is_empty());

        vault.set_metadata(&second, true, "River tree").unwrap();
        assert!(!Rc::ptr_eq(&revision, &vault.reference_revision));
        assert_eq!(vault.resolve(&page, "River tree", true), Some(second));
    }

    #[test]
    fn editor_references_reuse_ranges_until_text_or_targets_change() {
        let directory = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(directory.path()).unwrap();
        let from = vault.create(Kind::Text, "Research/Notes").unwrap();
        let target = vault.create(Kind::Text, "Draft/Harbour").unwrap();
        let text = "[[Harbour|Port]]";
        let first = vault.editor_references(&from, text);
        assert!(Rc::ptr_eq(&first, &vault.editor_references(&from, text)));
        assert_eq!(&text[first[0].span.clone()], "Port");
        assert_eq!(first[0].target, target);
        assert!(vault.editor_references(&from, "No link here").is_empty());
        assert_eq!(vault.editor_references(&from, text).len(), 1);
        vault.create(Kind::Text, "Revision/Harbour").unwrap();
        assert!(vault.editor_references(&from, text).is_empty());
    }

    #[test]
    fn wiki_aliases_and_links_are_resolved_without_rewriting_source() {
        let directory = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(directory.path()).unwrap();
        let entry = vault.create(Kind::Wiki, "Characters/Wize").unwrap();
        let note = vault.create(Kind::Text, "Boar Hunt").unwrap();
        vault
            .save(
                &entry,
                "# Wize\n\n*Also known as: Little Vesper, Vesper*\n".into(),
            )
            .unwrap();
        let source = "The **Little Vesper** met Wize's friend. [[Wize|the hero]]! \n\n`Wize` and [Wize](https://example.org) and Vesperian.\n\n```\nWize\n```\n";
        vault.save(&note, source.into()).unwrap();

        let mentions = vault.mentions(&note, source);
        assert_eq!(
            mentions
                .iter()
                .map(|mention| mention.label.as_str())
                .collect::<Vec<_>>(),
            ["Little Vesper", "Wize", "the hero"]
        );
        assert!(mentions.iter().all(|mention| mention.target == entry));
        let preview = vault.reading_markdown(&note, source);
        assert!(preview.contains("**[Little Vesper](twome:mention/"));
        assert!(preview.contains("[the hero](twome:"));
        let references = vault.editor_references(&note, source);
        let explicit = references
            .iter()
            .find(|reference| reference.label == "the hero")
            .unwrap();
        assert!(!explicit.automatic);
        assert_eq!(&source[explicit.span.clone()], "the hero");
        assert!(
            references
                .iter()
                .filter(|reference| reference.automatic)
                .all(|reference| { internal_path(&reference.url()).as_ref() == Some(&entry) })
        );
        assert!(preview.contains("`Wize` and [Wize](https://example.org) and Vesperian."));
        assert_eq!(vault.backlinks(&entry), std::slice::from_ref(&note));
        assert_eq!(
            fs::read_to_string(directory.path().join(note)).unwrap(),
            source
        );
    }

    #[test]
    fn wiki_collections_keep_categories_and_scope_shared_names() {
        let directory = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(directory.path()).unwrap();
        let people = vault.create_wiki("People", "").unwrap();
        let places = vault.create_wiki("Places", "").unwrap();
        let category = vault
            .create_wiki_category(&people, "Main cast", "")
            .unwrap();
        let first = vault.create_in(Kind::Wiki, &category, "Mercury").unwrap();
        let second = vault.create_in(Kind::Wiki, &places, "Mercury").unwrap();
        let witness = vault.create_in(Kind::Wiki, &people, "Witness").unwrap();
        let outside = vault.create(Kind::Text, "Unrelated").unwrap();

        let vault = Vault::open(directory.path()).unwrap();
        assert_eq!(vault.wikis().collect::<Vec<_>>(), [&people, &places]);
        assert!(vault.wiki_folders.contains(&category));
        assert_eq!(vault.entries[&first].kind, Kind::Wiki);
        assert_eq!(vault.entries[&second].kind, Kind::Wiki);
        assert_eq!(
            vault.resolve(&witness, "Mercury", true),
            Some(first.clone())
        );
        assert_eq!(vault.mentions(&witness, "I met Mercury.")[0].target, first);
        assert!(vault.mentions(&outside, "I met Mercury.").is_empty());
        assert_eq!(
            vault.resolve(&outside, "Wikis/Places/Mercury", true),
            Some(second)
        );
    }

    #[test]
    fn recognizes_compiled_exports_and_uses_originals_in_outline_order() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        fs::create_dir(root.join("Book")).unwrap();
        fs::create_dir(root.join("Chapters")).unwrap();
        for (file, content) in [
            ("Book/01 First.md", "First draft."),
            ("Book/02 Second.md", "Second draft."),
            ("Chapters/First.md", "Updated first draft."),
            ("Chapters/Second.md", "Second draft."),
            (
                "Book/Book.md",
                "# First\n\nFirst draft.\n\n# Second\n\nSecond draft.",
            ),
            (
                "Story Outline.md",
                "- Second part [[Second]]\n  Second note.\n- First part [[First]]\n",
            ),
        ] {
            fs::write(root.join(file), content).unwrap();
        }
        let book = Path::new("Book/Book.md");
        let mut vault = Vault::open(root).unwrap();
        assert!(vault.is_export(book));
        vault.rename_document(book, "Collected Drafts").unwrap();
        assert_eq!(vault.entries[book].kind, Kind::Manuscript);
        let mut vault = Vault::open(root).unwrap();
        assert!(vault.is_export(book));
        assert_eq!(vault.entries[book].title, "Collected Drafts");
        assert!(
            vault
                .exported_copies
                .contains(Path::new("Book/01 First.md"))
        );
        let paths = |vault: &Vault| {
            vault
                .chapters(book)
                .into_iter()
                .map(|chapter| chapter.path.unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            paths(&vault),
            [
                PathBuf::from("Chapters/Second.md"),
                PathBuf::from("Chapters/First.md")
            ]
        );
        let part = vault
            .split_chapter(
                book,
                Path::new("Chapters/Second.md"),
                "Second".into(),
                "draft.".into(),
            )
            .unwrap()
            .path;
        assert_eq!(paths(&vault)[1], part);
        assert!(
            vault.entries[Path::new("Story Outline.md")]
                .text
                .contains("Second note.\n- Chapter 2 [[./Chapters/Chapter 2.md|Chapter 2]]")
        );
        vault.convert_export(book).unwrap();
        assert!(
            vault.entries[book]
                .text
                .contains("outline = [[Story Outline]]")
        );
        assert!(!vault.entries[book].text.contains("First draft."));
        let reopened = Vault::open(root).unwrap();
        assert_eq!(paths(&reopened), paths(&vault));
        assert_eq!(reopened.entries[book].title, "Collected Drafts");
        assert_eq!(
            fs::read_to_string(root.join("Book/01 First.md")).unwrap(),
            "First draft."
        );

        vault.create_folder("Drafts").unwrap();
        let moved = vault
            .move_files(&BTreeSet::from([book.to_owned()]), Path::new("Drafts"))
            .unwrap();
        let reopened = Vault::open(root).unwrap();
        assert_eq!(reopened.entries[&moved[book]].title, "Collected Drafts");
        assert!(
            reopened
                .exported_copies
                .contains(Path::new("Book/01 First.md"))
        );
    }

    #[test]
    fn imported_wiki_addresses_resolve_by_label_and_normalize_to_wikilinks() {
        let directory = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(directory.path()).unwrap();
        let coin = vault.create(Kind::Wiki, "Currency/Vanian Copper").unwrap();
        let currency = vault
            .create(Kind::Wiki, "Currency/Vanian Currency")
            .unwrap();
        let text = "A coin: [Vanian Copper](#wiki-exported-id). #trade";
        vault.save(&currency, text.to_owned()).unwrap();
        assert_eq!(
            vault.normalize_wiki_links(&currency, text),
            "A coin: [[Vanian Copper]]. #trade"
        );
        assert_eq!(vault.relations(&currency, 2), std::slice::from_ref(&coin));
        assert_eq!(vault.relations(&coin, 0), std::slice::from_ref(&currency));
        assert!(vault.relations(&coin, 1).is_empty());
        assert_eq!(vault.tags(&currency), ["trade"]);
        assert_eq!(
            fs::read_to_string(directory.path().join(currency)).unwrap(),
            text
        );
    }

    #[test]
    fn manuscripts_and_outlines_share_chapter_additions_across_multiple_links() {
        let directory = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(directory.path()).unwrap();
        let book = vault.create(Kind::Manuscript, "Draft").unwrap();
        let other = vault.create(Kind::Manuscript, "Second draft").unwrap();
        let outline = vault.create(Kind::Outline, "Plan").unwrap();
        let second_outline = vault.create(Kind::Outline, "Second plan").unwrap();
        let existing = vault.create(Kind::Text, "Opening").unwrap();
        vault.attach(&outline, &existing).unwrap();
        vault.attach(&book, &outline).unwrap();
        vault.attach(&book, &second_outline).unwrap();
        vault.attach(&other, &outline).unwrap();

        let from_outline = vault
            .create_outline_chapter(
                &outline,
                0,
                Path::new("Texts"),
                "An alternate opening",
                "Draft prose.",
            )
            .unwrap();
        let from_book = vault
            .create_chapter(&book, Path::new("Texts"), "Ending", "The end.")
            .unwrap();
        let shared = vault.create(Kind::Text, "Bridge").unwrap();
        vault.attach(&outline, &shared).unwrap();

        let vault = Vault::open(directory.path()).unwrap();
        assert_eq!(
            vault.outlines(&book),
            [outline.clone(), second_outline.clone()]
        );
        assert_eq!(vault.outline_manuscripts(&outline).count(), 2);
        assert!(vault.outline_chapters(&outline).contains(&from_outline));
        assert!(vault.outline_chapters(&outline).contains(&from_book));
        assert_eq!(vault.outline_chapters(&second_outline), [from_book.clone()]);
        for manuscript in [book, other] {
            let chapters: Vec<_> = vault
                .chapters(&manuscript)
                .into_iter()
                .filter_map(|chapter| chapter.path)
                .collect();
            assert_eq!(
                chapters,
                [
                    existing.clone(),
                    from_outline.clone(),
                    from_book.clone(),
                    shared.clone()
                ]
            );
        }
    }

    #[test]
    fn linked_markdown_files_keep_order_and_external_edits_survive_a_failed_split() {
        let directory = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(directory.path()).unwrap();
        let book = vault.create(Kind::Manuscript, "Draft").unwrap();
        let chapter = vault.create(Kind::Text, "Part I/First [chapter]").unwrap();
        let next = vault.create(Kind::Text, "Part I/Last").unwrap();
        let outline = vault.create(Kind::Outline, "Plan").unwrap();
        vault.attach(&book, &chapter).unwrap();
        vault.attach(&book, &outline).unwrap();
        vault.attach(&book, &next).unwrap();
        assert!(vault.entries[&book].text.contains("outline = [[Plan]]"));

        assert_eq!(vault.outline(&book), Some(outline.clone()));
        assert_eq!(vault.outline_chapters(&outline), [next.clone()]);
        assert_eq!(
            vault
                .chapters(&book)
                .into_iter()
                .map(|item| item.path)
                .collect::<Vec<_>>(),
            [Some(chapter.clone()), Some(next)]
        );
        let previous = vault.entries[&book].text.clone();
        fs::write(directory.path().join(&chapter), "External edit").unwrap();
        assert!(
            vault
                .split_chapter(&book, &chapter, "head".into(), "tail".into())
                .is_err()
        );
        assert_eq!(
            fs::read_to_string(directory.path().join(chapter)).unwrap(),
            "External edit"
        );
        assert_eq!(
            fs::read_to_string(directory.path().join(book)).unwrap(),
            previous
        );
        assert!(!directory.path().join("Texts/Part I/Chapter 2.md").exists());
    }
}
