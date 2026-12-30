use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    path::{Path, PathBuf},
    rc::Rc,
};

use contwr::controls::{InputEvent, TextInput, Undo};
use gpui::{
    App, AppContext, Context, Entity, KeyDownEvent, Keystroke, Pixels, Subscription, Window, px,
};

use super::activity::writing_words;
use contwr::markdown::list_edit::{self, ListAction};
use super::markdown_view::CaretReveal;
use super::pairs::Pairs;
use super::{AUTOSAVE, Page, Workspace, prose_start};
use crate::{
    templates::{self, DocumentView},
    vault::{
        ChapterCreation, ChapterListEdit, Kind, OpenedChapter, PlannedChapter, Vault,
        text_title_end,
    },
};

pub(super) struct Editor {
    pub(super) path: PathBuf,
    pub(super) input: Entity<TextInput>,
    pub(super) reveal: Rc<Cell<Option<CaretReveal>>>,
    pub(super) visual: Rc<super::visual_text::VisualText>,
    pub(super) completion: Cell<super::link_completion::Selection>,
    pub(super) pairs: RefCell<Pairs>,
    baseline: String,
    pub(super) wiki_saved_source: Option<String>,
    pub(super) edit_count: u64,
    pub(super) last_list_edit: Cell<u64>,
    pub(super) _subscription: Subscription,
}

pub(super) struct EnterSequence {
    pub(super) stage: u8,
    pub(super) start: usize,
    pub(super) end: usize,
}

const PARAGRAPH_BREAK: &str = "\n\n";
const PAGE_BREAK: &str = "\n\n***\n\n";

#[derive(Default)]
pub(super) struct ChapterHistory {
    undo: Vec<ChapterStep>,
    redo: Vec<ChapterStep>,
    backspace: bool,
}

struct ChapterStep {
    edit: ChapterEdit,
    before: ChapterPosition,
    after: ChapterPosition,
}

#[derive(Clone)]
enum ChapterEdit {
    Create(ChapterCreation),
    Attach(ChapterListEdit),
    Remove(ChapterListEdit),
}

struct ChapterPosition {
    document: PathBuf,
    editor: Option<PathBuf>,
    selection: std::ops::Range<usize>,
    text: Option<String>,
}

impl ChapterPosition {
    fn capture(pane: &super::Pane, cx: &App) -> Option<Self> {
        let field = pane.editor().map(|editor| editor.input.read(cx));
        Some(Self {
            document: pane.document()?.to_owned(),
            editor: pane.selected_editor.clone(),
            selection: field.map_or(0..0, TextInput::selection),
            text: field.map(|input| input.text().to_owned()),
        })
    }

    fn matches(&self, pane: &super::Pane, cx: &App) -> bool {
        pane.document() == Some(&self.document)
            && pane.selected_editor == self.editor
            && pane.editor().map(|editor| editor.input.read(cx).text()) == self.text.as_deref()
    }
}

impl ChapterEdit {
    fn from_opened(opened: OpenedChapter) -> (PathBuf, Self) {
        match opened {
            OpenedChapter::Attached { path, change } => (path, Self::Attach(change)),
            OpenedChapter::Created(creation) => (creation.path.clone(), Self::Create(creation)),
        }
    }

    fn apply(&self, vault: &mut Vault, redo: bool) -> anyhow::Result<()> {
        match self {
            Self::Create(creation) if redo => vault.redo_chapter_creation(creation),
            Self::Create(creation) => vault.undo_chapter_creation(creation),
            Self::Attach(change) | Self::Remove(change) => {
                vault.apply_chapter_list_edit(change, redo)
            }
        }
    }

    fn touches(&self, path: &Path) -> bool {
        match self {
            Self::Create(creation) => creation.touches(path),
            Self::Attach(change) | Self::Remove(change) => change.touches(path),
        }
    }
}

impl Editor {
    pub(super) fn dirty(&self, cx: &App) -> bool {
        self.input.read(cx).text() != self.baseline
    }

    fn reload_saved(&mut self, vault: &Vault, cx: &mut Context<Workspace>) {
        let entry = &vault.entries[&self.path];
        if self.dirty(cx) {
            return;
        }
        if let Some(wiki) = &mut self.wiki_saved_source {
            wiki.clone_from(&entry.text);
        }
        if entry.text == self.baseline {
            return;
        }
        let text = vault.editor_text(&self.path, &entry.text);
        if text != self.baseline {
            self.baseline = text.clone();
            self.input.update(cx, |input, cx| {
                let position = input.cursor().saturating_sub(text_title_end(input.text()))
                    + text_title_end(&text);
                let caret = text.floor_char_boundary(position.min(text.len()));
                input.set_text_deferred(text, cx);
                input.select(caret..caret, cx);
            });
            let field = self.input.read(cx);
            self.pairs.get_mut().ignore_edit(field);
            self.last_list_edit.set(field.edits().0);
        }
    }

    fn save(&mut self, vault: &mut Vault, text: String) -> anyhow::Result<i64> {
        let saved = &vault
            .entries
            .get(&self.path)
            .ok_or_else(|| anyhow::anyhow!("The file is no longer indexed"))?
            .text;
        anyhow::ensure!(
            self.wiki_saved_source.as_ref().map_or_else(
                || saved == &self.baseline || vault.editor_text(&self.path, saved) == self.baseline,
                |wiki| wiki == saved,
            ),
            "{} changed while this editor was open",
            self.path.display()
        );
        let words = if vault.entries[&self.path].kind == Kind::Manuscript {
            0
        } else {
            writing_words(&text) - writing_words(&self.baseline)
        };
        vault.save_editor_text(&self.path, text.clone())?;
        if let Some(wiki) = &mut self.wiki_saved_source {
            wiki.clone_from(&vault.entries[&self.path].text);
        }
        self.baseline = text;
        Ok(words)
    }
}

impl Workspace {
    pub(super) fn resume_document(
        &mut self,
        slot: usize,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let vault = self.vault.as_ref().unwrap();
        let kind = vault.entries[path].kind;
        let saved = self
            .session
            .vaults
            .iter()
            .find(|history| history.path == vault.root)
            .and_then(|history| history.cursor(path))
            .filter(|position| {
                position.editor == path
                    || (kind == Kind::Manuscript
                        && vault
                            .chapters(path)
                            .iter()
                            .any(|chapter| chapter.path.as_ref() == Some(&position.editor)))
            })
            .cloned();
        if let Some(position) = saved {
            let offset = position
                .offset
                .saturating_sub(vault.editor_prefix_len(&position.editor));
            if kind == Kind::Manuscript && position.editor != path {
                self.sync_manuscript_editors(slot, window, cx);
            }
            self.start_editor(slot, position.editor, Some(offset), window, cx);
            if let Some(editor) = self.panes[slot].editor() {
                let text = editor.input.read(cx).text();
                // Opening at the start should look the same as the first visit.
                let start = prose_start(text);
                if offset > start || text[start..].trim().is_empty() {
                    editor.reveal.set(Some(CaretReveal::Center));
                }
            }
        } else {
            self.begin_writing(slot, window, cx);
        }
    }

    pub(super) fn begin_writing(
        &mut self,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.panes[slot].document().map(Path::to_owned) else {
            return;
        };
        let vault = self.vault.as_ref().unwrap();
        match self.templates.view(&vault.entries[&path]) {
            DocumentView::Manuscript => {
                self.sync_manuscript_editors(slot, window, cx);
                self.active = slot;
                window.focus(&self.focus, cx);
                cx.notify();
                return;
            }
            DocumentView::Outline => {}
            _ => return self.start_editor(slot, path, None, window, cx),
        }
        self.focus_pane(slot, window, cx);
    }

    pub(super) fn sync_manuscript_editors(
        &mut self,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pane = &self.panes[slot];
        let Some(book) = pane.document() else { return };
        let Some(vault) = &self.vault else { return };
        if pane.editors.contains_key(book) || vault.entries[book].kind != Kind::Manuscript {
            return;
        }
        let chapters = vault.chapters(book);
        let linked: BTreeSet<_> = chapters
            .iter()
            .filter_map(|chapter| chapter.path.as_ref())
            .collect();
        self.panes[slot]
            .editors
            .retain(|path, editor| linked.contains(path) || editor.dirty(cx));
        for &path in &linked {
            if !self.panes[slot].editors.contains_key(path)
                && self.other_editor(slot, path).is_none()
            {
                self.add_editor(slot, path.clone(), window, cx);
            }
        }
        let pane = &mut self.panes[slot];
        if pane
            .selected_editor
            .as_ref()
            .is_none_or(|path| !linked.contains(path) || !pane.editors.contains_key(path))
        {
            pane.selected_editor = chapters
                .into_iter()
                .filter_map(|chapter| chapter.path)
                .find(|path| pane.editors.contains_key(path));
        }
    }

    pub(super) fn save_linked_outline(&mut self, slot: usize, cx: &mut Context<Self>) -> bool {
        let other = 1 - slot;
        let linked = self.panes[slot].document().and_then(|book| {
            let vault = self.vault.as_ref()?;
            if vault.entries[book].kind == Kind::Manuscript {
                Some(vault.outlines(book))
            } else {
                None
            }
        });
        linked.is_none_or(|outlines| {
            !self.panes[other]
                .document()
                .is_some_and(|path| outlines.iter().any(|outline| outline == path))
                || self.save_pane(other, cx)
        })
    }

    pub(super) fn sync_index_editor(&mut self, slot: usize, cx: &mut Context<Self>) {
        let pane = &mut self.panes[slot];
        let Page::Document(path) = &pane.page else {
            return;
        };
        let vault = self.vault.as_ref().unwrap();
        let entry = &vault.entries[path];
        if !matches!(entry.kind, Kind::Outline | Kind::Manuscript) {
            return;
        }
        let Some(editor) = pane.editors.get_mut(path) else {
            return;
        };
        editor.reload_saved(vault, cx);
    }

    pub(super) fn sync_renamed_editor(&mut self, path: &Path, cx: &mut Context<Self>) {
        let vault = self.vault.as_ref().unwrap();
        for pane in &mut self.panes {
            if let Some(editor) = pane.editors.get_mut(path) {
                editor.reload_saved(vault, cx);
            }
        }
    }

    pub(super) fn other_editor(&self, slot: usize, path: &Path) -> Option<&Editor> {
        self.split
            .then(|| self.panes[1 - slot].editors.get(path))
            .flatten()
    }

    pub(super) fn center_caret(&self, slot: usize) {
        if let Some(editor) = self.panes[slot].editor() {
            editor.reveal.set(Some(CaretReveal::Center));
        }
    }

    pub(super) fn start_editor(
        &mut self,
        slot: usize,
        path: PathBuf,
        caret: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mobile.is_none() && self.document_plugin_view(&path).is_some() {
            return;
        }
        // A tap in a manuscript can target a different file. Stage it
        // through the provider before giving an editor a writable buffer.
        if self.mobile.is_some() && self.mobile_editor_path() != Some(&path) {
            return self.follow_mobile_at(path, caret, window, cx);
        }
        if !self.flush_inline(cx) {
            return;
        }
        self.clear_hover(slot);
        if !self.panes[slot].editors.contains_key(&path) {
            if self.panes[slot].document() == Some(path.as_path()) {
                if !self.save_pane(slot, cx) {
                    return;
                }
                self.panes[slot].close_editor();
            }
            if self.other_editor(slot, &path).is_some() {
                let other = &mut self.panes[1 - slot];
                let editor = other.editors.remove(&path).unwrap();
                if other.selected_editor.as_ref() == Some(&path) {
                    other.selected_editor = None;
                    other.enter = None;
                }
                self.panes[slot].editors.insert(path.clone(), editor);
            } else {
                self.add_editor(slot, path.clone(), window, cx);
            }
        }
        let reveal_mode = self.caret_reveal_mode();
        let pane = &mut self.panes[slot];
        pane.selected_editor = Some(path);
        pane.enter = None;
        if let Some(editor) = pane.editor() {
            if let Some(caret) = caret {
                editor.input.update(cx, |input, cx| {
                    let caret = input
                        .text()
                        .floor_char_boundary(caret.min(input.text().len()));
                    input.select(caret..caret, cx);
                });
            }
            editor.visual.reset_navigation();
            editor.reveal.set(Some(reveal_mode));
        }
        self.focus_pane(slot, window, cx);
    }

    fn add_editor(
        &mut self,
        slot: usize,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let vault = self.vault.as_ref().unwrap();
        let entry = &vault.entries[&path];
        let view = self.templates.view(entry);
        let text = vault.editor_text(&path, &entry.text);
        let wiki = view == DocumentView::Wiki;
        let wiki_saved_source = wiki.then(|| entry.text.clone());
        let baseline = text.clone();
        let caret = self
            .session
            .vaults
            .iter()
            .find(|history| history.path == vault.root)
            .and_then(|history| history.cursor(&path))
            .filter(|position| position.editor == path)
            .map_or_else(
                || if wiki { 0 } else { prose_start(&text) },
                |position| {
                    let offset = position
                        .offset
                        .saturating_sub(vault.editor_prefix_len(&path));
                    text.floor_char_boundary(offset.min(text.len()))
                },
            );
        let input = cx.new(|cx| {
            let mut input = TextInput::new(window, cx)
                .multi_line(4, usize::MAX, window, cx)
                .label(
                    if wiki {
                        "Wiki entry editor"
                    } else {
                        "Markdown editor"
                    },
                    cx,
                )
                .placeholder("Start writing…", window, cx)
                .highlighter(
                    if view.live() {
                        contwr::markdown::markdown_highlights
                    } else {
                        super::live::raw_markdown_highlights
                    },
                    cx,
                );
            input.set_text(text, window, cx);
            input.select(caret..caret, cx);
            input
        });
        let subscription = cx.subscribe_in(&input, window, move |view, input, event, window, cx| {
            let Some((slot, event_path)) =
                view.panes.iter().enumerate().find_map(|(slot, pane)| {
                    let path = pane
                        .editors
                        .iter()
                        .find_map(|(path, editor)| (editor.input == *input).then(|| path.clone()))?;
                    Some((slot, path))
                })
            else {
                return;
            };
            match event {
                InputEvent::Changed => {
                    view.return_to_writing(cx);
                    let reveal_mode = view.caret_reveal_mode();
                    let smart_typography = view.appearance.layout.smart_typography
                        && view.document_plugin_view(&event_path).is_none();
                    let is_plugin_view = view.document_plugin_view(&event_path).is_some();
                    let list_action = {
                        let editor = &view.panes[slot].editors[&event_path];
                        let field = input.read(cx);
                        let (count, composing) = field.edits();
                        let prev_count = editor.last_list_edit.get();
                        editor.last_list_edit.set(count);
                        if !is_plugin_view
                            && !composing
                            && count == prev_count + 1
                            && field.selection().is_empty()
                        {
                            list_edit::list_after_newline(
                                field.text(),
                                field.edited_from().start,
                                field.cursor(),
                            )
                        } else {
                            None
                        }
                    };
                    if let Some(action) = list_action {
                        input.update(cx, |input, cx| match action {
                            ListAction::Continue(prefix) => {
                                input.insert(&prefix, window, cx);
                            }
                            ListAction::ClearLine(range) => {
                                let start = range.start;
                                input.select(range, cx);
                                input.insert("", window, cx);
                                input.select(start..start, cx);
                            }
                        });
                        let editor = &view.panes[slot].editors[&event_path];
                        editor.last_list_edit.set(input.read(cx).edits().0);
                        editor.pairs.borrow_mut().ignore_edit(input.read(cx));
                    }
                    let pane = &mut view.panes[slot];
                    let editor = pane.editors.get_mut(&event_path).unwrap();
                    editor.completion.set(Default::default());
                    {
                        let field = input.read(cx);
                        editor.pairs.get_mut().changed(field);
                    }
                    if smart_typography {
                        editor.pairs.get_mut().after_change(input, true, window, cx);
                    } else {
                        editor.pairs.get_mut().ignore_edit(input.read(cx));
                    }
                    let field = input.read(cx);
                    let count = field.edits().0;
                    editor.last_list_edit.set(count);
                    if editor.edit_count != count {
                        editor.edit_count = count;
                        pane.chapter_history.redo.clear();
                    }
                    editor.reveal.set(Some(reveal_mode));
                    view.index_mobile_links(input, cx);
                    view.editor_changed(cx);
                }
                InputEvent::Focus => {
                    view.panes[slot].selected_editor = Some(event_path.clone());
                    view.panes[slot].enter = None;
                    view.active = slot;
                    cx.notify();
                }
                InputEvent::Blur
                    if view.panes[slot].selected_editor.as_ref() == Some(&event_path) =>
                {
                    view.panes[slot].editors[&event_path]
                        .completion
                        .set(Default::default());
                    view.panes[slot].enter = None;
                    cx.notify();
                }
                _ => {}
            }
        });
        let initial_pairs = RefCell::default();
        let initial_list_edit = Cell::new(input.read(cx).edits().0);
        self.panes[slot].editors.insert(
            path.clone(),
            Editor {
                path,
                input,
                reveal: Rc::default(),
                visual: Rc::default(),
                completion: Cell::default(),
                pairs: initial_pairs,
                baseline,
                wiki_saved_source,
                edit_count: 0,
                last_list_edit: initial_list_edit,
                _subscription: subscription,
            },
        );
    }

    fn manuscript_chapters(&self, slot: usize) -> Vec<(PathBuf, String)> {
        let Some(book) = self.panes[slot].document() else {
            return Vec::new();
        };
        let Some(vault) = self.vault.as_ref() else {
            return Vec::new();
        };
        if vault.entries.get(book).map(|entry| entry.kind) != Some(Kind::Manuscript) {
            return Vec::new();
        }
        let mut seen = BTreeSet::new();
        vault
            .chapters(book)
            .into_iter()
            .filter_map(|chapter| {
                let path = chapter.path?;
                seen.insert(path.clone()).then_some((path, chapter.title))
            })
            .collect()
    }

    fn editor_body_start(&self, slot: usize, path: &Path, cx: &App) -> usize {
        let Some(editor) = self.panes[slot].editors.get(path) else {
            return 0;
        };
        let Some(vault) = self.vault.as_ref() else {
            return 0;
        };
        let text = editor.input.read(cx).text();
        let file = crate::vault::file_title(path);
        if let Some(book) = self.panes[slot].document()
            && path != book
            && vault.entries.get(book).map(|entry| entry.kind) == Some(Kind::Manuscript)
        {
            let title = vault
                .chapters(book)
                .into_iter()
                .find(|chapter| chapter.path.as_deref() == Some(path))
                .map(|chapter| chapter.title);
            let title = title
                .as_deref()
                .or_else(|| vault.entries.get(path).map(|entry| entry.title.as_str()))
                .unwrap_or(file.as_str());
            let body = crate::vault::body_without_title(text, &[title, &file]);
            return text.len() - body.len();
        }
        if let Some(entry) = vault.entries.get(path)
            && matches!(self.templates.view(entry), DocumentView::Markdown { .. })
        {
            let body = crate::vault::body_without_title(text, &[&entry.title, &file]);
            return text.len() - body.len();
        }
        0
    }

    fn chapter_text_len_and_start(
        &self,
        slot: usize,
        path: &Path,
        title: &str,
        cx: &App,
    ) -> (usize, usize) {
        let editor = self.panes[slot]
            .editors
            .get(path)
            .or_else(|| self.other_editor(slot, path));
        let text = editor.map_or_else(
            || {
                self.vault
                    .as_ref()
                    .and_then(|vault| vault.entries.get(path))
                    .map_or("", |entry| templates::without_binding(&entry.text))
            },
            |editor| editor.input.read(cx).text(),
        );
        let file = crate::vault::file_title(path);
        let body = crate::vault::body_without_title(text, &[title, &file]);
        (text.len() - body.len(), text.len())
    }

    fn move_manuscript_chapter(
        &mut self,
        slot: usize,
        path: PathBuf,
        caret: usize,
        column: Option<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.start_editor(slot, path, Some(caret), window, cx);
        if let Some(editor) = self.panes[slot].editor() {
            editor.visual.column.set(column);
        }
    }

    pub(super) fn editor_keystroke(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((slot, path)) = self.panes.iter().enumerate().find_map(|(slot, pane)| {
            pane.editors
                .values()
                .find(|editor| editor.input.read(cx).focus().is_focused(window))
                .map(|editor| (slot, editor.path.clone()))
        }) else {
            return false;
        };
        let reveal_mode = self.caret_reveal_mode();
        self.active = slot;
        let pane = &mut self.panes[slot];
        if pane.selected_editor.as_ref() != Some(&path) {
            pane.selected_editor = Some(path.clone());
            pane.enter = None;
        }
        pane.editors[&path].reveal.set(Some(reveal_mode));
        if pane.link_hover.take().is_some() {
            pane.hover_close = None;
            cx.notify();
        }
        let visual = self
            .vault
            .as_ref()
            .is_some_and(|vault| self.templates.view(&vault.entries[&path]).live());
        let body_start = self.editor_body_start(slot, &path, cx);
        let in_manuscript = self.manuscript_editor(slot).is_some();
        if visual {
            let modifiers = key.modifiers;
            if !modifiers.control
                && !modifiers.alt
                && !modifiers.platform
                && matches!(key.key.as_str(), "up" | "down")
            {
                let down = key.key == "down";
                let editor = &self.panes[slot].editors[&path];
                let field = editor.input.read(cx);
                let selection = field.selection();
                let cursor = editor
                    .visual
                    .anchor
                    .get()
                    .filter(|_| modifiers.shift && !selection.is_empty())
                    .map_or_else(
                        || field.cursor(),
                        |anchor| {
                            if anchor == selection.end {
                                selection.start
                            } else {
                                selection.end
                            }
                        },
                    );
                let next = editor
                    .visual
                    .vertical(cursor, down)
                    .filter(|next| *next >= body_start);
                if let Some(next) = next {
                    let anchor = if modifiers.shift {
                        editor.visual.anchor.get().unwrap_or(cursor)
                    } else {
                        next
                    };
                    editor.visual.anchor.set(modifiers.shift.then_some(anchor));
                    let input = editor.input.clone();
                    input.update(cx, |input, cx| {
                        input.select(anchor.min(next)..anchor.max(next), cx)
                    });
                    cx.notify();
                    return true;
                }
                if !modifiers.shift && in_manuscript {
                    let column = editor
                        .visual
                        .column
                        .get()
                        .or_else(|| editor.visual.caret(cursor).map(|c| c.left()));
                    let chapters = self.manuscript_chapters(slot);
                    let target = chapters
                        .iter()
                        .position(|(p, _)| p == &path)
                        .and_then(|index| {
                            if down {
                                chapters.get(index + 1)
                            } else {
                                index.checked_sub(1).and_then(|i| chapters.get(i))
                            }
                        })
                        .cloned();
                    if let Some((target_path, target_title)) = target {
                        let (target_start, target_len) =
                            self.chapter_text_len_and_start(slot, &target_path, &target_title, cx);
                        let target_caret = self.panes[slot]
                            .editors
                            .get(&target_path)
                            .zip(column)
                            .and_then(|(target_editor, x)| {
                                if down {
                                    target_editor.visual.first_line_offset(x)
                                } else {
                                    target_editor.visual.last_line_offset(x)
                                }
                            })
                            .map_or_else(
                                || {
                                    if down {
                                        target_start
                                    } else {
                                        target_len.max(target_start)
                                    }
                                },
                                |offset| offset.clamp(target_start, target_len.max(target_start)),
                            );
                        self.move_manuscript_chapter(
                            slot,
                            target_path,
                            target_caret,
                            column,
                            window,
                            cx,
                        );
                    }
                }
                return true;
            }
            if !modifiers.control
                && !modifiers.alt
                && !modifiers.platform
                && matches!(key.key.as_str(), "pageup" | "pagedown")
            {
                let down = key.key == "pagedown";
                let viewport_h = self.panes[slot].scroll.bounds().size.height;
                let step = if viewport_h > px(0.) {
                    (viewport_h * 0.85).max(px(60.))
                } else {
                    px(400.)
                };
                let editor = &self.panes[slot].editors[&path];
                let field = editor.input.read(cx);
                let selection = field.selection();
                let cursor = editor
                    .visual
                    .anchor
                    .get()
                    .filter(|_| modifiers.shift && !selection.is_empty())
                    .map_or_else(
                        || field.cursor(),
                        |anchor| {
                            if anchor == selection.end {
                                selection.start
                            } else {
                                selection.end
                            }
                        },
                    );
                if !modifiers.shift && in_manuscript {
                    let caret = editor.visual.caret(cursor);
                    let x = editor
                        .visual
                        .column
                        .get()
                        .or_else(|| caret.map(|c| c.left()));
                    let target_y = caret.map(|c| {
                        if down {
                            c.center().y + step
                        } else {
                            c.center().y - step
                        }
                    });
                    let stays_in_chapter = matches!(
                        (target_y, editor.visual.vertical_bounds()),
                        (Some(ty), Some((min_top, max_bottom)))
                            if (down && ty <= max_bottom) || (!down && ty >= min_top)
                    );
                    if stays_in_chapter
                        && let Some(next) = editor
                            .visual
                            .page(cursor, step, down)
                            .filter(|next| *next >= body_start)
                    {
                        let input = editor.input.clone();
                        editor.visual.anchor.set(None);
                        input.update(cx, |input, cx| input.select(next..next, cx));
                        cx.notify();
                        return true;
                    }
                    let chapters = self.manuscript_chapters(slot);
                    if let Some(index) = chapters.iter().position(|(p, _)| p == &path) {
                        let remaining: Vec<_> = if down {
                            chapters[index + 1..].iter().collect()
                        } else {
                            chapters[..index].iter().rev().collect()
                        };
                        if !remaining.is_empty() {
                            let mut chosen: Option<(PathBuf, usize)> = None;
                            if let (Some(tx), Some(ty)) = (x, target_y) {
                                let mut furthest: Option<(PathBuf, usize)> = None;
                                for (cand_path, cand_title) in &remaining {
                                    let Some(cand_editor) = self.panes[slot].editors.get(cand_path)
                                    else {
                                        continue;
                                    };
                                    let Some((min_top, max_bottom)) =
                                        cand_editor.visual.vertical_bounds()
                                    else {
                                        continue;
                                    };
                                    let (cand_start, cand_len) = self.chapter_text_len_and_start(
                                        slot, cand_path, cand_title, cx,
                                    );
                                    let clamp = |offset: usize| {
                                        offset.clamp(cand_start, cand_len.max(cand_start))
                                    };
                                    if ty >= min_top && ty <= max_bottom {
                                        let offset = cand_editor
                                            .visual
                                            .offset_for_y(tx, ty)
                                            .map_or(cand_start, clamp);
                                        chosen = Some((cand_path.clone(), offset));
                                        break;
                                    }
                                    let edge = if down {
                                        cand_editor
                                            .visual
                                            .last_line_offset(tx)
                                            .map_or(cand_len.max(cand_start), clamp)
                                    } else {
                                        cand_editor
                                            .visual
                                            .first_line_offset(tx)
                                            .map_or(cand_start, clamp)
                                    };
                                    furthest = Some((cand_path.clone(), edge));
                                    if (down && ty < min_top) || (!down && ty > max_bottom) {
                                        break;
                                    }
                                }
                                chosen = chosen.or(furthest);
                            }
                            let (target_path, target_caret) = chosen.unwrap_or_else(|| {
                                let (next_path, next_title) = remaining[0];
                                let (next_start, next_len) = self
                                    .chapter_text_len_and_start(slot, next_path, next_title, cx);
                                let offset = if down {
                                    next_start
                                } else {
                                    next_len.max(next_start)
                                };
                                (next_path.clone(), offset)
                            });
                            self.move_manuscript_chapter(
                                slot,
                                target_path,
                                target_caret,
                                x,
                                window,
                                cx,
                            );
                            return true;
                        }
                    }
                    let editor = &self.panes[slot].editors[&path];
                    if let Some(next) = editor
                        .visual
                        .page(cursor, step, down)
                        .filter(|next| *next >= body_start)
                    {
                        let input = editor.input.clone();
                        editor.visual.anchor.set(None);
                        input.update(cx, |input, cx| input.select(next..next, cx));
                        cx.notify();
                    }
                    return true;
                }
                if let Some(next) = editor
                    .visual
                    .page(cursor, step, down)
                    .filter(|next| *next >= body_start)
                {
                    let anchor = if modifiers.shift {
                        editor.visual.anchor.get().unwrap_or(cursor)
                    } else {
                        next
                    };
                    editor.visual.anchor.set(modifiers.shift.then_some(anchor));
                    let input = editor.input.clone();
                    input.update(cx, |input, cx| {
                        input.select(anchor.min(next)..anchor.max(next), cx)
                    });
                    cx.notify();
                }
                return true;
            }
            if !modifiers.shift
                && !modifiers.platform
                && matches!(key.key.as_str(), "left" | "right")
            {
                let editor = &self.panes[slot].editors[&path];
                let field = editor.input.read(cx);
                let selection = field.selection();
                let cursor = field.cursor();
                let text = field.text();
                let text_len = text.len();
                if selection.is_empty() {
                    if key.key == "left" {
                        if cursor <= body_start {
                            if in_manuscript {
                                let chapters = self.manuscript_chapters(slot);
                                if let Some(prev) = chapters
                                    .iter()
                                    .position(|(p, _)| p == &path)
                                    .and_then(|index| {
                                        index.checked_sub(1).and_then(|i| chapters.get(i))
                                    })
                                    .cloned()
                                {
                                    let (prev_start, prev_len) =
                                        self.chapter_text_len_and_start(slot, &prev.0, &prev.1, cx);
                                    self.move_manuscript_chapter(
                                        slot,
                                        prev.0,
                                        prev_len.max(prev_start),
                                        None,
                                        window,
                                        cx,
                                    );
                                    return true;
                                }
                            }
                            if body_start > 0 {
                                let editor = &self.panes[slot].editors[&path];
                                if cursor < body_start {
                                    let input = editor.input.clone();
                                    input.update(cx, |input, cx| {
                                        input.select(body_start..body_start, cx)
                                    });
                                    cx.notify();
                                }
                                editor.visual.reset_navigation();
                                return true;
                            }
                        } else if (modifiers.control || modifiers.alt)
                            && body_start > 0
                            && text
                                .get(body_start..cursor)
                                .is_some_and(|slice| !slice.chars().any(|c| c.is_alphanumeric()))
                        {
                            let editor = &self.panes[slot].editors[&path];
                            let input = editor.input.clone();
                            editor.visual.reset_navigation();
                            input.update(cx, |input, cx| input.select(body_start..body_start, cx));
                            cx.notify();
                            return true;
                        }
                    } else if cursor >= text_len && in_manuscript {
                        let chapters = self.manuscript_chapters(slot);
                        if let Some(next) = chapters
                            .iter()
                            .position(|(p, _)| p == &path)
                            .and_then(|index| chapters.get(index + 1))
                            .cloned()
                        {
                            let (next_start, _) =
                                self.chapter_text_len_and_start(slot, &next.0, &next.1, cx);
                            self.move_manuscript_chapter(slot, next.0, next_start, None, window, cx);
                            return true;
                        }
                    }
                }
            }
            if !modifiers.shift && in_manuscript {
                let to_start = (modifiers.control
                    && !modifiers.alt
                    && !modifiers.platform
                    && key.key == "home")
                    || (modifiers.platform
                        && !modifiers.control
                        && !modifiers.alt
                        && key.key == "up");
                let to_end = (modifiers.control
                    && !modifiers.alt
                    && !modifiers.platform
                    && key.key == "end")
                    || (modifiers.platform
                        && !modifiers.control
                        && !modifiers.alt
                        && key.key == "down");
                if to_start || to_end {
                    let chapters = self.manuscript_chapters(slot);
                    let target = if to_start {
                        chapters.first().cloned()
                    } else {
                        chapters.last().cloned()
                    };
                    if let Some((target_path, target_title)) = target {
                        let (target_start, target_len) =
                            self.chapter_text_len_and_start(slot, &target_path, &target_title, cx);
                        let caret = if to_start {
                            target_start
                        } else {
                            target_len.max(target_start)
                        };
                        self.move_manuscript_chapter(slot, target_path, caret, None, window, cx);
                    }
                    return true;
                }
            }
            self.panes[slot].editors[&path].visual.reset_navigation();
            cx.notify();
        }
        let editor = &self.panes[slot].editors[&path];
        if self.form.is_none()
            && self.context_menu.is_none()
            && (self.appearance.layout.auto_pairs || self.appearance.layout.smart_typography)
            && editor.pairs.borrow_mut().key(
                key,
                &editor.input,
                self.appearance.layout.auto_pairs,
                self.appearance.layout.smart_typography,
                window,
                cx,
            )
        {
            self.panes[slot].enter = None;
            self.panes[slot].chapter_history.backspace = false;
            return true;
        }
        if self.form.is_none()
            && self.context_menu.is_none()
            && key.key == "enter"
            && !key.modifiers.modified()
            && self.document_plugin_view(&path).is_none()
        {
            let editor = &self.panes[slot].editors[&path];
            let action = {
                let field = editor.input.read(cx);
                if !field.edits().1 && field.selection().is_empty() {
                    list_edit::list_enter_action(field.text(), field.cursor())
                } else {
                    None
                }
            };
            if let Some(action) = action {
                let input = editor.input.clone();
                input.update(cx, |input, cx| match action {
                    ListAction::Continue(prefix) => {
                        input.insert(&prefix, window, cx);
                    }
                    ListAction::ClearLine(range) => {
                        let start = range.start;
                        input.select(range, cx);
                        input.insert("", window, cx);
                        input.select(start..start, cx);
                    }
                });
                let editor = &self.panes[slot].editors[&path];
                editor.last_list_edit.set(input.read(cx).edits().0);
                editor.pairs.borrow_mut().ignore_edit(input.read(cx));
                self.panes[slot].enter = None;
                self.panes[slot].chapter_history.backspace = false;
                return true;
            }
        }
        let modifiers = key.modifiers;
        if self.panes[slot].editors[&path].wiki_saved_source.is_some()
            && key.key == "tab"
            && !modifiers.control
            && !modifiers.platform
            && !modifiers.alt
            && !modifiers.function
        {
            let input = self.panes[slot].editors[&path].input.clone();
            Self::tab_wiki_block(&input, modifiers.shift, cx);
            return true;
        }
        let backspace = key.key == "backspace" && !key.modifiers.modified();
        if in_manuscript {
            if backspace {
                if self.chapter_backspace(slot, window, cx) {
                    return true;
                }
            } else {
                self.panes[slot].chapter_history.backspace = false;
            }
            if key.key != "enter" || key.modifiers.modified() {
                self.panes[slot].enter = None;
            }
        }
        if visual && backspace && body_start > 0 {
            let field = self.panes[slot].editors[&path].input.read(cx);
            if field.selection().is_empty() && field.cursor() <= body_start {
                return true;
            }
        }
        false
    }

    pub(super) fn chapter_backspace(
        &mut self,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.undo_enter(slot, window, cx) || self.remove_empty_chapter(slot, window, cx)
    }

    fn undo_enter(&mut self, slot: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let pane = &mut self.panes[slot];
        let Some(editor) = pane.editor() else {
            return false;
        };
        let field = editor.input.read(cx);
        if std::mem::take(&mut pane.chapter_history.backspace)
            && pane
                .chapter_history
                .undo
                .last()
                .is_some_and(|step| field.selection() == step.after.selection)
            && self.step_chapter_history(slot, false, window, cx)
        {
            return true;
        }
        let pane = &mut self.panes[slot];
        let Some(sequence) = pane.enter.take() else {
            return false;
        };
        let field = pane.editor().unwrap().input.read(cx);
        if field.selection() != (sequence.end..sequence.end) || !sequence.matches(field.text()) {
            return false;
        }
        field.focus().clone().dispatch_action(&Undo, window, cx);
        true
    }

    fn record_chapter_step(
        &mut self,
        slot: usize,
        before: ChapterPosition,
        edit: ChapterEdit,
        cx: &App,
    ) {
        let Some(after) = ChapterPosition::capture(&self.panes[slot], cx) else {
            return;
        };
        let history = &mut self.panes[slot].chapter_history;
        history.backspace = !matches!(edit, ChapterEdit::Remove(_));
        history.undo.push(ChapterStep {
            edit,
            before,
            after,
        });
        history.redo.clear();
    }

    pub(super) fn step_chapter_history(
        &mut self,
        slot: usize,
        redo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let pane = &mut self.panes[slot];
        let stack = if redo {
            &mut pane.chapter_history.redo
        } else {
            &mut pane.chapter_history.undo
        };
        let Some(step) = stack.pop() else {
            return false;
        };
        let expected = if redo { &step.before } else { &step.after };
        if !expected.matches(pane, cx) {
            let history = &mut self.panes[slot].chapter_history;
            if redo {
                history.redo.push(step)
            } else {
                history.undo.push(step)
            }
            return false;
        }

        let open_elsewhere = !redo
            && matches!(&step.edit, ChapterEdit::Create(creation)
            if self.panes[1 - slot].document() == Some(creation.path.as_path())
                || self.mobile.is_some() && self.mobile_chapter_target_open(&creation.path));
        let unsaved_changes = self
            .panes
            .iter()
            .flat_map(|pane| pane.editors.values())
            .any(|editor| step.edit.touches(&editor.path) && editor.dirty(cx));
        let source = step.before.editor.clone();
        let change = move |vault: &mut Vault, edit: &ChapterEdit| -> anyhow::Result<i64> {
            let count = |vault: &Vault| match edit {
                ChapterEdit::Create(creation) => source
                    .iter()
                    .chain([&creation.path])
                    .filter_map(|path| vault.entries.get(path))
                    .map(|entry| writing_words(&entry.text))
                    .sum::<i64>(),
                _ => 0,
            };
            let before = count(vault);
            edit.apply(vault, redo)?;
            Ok(count(vault) - before)
        };
        if self.mobile.is_some() && !open_elsewhere && !unsaved_changes {
            let edit = step.edit.clone();
            let target = if redo { &step.after } else { &step.before };
            let path = target.editor.as_ref().unwrap_or(&target.document).clone();
            let selection = target.selection.clone();
            let history = &mut self.panes[slot].chapter_history;
            if redo {
                history.redo.push(step)
            } else {
                history.undo.push(step)
            }
            self.edit_mobile(
                window,
                cx,
                move |vault| change(vault, &edit),
                move |view, word_delta, window, cx| {
                    if word_delta != 0 {
                        view.record_vault_work(word_delta, cx);
                    }
                    view.show_recorded_chapter(
                        path,
                        Some(selection.start),
                        window,
                        cx,
                        move |view, _, cx| {
                            let pane = &mut view.panes[slot];
                            if let Some(editor) = pane.editor() {
                                editor
                                    .input
                                    .update(cx, |input, cx| input.select(selection, cx));
                            }
                            let history = &mut pane.chapter_history;
                            history.backspace = false;
                            if redo {
                                if let Some(step) = history.redo.pop() {
                                    history.undo.push(step);
                                }
                            } else if let Some(step) = history.undo.pop() {
                                history.redo.push(step);
                            }
                        },
                    );
                },
            );
            return true;
        }
        let result = if open_elsewhere || unsaved_changes {
            Err(anyhow::anyhow!(
                "A chapter involved in this edit is open elsewhere or has unsaved changes"
            ))
        } else {
            let vault = self.vault.as_mut().unwrap();
            change(vault, &step.edit)
        };
        let word_delta = match result {
            Ok(delta) => delta,
            Err(error) => {
                self.set_status(error, cx);
                let history = &mut self.panes[slot].chapter_history;
                if redo {
                    history.redo.push(step)
                } else {
                    history.undo.push(step)
                }
                return true;
            }
        };

        let target = if redo { &step.after } else { &step.before };
        let vault = self.vault.as_ref().unwrap();
        for pane in &mut self.panes {
            pane.editors.retain(|path, editor| {
                if !step.edit.touches(path) {
                    return true;
                }
                if !vault.entries.contains_key(path) {
                    return false;
                }
                editor.reload_saved(vault, cx);
                true
            });
        }
        let mut history = std::mem::take(&mut self.panes[slot].chapter_history);
        if self.panes[slot].document() != Some(&target.document) {
            let page = Page::Document(target.document.clone());
            let pane = &mut self.panes[slot];
            pane.history.retain(
                |page| !matches!(page, Page::Document(path) if !vault.entries.contains_key(path)),
            );
            if pane.history.last() == Some(&page) {
                pane.history.pop();
            }
            self.set_page(slot, page, window, cx);
        }
        self.sync_manuscript_editors(slot, window, cx);
        if let Some(path) = &target.editor {
            self.start_editor(slot, path.clone(), None, window, cx);
            if let Some(editor) = self.panes[slot].editor() {
                editor
                    .input
                    .update(cx, |input, cx| input.select(target.selection.clone(), cx));
            }
        } else {
            self.focus_pane(slot, window, cx);
        }
        history.backspace = false;
        if redo {
            history.undo.push(step)
        } else {
            history.redo.push(step)
        }
        self.panes[slot].chapter_history = history;
        self.status = None;
        if word_delta != 0 {
            self.record_vault_work(word_delta, cx);
        }
        cx.notify();
        true
    }

    fn editor_changed(&mut self, cx: &mut Context<Self>) {
        self.autosave = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(AUTOSAVE).await;
            let _ = view.update(cx, |view, cx| {
                let left = view.save_pane(0, cx);
                let right = view.save_pane(1, cx);
                if left && right {
                    view.remember_active_position(cx);
                }
            });
        }));
        cx.notify();
    }

    pub(super) fn dirty(&self, slot: usize, cx: &App) -> bool {
        self.panes[slot]
            .editors
            .values()
            .any(|editor| editor.dirty(cx))
    }

    pub(super) fn save_pane(&mut self, slot: usize, cx: &mut Context<Self>) -> bool {
        if !self.dirty(slot, cx) {
            return true;
        }
        let mut error = None;
        let mut words = None;
        let mut saved_paths = Vec::new();
        let vault = self.vault.as_mut().expect("editing within a vault");
        for editor in self.panes[slot]
            .editors
            .values_mut()
            .filter(|editor| editor.dirty(cx))
        {
            let text = editor.input.read(cx).text().to_owned();
            match editor.save(vault, text) {
                Ok(delta) => {
                    words = Some(words.unwrap_or(0) + delta);
                    saved_paths.push(editor.path.clone());
                }
                Err(failure) => error = Some(failure),
            }
        }
        if error.is_none() && !self.dirty(1 - slot, cx) {
            self.status = None;
        }
        if let Some(words) = words {
            self.sync_mobile(cx);
            self.record_vault_work(words, cx);
        }
        for saved in &saved_paths {
            self.run_plugin_hooks(
                super::plugin_ui::PluginHookEvent::OnSave,
                slot,
                saved,
                None,
                cx,
            );
        }
        if let Some(error) = error {
            self.set_status(error, cx);
            false
        } else {
            cx.notify();
            true
        }
    }

    pub(super) fn manuscript_editor(&self, slot: usize) -> Option<&Editor> {
        let pane = &self.panes[slot];
        let editor = pane.editor()?;
        let current = pane.document()?;
        (current != editor.path && self.vault.as_ref()?.entries[current].kind == Kind::Manuscript)
            .then_some(editor)
    }

    fn remove_empty_chapter(
        &mut self,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(editor) = self.manuscript_editor(slot) else {
            return false;
        };
        // Only unlink the empty chapter. Its Markdown file remains in the vault.
        if !empty_prose(editor.input.read(cx)) {
            return false;
        }
        let chapter = editor.path.clone();
        self.remove_manuscript_chapter(slot, &chapter, window, cx);
        true
    }

    fn remove_manuscript_chapter(
        &mut self,
        slot: usize,
        chapter: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.flush_inline(cx)
            || !self.save_pane(slot, cx)
            || !self.save_linked_outline(slot, cx)
        {
            return;
        }
        let Some(before) = ChapterPosition::capture(&self.panes[slot], cx) else {
            return;
        };
        let chapters = self.vault.as_ref().unwrap().chapters(&before.document);
        let neighbor = chapters
            .iter()
            .position(|item| item.path.as_deref() == Some(chapter))
            .and_then(|index| {
                chapters[..index]
                    .iter()
                    .rev()
                    .filter_map(|item| item.path.as_ref())
                    .find(|path| path.as_path() != chapter)
                    .map(|path| (path.clone(), true))
                    .or_else(|| {
                        chapters[index + 1..]
                            .iter()
                            .filter_map(|item| item.path.as_ref())
                            .find(|path| path.as_path() != chapter)
                            .map(|path| (path.clone(), false))
                    })
            });
        if self.mobile.is_some() {
            let book = before.document.clone();
            let chapter = chapter.to_owned();
            let (path, caret) = neighbor.map_or_else(
                || (book.clone(), None),
                |(path, previous)| {
                    let text = templates::without_binding(
                        &self.vault.as_ref().unwrap().entries[&path].text,
                    );
                    let start = prose_start(text);
                    (
                        path,
                        Some(if previous {
                            text.trim_end().len().max(start)
                        } else {
                            start
                        }),
                    )
                },
            );
            return self.edit_mobile(
                window,
                cx,
                move |vault| vault.remove_manuscript_chapter(&book, &chapter),
                move |view, change, window, cx| {
                    view.show_recorded_chapter(path, caret, window, cx, move |view, _, cx| {
                        view.record_chapter_step(slot, before, ChapterEdit::Remove(change), cx);
                    });
                },
            );
        }
        match self
            .vault
            .as_mut()
            .unwrap()
            .remove_manuscript_chapter(&before.document, chapter)
        {
            Ok(removal) => {
                self.sync_manuscript_editors(slot, window, cx);
                if let Some((path, previous)) = neighbor {
                    let text = self.panes[slot]
                        .editors
                        .get(&path)
                        .or_else(|| self.other_editor(slot, &path))
                        .map_or_else(
                            || {
                                let saved = &self.vault.as_ref().unwrap().entries[&path].text;
                                templates::without_binding(saved)
                            },
                            |editor| editor.input.read(cx).text(),
                        );
                    let start = prose_start(text);
                    let caret = if previous {
                        text.trim_end().len().max(start)
                    } else {
                        start
                    };
                    self.start_editor(slot, path, Some(caret), window, cx);
                } else {
                    self.focus_pane(slot, window, cx);
                }
                self.record_chapter_step(slot, before, ChapterEdit::Remove(removal), cx);
            }
            Err(error) => self.set_status(error, cx),
        }
    }

    pub(super) fn split_current_chapter(
        &mut self,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.save_linked_outline(slot, cx) {
            return;
        }
        let Some(before) = ChapterPosition::capture(&self.panes[slot], cx) else {
            return;
        };
        let Some(editor) = self.manuscript_editor(slot) else {
            return;
        };
        let current = editor.path.clone();
        let input = editor.input.clone();
        let book = before.document.clone();
        let vault = self.vault.as_mut().unwrap();
        let field = input.read(cx);
        let selection = field.selection();
        let source = &vault.entries[&current].text;
        let mut head = field.text()[..selection.start].to_owned();
        let split_at = templates::restore_binding(source, &mut head) + selection.start;
        let tail = field.text()[selection.end..].to_owned();
        let selected = field.text()[selection].to_owned();
        let original = current.clone();
        let split = move |vault: &mut Vault| -> anyhow::Result<_> {
            let words_before = writing_words(&vault.entries[&original].text);
            let mut creation = vault.split_chapter(&book, &original, head, tail)?;
            // The vault records head + tail. Undo must also put back any
            // selection that was replaced when the chapter was split.
            creation.restore_selection(split_at, &selected);
            let words = writing_words(&vault.entries[&original].text)
                + writing_words(&vault.entries[&creation.path].text)
                - words_before;
            Ok((creation, words))
        };
        let finish = move |view: &mut Self,
                           (creation, words): (ChapterCreation, i64),
                           window: &mut Window,
                           cx: &mut Context<Self>| {
            if view.mobile.is_none() {
                view.panes[slot].editors.remove(&current);
            }
            view.open_changed_chapter(
                slot,
                creation.path.clone(),
                before,
                ChapterEdit::Create(creation),
                window,
                cx,
            );
            view.record_vault_work(words, cx);
        };
        if self.mobile.is_some() {
            return self.edit_mobile(window, cx, split, finish);
        }
        match split(vault) {
            Ok(result) => finish(self, result, window, cx),
            Err(error) => self.set_status(error, cx),
        }
    }

    pub(super) fn start_outline_chapter(
        &mut self,
        slot: usize,
        book: &Path,
        planned: &PlannedChapter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.panes[slot].document() != Some(book)
            || !self.save_pane(slot, cx)
            || !self.save_linked_outline(slot, cx)
        {
            return;
        }
        let Some(before) = ChapterPosition::capture(&self.panes[slot], cx) else {
            return;
        };
        if self.mobile.is_some() {
            let book = book.to_owned();
            let planned = planned.clone();
            return self.edit_mobile(
                window,
                cx,
                move |vault| vault.start_planned_chapter(&book, &planned),
                move |view, opened, window, cx| {
                    let (path, edit) = ChapterEdit::from_opened(opened);
                    view.open_changed_chapter(slot, path, before, edit, window, cx);
                },
            );
        }
        let vault = self.vault.as_mut().unwrap();
        let (path, edit) = match vault.start_planned_chapter(book, planned) {
            Ok(opened) => ChapterEdit::from_opened(opened),
            Err(error) => {
                self.set_status(error, cx);
                return;
            }
        };
        self.sync_index_editor(1 - slot, cx);
        self.sync_manuscript_editors(1 - slot, window, cx);
        self.open_changed_chapter(slot, path, before, edit, window, cx);
    }

    fn open_changed_chapter(
        &mut self,
        slot: usize,
        path: PathBuf,
        before: ChapterPosition,
        edit: ChapterEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.status = None;
        let caret = if matches!(edit, ChapterEdit::Create(_)) {
            0
        } else {
            let source = &self.vault.as_ref().unwrap().entries[&path].text;
            prose_start(templates::without_binding(source))
        };
        if self.mobile.is_some() {
            return self.show_recorded_chapter(
                path,
                Some(caret),
                window,
                cx,
                move |view, _, cx| {
                    view.record_chapter_step(slot, before, edit, cx);
                },
            );
        }
        self.sync_manuscript_editors(slot, window, cx);
        self.start_editor(slot, path, Some(caret), window, cx);
        self.record_chapter_step(slot, before, edit, cx);
    }

    pub(super) fn handle_manuscript_key(
        &mut self,
        slot: usize,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.manuscript_editor(slot) else {
            return;
        };
        if editor.input.read(cx).focus().is_focused(window)
            && event.keystroke.key == "enter"
            && !event.keystroke.modifiers.modified()
        {
            cx.stop_propagation();
            if !event.is_held {
                self.write_manuscript_enter(slot, window, cx);
            }
        }
    }
    pub(super) fn write_manuscript_enter(
        &mut self,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.manuscript_editor(slot) else {
            return;
        };
        let input = editor.input.clone();
        let field = input.read(cx);
        let selection = field.selection();
        let text = field.text();
        let progress = match self.panes[slot].enter.take() {
            Some(sequence)
                if selection.is_empty()
                    && selection.start == sequence.end
                    && sequence.matches(text) =>
            {
                Some(sequence)
            }
            _ => None,
        };
        match progress {
            None | Some(EnterSequence { stage: 2, .. }) => {
                input.update(cx, |input, cx| input.insert(PARAGRAPH_BREAK, window, cx));
                self.panes[slot].enter = Some(EnterSequence {
                    stage: 1,
                    start: selection.start,
                    end: selection.start + PARAGRAPH_BREAK.len(),
                });
            }
            Some(sequence) => {
                input
                    .read(cx)
                    .focus()
                    .clone()
                    .dispatch_action(&Undo, window, cx);
                input.update(cx, |input, cx| input.insert(PAGE_BREAK, window, cx));
                self.panes[slot].enter = Some(EnterSequence {
                    stage: 2,
                    start: sequence.start,
                    end: sequence.start + PAGE_BREAK.len(),
                });
            }
        }
    }
}

fn empty_prose(field: &TextInput) -> bool {
    let start = prose_start(field.text());
    field.selection().is_empty()
        && field.cursor() >= start
        && field.text()[start..].trim().is_empty()
}

impl EnterSequence {
    fn matches(&self, text: &str) -> bool {
        let inserted = text.get(self.start..self.end);
        match self.stage {
            1 => inserted == Some(PARAGRAPH_BREAK),
            _ => inserted == Some(PAGE_BREAK),
        }
    }
}
