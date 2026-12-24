use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    path::{Path, PathBuf},
    rc::Rc,
};

use stwdiu_ui::controls::{InputEvent, TextInput, Undo};
use gpui::{App, AppContext, Context, Entity, KeyDownEvent, Keystroke, Subscription, Window};

use super::activity::writing_words;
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
            self.pairs.get_mut().ignore_edit(self.input.read(cx));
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
            editor.reveal.set(Some(CaretReveal::KeepVisible));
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
                        stwdiu_ui::markdown::markdown_highlights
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
                    if editor.edit_count != count {
                        editor.edit_count = count;
                        pane.chapter_history.redo.clear();
                    }
                    editor.reveal.set(Some(reveal_mode));
                    view.index_mobile_links(&input, cx);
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
                _subscription: subscription,
            },
        );
    }

    pub(super) fn editor_keystroke(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let reveal_mode = self.caret_reveal_mode();
        for (slot, pane) in self.panes.iter_mut().enumerate() {
            let Some(editor) = pane
                .editors
                .values()
                .find(|editor| editor.input.read(cx).focus().is_focused(window))
            else {
                continue;
            };
            self.active = slot;
            if pane.selected_editor.as_ref() != Some(&editor.path) {
                pane.selected_editor = Some(editor.path.clone());
                pane.enter = None;
            }
            editor.reveal.set(Some(reveal_mode));
            if pane.link_hover.take().is_some() {
                pane.hover_close = None;
                cx.notify();
            }
            let visual = self
                .vault
                .as_ref()
                .is_some_and(|vault| self.templates.view(&vault.entries[&editor.path]).live());
            if visual {
                let modifiers = key.modifiers;
                if !modifiers.control
                    && !modifiers.alt
                    && !modifiers.platform
                    && matches!(key.key.as_str(), "up" | "down")
                {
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
                    let next = editor.visual.vertical(cursor, key.key == "down");
                    if let Some(next) = next {
                        let anchor = if modifiers.shift {
                            editor.visual.anchor.get().unwrap_or(cursor)
                        } else {
                            next
                        };
                        editor.visual.anchor.set(modifiers.shift.then_some(anchor));
                        editor.input.update(cx, |input, cx| {
                            input.select(anchor.min(next)..anchor.max(next), cx)
                        });
                        cx.notify();
                    }
                    return true;
                }
                editor.visual.reset_navigation();
                cx.notify();
            }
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
                pane.enter = None;
                pane.chapter_history.backspace = false;
                return true;
            }
            let modifiers = key.modifiers;
            if editor.wiki_saved_source.is_some()
                && key.key == "tab"
                && !modifiers.control
                && !modifiers.platform
                && !modifiers.alt
                && !modifiers.function
            {
                let input = editor.input.clone();
                Self::tab_wiki_block(&input, modifiers.shift, cx);
                return true;
            }
            if self.manuscript_editor(slot).is_none() {
                break;
            }
            let backspace = key.key == "backspace" && !key.modifiers.modified();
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
            break;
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
