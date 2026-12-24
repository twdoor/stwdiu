use stwdiu_ui::surfaces::page_radius;
use stwdiu_ui::theme::corner_radius;
use stwdiu_ui::controls::IconButton;
use stwdiu_ui::controls::Field;
use stwdiu_ui::layout::column;
use stwdiu_ui::layout::icon;
use stwdiu_ui::layout::panel_message;
use stwdiu_ui::layout::row;
use stwdiu_ui::layout::small_label;
use stwdiu_ui::surfaces::toolbar_panel;
use std::{
    collections::HashMap,
    ops::Range,
    path::{Path, PathBuf},
};

use stwdiu_ui::controls::{Button, ButtonVariant, InputEvent, TextInput};
use stwdiu_ui::icons::IconName;
use stwdiu_ui::primitives::FocusScope;
use stwdiu_ui::theme::{ActiveTheme, ControlSize};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, Keystroke, MouseButton,
    ParentElement, Role, ScrollHandle, SharedString, Styled, Subscription, Window, div,
    prelude::*, px,
};
use regex::{Regex, RegexBuilder};

use crate::{
    vault::{Kind, Vault, portable_path, text_title_end},
};

use super::{
    Workspace,
    markdown_view::CaretReveal,
    references::FindHighlights,
    view::{WRITING_TOOLS_HEIGHT, kind_icon},
};

const MAX_VAULT_HITS: usize = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct FindOptions {
    pub(super) case_sensitive: bool,
    pub(super) whole_word: bool,
    pub(super) use_regex: bool,
}

pub(super) struct FindBar {
    pub(super) slot: usize,
    pub(super) show_replace: bool,
    pub(super) options: FindOptions,
    pub(super) query_input: Entity<TextInput>,
    pub(super) replace_input: Entity<TextInput>,
    pub(super) current: usize,
    pub(super) _subscriptions: Vec<Subscription>,
}

#[derive(Default)]
pub(super) struct VaultSearchState {
    pub(super) options: FindOptions,
    pub(super) selected: usize,
    pub(super) scroll: ScrollHandle,
}

impl VaultSearchState {
    pub(super) fn reset(&mut self) {
        self.selected = 0;
        self.scroll.set_offset(Default::default());
    }

    pub(super) fn step(&mut self, count: usize, up: bool) {
        if count > 0 {
            let at = self.selected.min(count - 1);
            let step = if up { count - 1 } else { 1 };
            self.selected = (at + step) % count;
            self.scroll.scroll_to_item(self.selected);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DocumentMatch {
    pub(super) path: PathBuf,
    pub(super) span: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct VaultSearchHit {
    pub(super) path: PathBuf,
    pub(super) title: String,
    pub(super) kind: Kind,
    pub(super) line_number: usize,
    pub(super) span: Range<usize>,
    pub(super) before: String,
    pub(super) matched: String,
    pub(super) after: String,
}

#[derive(Clone, Debug, Default)]
pub(super) struct VaultSearchResults {
    pub(super) hits: Vec<VaultSearchHit>,
    pub(super) total_matches: usize,
    pub(super) matching_files: usize,
    pub(super) error: Option<String>,
}

pub(super) fn compile_pattern(query: &str, options: FindOptions) -> Result<Option<Regex>, String> {
    if query.is_empty() {
        return Ok(None);
    }
    let body = if options.use_regex {
        query.to_owned()
    } else {
        regex::escape(query)
    };
    let pattern = if options.whole_word {
        format!(r"\b(?:{body})\b")
    } else {
        body
    };
    RegexBuilder::new(&pattern)
        .case_insensitive(!options.case_sensitive)
        .build()
        .map(Some)
        .map_err(|err| format!("Invalid pattern: {err}"))
}

pub(super) fn find_matches_in_text(
    text: &str,
    min_offset: usize,
    regex: &Regex,
) -> Vec<Range<usize>> {
    let min_offset = text.ceil_char_boundary(min_offset.min(text.len()));
    regex
        .find_iter(&text[min_offset..])
        .filter(|m| !m.is_empty())
        .map(|m| (min_offset + m.start())..(min_offset + m.end()))
        .collect()
}

pub(super) fn replace_match_text(
    matched: &str,
    replacement: &str,
    regex: &Regex,
    use_regex: bool,
) -> String {
    if use_regex {
        regex.replace(matched, replacement).into_owned()
    } else {
        replacement.to_owned()
    }
}

pub(super) fn search_vault_text(
    vault: &Vault,
    live_texts: &HashMap<PathBuf, String>,
    query: &str,
    options: FindOptions,
) -> VaultSearchResults {
    let regex = match compile_pattern(query, options) {
        Ok(Some(regex)) => regex,
        Ok(None) => return VaultSearchResults::default(),
        Err(error) => {
            return VaultSearchResults {
                error: Some(error),
                ..Default::default()
            };
        }
    };

    let mut entries: Vec<_> = vault
        .entries
        .iter()
        .filter(|(path, _)| !vault.exported_copies.contains(*path))
        .collect();
    entries.sort_by(|(a_path, a_entry), (b_path, b_entry)| {
        a_entry
            .title
            .to_lowercase()
            .cmp(&b_entry.title.to_lowercase())
            .then_with(|| a_path.cmp(b_path))
    });

    let mut results = VaultSearchResults::default();
    for (path, entry) in entries {
        let editor_text;
        let text = if let Some(live) = live_texts.get(path) {
            live.as_str()
        } else {
            editor_text = vault.editor_text(path, &entry.text);
            editor_text.as_str()
        };
        let min_offset = text_title_end(text);
        let matches = find_matches_in_text(text, min_offset, &regex);
        if matches.is_empty() {
            continue;
        }
        results.matching_files += 1;
        results.total_matches += matches.len();
        if results.hits.len() >= MAX_VAULT_HITS {
            continue;
        }
        for span in matches {
            if results.hits.len() >= MAX_VAULT_HITS {
                break;
            }
            let line_number = text[..span.start].bytes().filter(|&b| b == b'\n').count() + 1;
            let (before, matched, after) = match_excerpt(text, &span);
            results.hits.push(VaultSearchHit {
                path: path.clone(),
                title: entry.title.clone(),
                kind: entry.kind,
                line_number,
                span,
                before,
                matched,
                after,
            });
        }
    }
    results
}

fn match_excerpt(text: &str, span: &Range<usize>) -> (String, String, String) {
    let line_start = text[..span.start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[span.end..]
        .find('\n')
        .map_or(text.len(), |i| span.end + i);
    let raw_before = &text[line_start..span.start];
    let matched = text[span.clone()].replace('\n', " ");
    let raw_after = &text[span.end..line_end];

    let before_chars: Vec<char> = raw_before.chars().collect();
    let before = if before_chars.len() > 34 {
        let slice: String = before_chars[before_chars.len() - 34..].iter().collect();
        format!("…{}", slice.trim_start())
    } else {
        raw_before.trim_start().to_owned()
    };

    let after_chars: Vec<char> = raw_after.chars().collect();
    let after = if after_chars.len() > 54 {
        let slice: String = after_chars[..54].iter().collect();
        format!("{}…", slice.trim_end())
    } else {
        raw_after.trim_end().to_owned()
    };

    (before, matched, after)
}

impl Workspace {
    pub(super) fn open_find_bar(
        &mut self,
        slot: usize,
        show_replace: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.vault.is_none() || self.panes[slot].document().is_none() {
            return;
        }
        self.active = slot;
        self.context_menu = None;
        let selected_text = self.panes[slot].editor().and_then(|editor| {
            let field = editor.input.read(cx);
            let sel = field.selection();
            if !sel.is_empty() {
                let text = &field.text()[sel];
                if !text.contains('\n') && text.len() <= 120 {
                    return Some(text.to_owned());
                }
            }
            None
        });

        if let Some(bar) = &mut self.find_bar
            && bar.slot == slot
        {
            bar.show_replace |= show_replace;
            if let Some(seed) = selected_text {
                bar.query_input.update(cx, |input, cx| {
                    input.set_text(seed, window, cx);
                });
                bar.current = 0;
            }
            let target_focus = if show_replace && !bar.query_input.read(cx).is_empty() {
                bar.replace_input.clone()
            } else {
                bar.query_input.clone()
            };
            target_focus.update(cx, |input, cx| {
                let len = input.text().len();
                input.select(0..len, cx);
            });
            window.focus(&target_focus.read(cx).focus().clone(), cx);
            self.reveal_current_find_match(false, window, cx);
            cx.notify();
            return;
        }

        let initial_query = selected_text.unwrap_or_default();
        let query_input = cx.new(|cx| {
            let mut input = TextInput::new(window, cx).placeholder("Find", window, cx);
            let len = initial_query.len();
            input.set_text(initial_query, window, cx);
            input.select(0..len, cx);
            input
        });
        let replace_input = cx.new(|cx| TextInput::new(window, cx).placeholder("Replace", window, cx));

        let q_sub = cx.subscribe_in(&query_input, window, |view, _, event, window, cx| {
            if *event == InputEvent::Changed {
                if let Some(bar) = &mut view.find_bar {
                    bar.current = 0;
                }
                view.reveal_current_find_match(false, window, cx);
                cx.notify();
            } else if *event == InputEvent::Submit {
                view.step_find_match(false, window, cx);
            }
        });
        let r_sub = cx.subscribe_in(&replace_input, window, |view, _, event, window, cx| {
            if *event == InputEvent::Submit {
                view.replace_current_match(window, cx);
            } else if *event == InputEvent::Changed {
                cx.notify();
            }
        });

        let focus = query_input.read(cx).focus().clone();
        self.find_bar = Some(FindBar {
            slot,
            show_replace,
            options: FindOptions::default(),
            query_input,
            replace_input,
            current: 0,
            _subscriptions: vec![q_sub, r_sub],
        });
        window.focus(&focus, cx);
        self.reveal_current_find_match(false, window, cx);
        cx.notify();
    }

    pub(super) fn close_find_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(bar) = self.find_bar.take() else {
            return false;
        };
        self.focus_pane(bar.slot, window, cx);
        cx.notify();
        true
    }

    pub(super) fn find_bar_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(bar) = &self.find_bar else {
            return false;
        };
        let in_query = bar.query_input.read(cx).focus().is_focused(window);
        let in_replace = bar.replace_input.read(cx).focus().is_focused(window);
        if key.key == "f3" && !key.modifiers.control && !key.modifiers.alt && !key.modifiers.platform
        {
            self.step_find_match(key.modifiers.shift, window, cx);
            return true;
        }
        if !in_query && !in_replace {
            return false;
        }
        match key.key.as_str() {
            "escape" if !key.modifiers.modified() => {
                self.close_find_bar(window, cx);
                true
            }
            "enter" if in_query && key.modifiers.shift && !key.modifiers.control && !key.modifiers.alt => {
                self.step_find_match(true, window, cx);
                true
            }
            "tab" if bar.show_replace && !key.modifiers.control && !key.modifiers.alt => {
                let target = if in_query {
                    bar.replace_input.read(cx).focus().clone()
                } else {
                    bar.query_input.read(cx).focus().clone()
                };
                window.focus(&target, cx);
                true
            }
            _ => false,
        }
    }

    fn find_targets(&self, slot: usize) -> Vec<PathBuf> {
        let Some(vault) = &self.vault else {
            return Vec::new();
        };
        let Some(doc) = self.panes[slot].document() else {
            return Vec::new();
        };
        if self.is_manuscript(slot) && !self.panes[slot].editors.contains_key(doc) {
            vault
                .chapters(doc)
                .into_iter()
                .filter_map(|chapter| chapter.path)
                .collect()
        } else {
            vec![doc.to_owned()]
        }
    }

    pub(super) fn find_matches(
        &self,
        slot: usize,
        cx: &App,
    ) -> Result<Vec<DocumentMatch>, String> {
        let Some(bar) = &self.find_bar else {
            return Ok(Vec::new());
        };
        if bar.slot != slot {
            return Ok(Vec::new());
        }
        let query = bar.query_input.read(cx).text();
        let Some(regex) = compile_pattern(query, bar.options)? else {
            return Ok(Vec::new());
        };
        let Some(vault) = &self.vault else {
            return Ok(Vec::new());
        };
        let mut all = Vec::new();
        for path in self.find_targets(slot) {
            let owned;
            let text = if let Some(editor) = self.panes[slot].editors.get(&path) {
                editor.input.read(cx).text()
            } else if let Some(entry) = vault.entries.get(&path) {
                owned = vault.editor_text(&path, &entry.text);
                owned.as_str()
            } else {
                continue;
            };
            let min_offset = text_title_end(text);
            for span in find_matches_in_text(text, min_offset, &regex) {
                all.push(DocumentMatch {
                    path: path.clone(),
                    span,
                });
            }
        }
        Ok(all)
    }

    pub(super) fn find_highlights_for(
        &self,
        slot: usize,
        path: &Path,
        start: usize,
        source: std::rc::Rc<str>,
        source_offset: std::rc::Rc<dyn Fn(usize) -> usize>,
        cx: &App,
    ) -> Option<FindHighlights> {
        let bar = self.find_bar.as_ref()?;
        if bar.slot != slot {
            return None;
        }
        let all = self.find_matches(slot, cx).ok()?;
        if all.is_empty() {
            return None;
        }
        let active_global = bar.current.min(all.len().saturating_sub(1));
        let mut local = Vec::new();
        let mut active_local = None;
        for (idx, hit) in all.iter().enumerate() {
            if hit.path == path && hit.span.end > start {
                if idx == active_global {
                    active_local = Some(local.len());
                }
                local.push(hit.span.clone());
            }
        }
        (!local.is_empty()).then(|| FindHighlights {
            source,
            source_offset: std::rc::Rc::new(move |offset| start + source_offset(offset)),
            matches: std::rc::Rc::new(local),
            active: active_local,
        })
    }

    pub(super) fn step_find_match(
        &mut self,
        backwards: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(slot) = self.find_bar.as_ref().map(|bar| bar.slot) else {
            return;
        };
        let Ok(matches) = self.find_matches(slot, cx) else {
            return;
        };
        if matches.is_empty() {
            return;
        }
        if let Some(bar) = &mut self.find_bar {
            let count = matches.len();
            let cur = bar.current.min(count - 1);
            bar.current = if backwards {
                (cur + count - 1) % count
            } else {
                (cur + 1) % count
            };
        }
        self.reveal_current_find_match(false, window, cx);
        cx.notify();
    }

    fn reveal_current_find_match(
        &mut self,
        steal_focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(slot) = self.find_bar.as_ref().map(|bar| bar.slot) else {
            return;
        };
        let Ok(matches) = self.find_matches(slot, cx) else {
            return;
        };
        if matches.is_empty() {
            return;
        }
        let index = self
            .find_bar
            .as_ref()
            .map_or(0, |bar| bar.current.min(matches.len() - 1));
        let hit = matches[index].clone();
        let saved_focus = (!steal_focus).then(|| window.focused(cx)).flatten();

        if !self.panes[slot].editors.contains_key(&hit.path) {
            self.start_editor(slot, hit.path.clone(), Some(hit.span.start), window, cx);
        } else {
            self.panes[slot].selected_editor = Some(hit.path.clone());
        }
        if let Some(editor) = self.panes[slot].editors.get(&hit.path) {
            let input = editor.input.clone();
            let reveal = editor.reveal.clone();
            input.update(cx, |field, cx| {
                let len = field.text().len();
                let start = field.text().floor_char_boundary(hit.span.start.min(len));
                let end = field.text().floor_char_boundary(hit.span.end.min(len));
                field.select(start..end, cx);
            });
            reveal.set(Some(CaretReveal::Center));
        }
        if let Some(focus) = saved_focus {
            window.focus(&focus, cx);
        }
    }

    pub(super) fn replace_current_match(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((slot, query, replacement, options, current)) = self.find_bar.as_ref().map(|bar| {
            (
                bar.slot,
                bar.query_input.read(cx).text().to_owned(),
                bar.replace_input.read(cx).text().to_owned(),
                bar.options,
                bar.current,
            )
        }) else {
            return;
        };
        let Ok(Some(regex)) = compile_pattern(&query, options) else {
            return;
        };
        let Ok(matches) = self.find_matches(slot, cx) else {
            return;
        };
        if matches.is_empty() {
            return;
        }
        let idx = current.min(matches.len() - 1);
        let hit = matches[idx].clone();
        let saved_focus = window.focused(cx);

        if !self.panes[slot].editors.contains_key(&hit.path) {
            self.start_editor(slot, hit.path.clone(), Some(hit.span.start), window, cx);
        }
        if let Some(editor) = self.panes[slot].editors.get(&hit.path) {
            let input = editor.input.clone();
            input.update(cx, |field, cx| {
                let text = field.text();
                if hit.span.end <= text.len()
                    && text.is_char_boundary(hit.span.start)
                    && text.is_char_boundary(hit.span.end)
                {
                    let replaced = replace_match_text(
                        &text[hit.span.clone()],
                        &replacement,
                        &regex,
                        options.use_regex,
                    );
                    let end = hit.span.start + replaced.len();
                    field.select(hit.span, cx);
                    field.insert(&replaced, window, cx);
                    field.select(end..end, cx);
                }
            });
        }
        if let Some(focus) = saved_focus {
            window.focus(&focus, cx);
        }
        if let Ok(remaining) = self.find_matches(slot, cx)
            && !remaining.is_empty()
        {
            if let Some(bar) = &mut self.find_bar {
                bar.current = idx % remaining.len();
            }
            self.reveal_current_find_match(false, window, cx);
        }
        cx.notify();
    }

    pub(super) fn replace_all_matches(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((slot, query, replacement, options)) = self.find_bar.as_ref().map(|bar| {
            (
                bar.slot,
                bar.query_input.read(cx).text().to_owned(),
                bar.replace_input.read(cx).text().to_owned(),
                bar.options,
            )
        }) else {
            return;
        };
        let Ok(Some(regex)) = compile_pattern(&query, options) else {
            return;
        };
        let targets = self.find_targets(slot);
        let saved_focus = window.focused(cx);
        let mut total = 0usize;

        for path in targets {
            let matches: Vec<Range<usize>> = {
                let owned;
                let text = if let Some(editor) = self.panes[slot].editors.get(&path) {
                    editor.input.read(cx).text()
                } else if let Some(vault) = &self.vault
                    && let Some(entry) = vault.entries.get(&path)
                {
                    owned = vault.editor_text(&path, &entry.text);
                    owned.as_str()
                } else {
                    continue;
                };
                find_matches_in_text(text, text_title_end(text), &regex)
            };
            if matches.is_empty() {
                continue;
            }
            total += matches.len();
            if !self.panes[slot].editors.contains_key(&path) {
                self.start_editor(slot, path.clone(), None, window, cx);
            }
            if let Some(editor) = self.panes[slot].editors.get(&path) {
                let input = editor.input.clone();
                input.update(cx, |field, cx| {
                    let original = field.text().to_owned();
                    let mut updated = original.clone();
                    for span in matches.into_iter().rev() {
                        let replaced = replace_match_text(
                            &original[span.clone()],
                            &replacement,
                            &regex,
                            options.use_regex,
                        );
                        updated.replace_range(span, &replaced);
                    }
                    let len = original.len();
                    field.select(0..len, cx);
                    field.insert(&updated, window, cx);
                    field.select(0..0, cx);
                });
            }
        }
        if let Some(focus) = saved_focus {
            window.focus(&focus, cx);
        }
        if let Some(bar) = &mut self.find_bar {
            bar.current = 0;
        }
        if total > 0 {
            self.flush(cx);
        }
        cx.notify();
    }

    pub(super) fn find_bar_view(
        &self,
        slot: usize,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let bar = self.find_bar.as_ref()?;
        if bar.slot != slot {
            return None;
        }
        let touch = self.touch_ui();
        let colors = &cx.theme().colors;
        let query = bar.query_input.read(cx).text();
        let match_state = self.find_matches(slot, cx);
        let (count_label, error) = match &match_state {
            Ok(matches) if query.is_empty() => (String::new(), None),
            Ok(matches) if matches.is_empty() => ("No matches".to_owned(), None),
            Ok(matches) => (
                format!("{} of {}", bar.current.min(matches.len() - 1) + 1, matches.len()),
                None,
            ),
            Err(err) => (String::new(), Some(err.clone())),
        };
        let has_matches = match_state.as_ref().is_ok_and(|m| !m.is_empty());

        let top = if touch {
            8.
        } else if self.tools.writing && self.tools.visible() {
            WRITING_TOOLS_HEIGHT + 8.
        } else {
            10.
        };

        let query_controls = row()
            .flex_1()
            .flex_basis(px(288.))
            .min_w_0()
            .gap_1()
            .child(
                IconButton::new(
                    ("find-toggle-replace", slot),
                    if bar.show_replace {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    },
                )
                .size(ControlSize::Sm)
                .tooltip(if bar.show_replace {
                    "Hide replace"
                } else {
                    "Show replace"
                })
                .on_click(cx.listener(|view, _, window, cx| {
                    if let Some(bar) = &mut view.find_bar {
                        bar.show_replace = !bar.show_replace;
                        if bar.show_replace {
                            let focus = bar.replace_input.read(cx).focus().clone();
                            window.focus(&focus, cx);
                        }
                        cx.notify();
                    }
                })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .debug_selector(|| "find-query-input".into())
                    .child(Field::new(&bar.query_input).compact().clearable()),
            )
            .child(
                IconButton::new(("find-case", slot), IconName::CaseSensitive)
                    .size(ControlSize::Sm)
                    .selected(bar.options.case_sensitive)
                    .tooltip("Match case")
                    .on_click(cx.listener(|view, _, window, cx| {
                        if let Some(bar) = &mut view.find_bar {
                            bar.options.case_sensitive = !bar.options.case_sensitive;
                            bar.current = 0;
                        }
                        view.reveal_current_find_match(false, window, cx);
                        cx.notify();
                    })),
            )
            .child(
                IconButton::new(("find-word", slot), IconName::WholeWord)
                    .size(ControlSize::Sm)
                    .selected(bar.options.whole_word)
                    .tooltip("Whole word")
                    .on_click(cx.listener(|view, _, window, cx| {
                        if let Some(bar) = &mut view.find_bar {
                            bar.options.whole_word = !bar.options.whole_word;
                            bar.current = 0;
                        }
                        view.reveal_current_find_match(false, window, cx);
                        cx.notify();
                    })),
            )
            .child(
                IconButton::new(("find-regex", slot), IconName::Regex)
                    .size(ControlSize::Sm)
                    .selected(bar.options.use_regex)
                    .tooltip("Regular expression")
                    .on_click(cx.listener(|view, _, window, cx| {
                        if let Some(bar) = &mut view.find_bar {
                            bar.options.use_regex = !bar.options.use_regex;
                            bar.current = 0;
                        }
                        view.reveal_current_find_match(false, window, cx);
                        cx.notify();
                    })),
            );
        let navigation = row()
            .gap_1()
            .ml_auto()
            .min_w_0()
            .when(!count_label.is_empty(), |r| {
                r.child(
                    div()
                        .px_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(if has_matches {
                            colors.fg_muted
                        } else {
                            colors.danger
                        })
                        .debug_selector(|| "find-count".into())
                        .child(count_label),
                )
            })
            .child(
                IconButton::new(("find-prev", slot), IconName::ChevronUp)
                    .size(ControlSize::Sm)
                    .tooltip("Previous match (Shift+Enter)")
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.step_find_match(true, window, cx);
                    })),
            )
            .child(
                IconButton::new(("find-next", slot), IconName::ChevronDown)
                    .size(ControlSize::Sm)
                    .tooltip("Next match (Enter)")
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.step_find_match(false, window, cx);
                    })),
            )
            .child(
                IconButton::new(("find-close", slot), IconName::X)
                    .size(ControlSize::Sm)
                    .tooltip("Close (Esc)")
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.close_find_bar(window, cx);
                    })),
            );

        let find_row = row()
            .flex_wrap()
            .gap_1()
            .child(query_controls)
            .child(navigation);
        let replace_row = bar.show_replace.then(|| {
            row()
                .flex_wrap()
                .gap_1()
                .pl(cx.theme().control_height(ControlSize::Sm))
                .child(
                    div()
                        .flex_1()
                        .flex_basis(px(108.))
                        .min_w_0()
                        .debug_selector(|| "find-replace-input".into())
                        .child(Field::new(&bar.replace_input).compact().clearable()),
                )
                .child(
                    Button::new(("find-replace-one", slot), "Replace")
                        .size(ControlSize::Sm)
                        .variant(ButtonVariant::Subtle)
                        .disabled(!has_matches)
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.replace_current_match(window, cx);
                        })),
                )
                .child(
                    Button::new(("find-replace-all", slot), "All")
                        .size(ControlSize::Sm)
                        .variant(ButtonVariant::Ghost)
                        .disabled(!has_matches)
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.replace_all_matches(window, cx);
                        })),
                )
        });

        let bar = column()
            .id(("find-bar", slot))
            .max_h_full()
            .overflow_y_scroll()
            .w_full()
            .max_w(px(504.))
            .min_w_0()
            .gap_1p5()
            .occlude()
            .debug_selector(|| "find-bar".into())
            .rounded(corner_radius(cx))
            .bg(colors.overlay)
            .border_1()
            .border_color(colors.border)
            .px_2()
            .py_1p5()
            .shadow_md()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(find_row.flex_shrink_0())
            .children(replace_row.map(|row| row.flex_shrink_0()))
            .when_some(error, |col, err| {
                col.child(
                    div()
                        .pl(cx.theme().control_height(ControlSize::Sm))
                        .flex_shrink_0()
                        .text_size(px(11.))
                        .text_color(colors.danger)
                        .child(err),
                )
            });
        Some(
            row()
                .absolute()
                .top(px(top))
                .bottom_2()
                .items_start()
                .when_else(
                    touch,
                    |r| r.left_2().right_2(),
                    |r| r.left(px(14.)).right(px(14.)),
                )
                .justify_end()
                .child(bar)
                .into_any_element(),
        )
    }

    pub(super) fn vault_search_results(&self, cx: &App) -> VaultSearchResults {
        let Some(vault) = &self.vault else {
            return VaultSearchResults::default();
        };
        let query = self.form_input.read(cx).text();
        let mut live_texts = HashMap::new();
        for pane in &self.panes {
            for (path, editor) in &pane.editors {
                live_texts.insert(path.clone(), editor.input.read(cx).text().to_owned());
            }
        }
        search_vault_text(vault, &live_texts, query, self.vault_search.options)
    }

    pub(super) fn vault_search_key(
        &mut self,
        slot: usize,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.form_input.read(cx).focus().is_focused(window) {
            return false;
        }
        match key.key.as_str() {
            "up" | "down" if !key.modifiers.modified() => {
                let count = self.vault_search_results(cx).hits.len();
                self.vault_search.step(count, key.key == "up");
                cx.notify();
                true
            }
            "enter" if key.modifiers == gpui::Modifiers::secondary_key(cx) => {
                self.open_selected_vault_hit(slot, true, window, cx);
                true
            }
            _ => false,
        }
    }

    pub(super) fn open_selected_vault_hit(
        &mut self,
        slot: usize,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let results = self.vault_search_results(cx);
        let selected = self
            .vault_search
            .selected
            .min(results.hits.len().saturating_sub(1));
        if let Some(hit) = results.hits.into_iter().nth(selected) {
            self.open_vault_hit(slot, hit, beside, window, cx);
        }
    }

    fn open_vault_hit(
        &mut self,
        slot: usize,
        hit: VaultSearchHit,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_form(window, cx);
        if self.mobile.is_some() {
            self.open_mobile_vault_hit(hit.path, hit.span.start, window, cx);
            return;
        }
        self.open_link(slot, hit.path.clone(), beside, window, cx);
        let target_slot = self.active;
        if self.panes[target_slot].document() == Some(hit.path.as_path()) {
            if !self.panes[target_slot].editors.contains_key(&hit.path) {
                self.start_editor(
                    target_slot,
                    hit.path.clone(),
                    Some(hit.span.start),
                    window,
                    cx,
                );
            }
            if let Some(editor) = self.panes[target_slot].editors.get(&hit.path) {
                let input = editor.input.clone();
                let reveal = editor.reveal.clone();
                input.update(cx, |field, cx| {
                    let len = field.text().len();
                    let start = field.text().floor_char_boundary(hit.span.start.min(len));
                    let end = field.text().floor_char_boundary(hit.span.end.min(len));
                    field.select(start..end, cx);
                });
                reveal.set(Some(CaretReveal::Center));
            }
            self.focus_pane(target_slot, window, cx);
        }
        cx.notify();
    }

    pub(super) fn vault_search_view(&self, slot: usize, cx: &Context<Self>) -> AnyElement {
        let colors = &cx.theme().colors;
        let query = self.form_input.read(cx).text();
        let results = self.vault_search_results(cx);
        let selected = self
            .vault_search
            .selected
            .min(results.hits.len().saturating_sub(1));
        let sheet = self.platform().sheet_forms;
        let opts = self.vault_search.options;

        let summary = if query.is_empty() {
            "Search prose, outlines, and wiki entries across this vault".to_owned()
        } else if let Some(err) = &results.error {
            err.clone()
        } else if results.total_matches == 0 {
            "No matching text in this vault".to_owned()
        } else if results.total_matches > results.hits.len() {
            format!(
                "Showing first {} of {} matches across {} {}",
                results.hits.len(),
                results.total_matches,
                results.matching_files,
                if results.matching_files == 1 {
                    "file"
                } else {
                    "files"
                }
            )
        } else {
            format!(
                "{} {} across {} {}",
                results.total_matches,
                if results.total_matches == 1 {
                    "match"
                } else {
                    "matches"
                },
                results.matching_files,
                if results.matching_files == 1 {
                    "file"
                } else {
                    "files"
                }
            )
        };

        let list = column()
            .id("vault-search-results")
            .role(Role::ListBox)
            .aria_label("Vault search results")
            .min_h_0()
            .when(sheet, |list| list.flex_1())
            .overflow_y_scroll()
            .track_scroll(&self.vault_search.scroll)
            .gap_1()
            .children(results.hits.into_iter().enumerate().map(|(index, hit)| {
                let is_selected = index == selected;
                let path_label = portable_path(&hit.path).into_owned();
                let click_hit = hit.clone();
                let row_id = SharedString::from(format!(
                    "vault-hit/{}/{}/{}",
                    path_label, hit.line_number, hit.span.start
                ));
                column()
                    .id(row_id)
                    .flex_shrink_0()
                    .debug_selector(move || format!("vault-search-hit-{index}"))
                    .role(Role::Button)
                    .px_3()
                    .py_2()
                    .gap_1()
                    .rounded(corner_radius(cx))
                    .cursor_pointer()
                    .when(is_selected, |el| el.bg(colors.active))
                    .when(!is_selected, |el| el.hover(|s| s.bg(colors.hover)))
                    .on_mouse_move(cx.listener(move |view, _, _, cx| {
                        if view.vault_search.selected != index {
                            view.vault_search.selected = index;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |view, event: &gpui::ClickEvent, window, cx| {
                        let beside = event.modifiers().secondary(cx);
                        view.open_vault_hit(slot, click_hit.clone(), beside, window, cx);
                    }))
                    .child(
                        row()
                            .gap_2()
                            .child(icon(kind_icon(hit.kind), colors.fg_muted))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(hit.title),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(colors.fg_muted)
                                    .truncate()
                                    .child(format!("{path_label}:{}", hit.line_number)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(colors.fg_muted)
                            .truncate()
                            .child(
                                row()
                                    .min_w_0()
                                    .child(hit.before)
                                    .child(
                                        div()
                                            .px(px(2.))
                                            .rounded(px(3.))
                                            .bg(colors.accent.opacity(0.24))
                                            .text_color(colors.fg)
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(hit.matched),
                                    )
                                    .child(hit.after),
                            ),
                    )
            }));

        let field = Field::new(&self.form_input)
            .icon(IconName::Search)
            .clearable();
        let field = if sheet { field.large() } else { field };
        let header_controls = row()
            .flex_shrink_0()
            .gap_2()
            .when(sheet, |r| {
                r.child(
                    IconButton::new("vault-search-back", IconName::ArrowLeft)
                        .size(ControlSize::Lg)
                        .tooltip("Back")
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.close_form(window, cx);
                        })),
                )
            })
            .child(div().flex_1().min_w_0().child(field))
            .child(
                IconButton::new("vault-search-case", IconName::CaseSensitive)
                    .size(ControlSize::Md)
                    .selected(opts.case_sensitive)
                    .tooltip("Match case")
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.vault_search.options.case_sensitive =
                            !view.vault_search.options.case_sensitive;
                        view.vault_search.reset();
                        cx.notify();
                    })),
            )
            .child(
                IconButton::new("vault-search-word", IconName::WholeWord)
                    .size(ControlSize::Md)
                    .selected(opts.whole_word)
                    .tooltip("Whole word")
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.vault_search.options.whole_word =
                            !view.vault_search.options.whole_word;
                        view.vault_search.reset();
                        cx.notify();
                    })),
            )
            .child(
                IconButton::new("vault-search-regex", IconName::Regex)
                    .size(ControlSize::Md)
                    .selected(opts.use_regex)
                    .tooltip("Regular expression")
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.vault_search.options.use_regex =
                            !view.vault_search.options.use_regex;
                        view.vault_search.reset();
                        cx.notify();
                    })),
            )
            .when(!sheet, |r| {
                r.child(
                    IconButton::new("close-vault-search", IconName::X)
                        .size(ControlSize::Md)
                        .tooltip("Close vault search")
                        .on_click(cx.listener(|view, _, window, cx| view.close_form(window, cx))),
                )
            });

        let summary = if results.error.is_some() {
            panel_message("vault-search-error", small_label(summary, colors.danger))
                .into_any_element()
        } else {
            small_label(summary, colors.fg_muted).into_any_element()
        };
        if sheet {
            return column()
                .flex_1()
                .min_h_0()
                .p_3()
                .bg(colors.surface)
                .gap_3()
                .debug_selector(|| "vault-search-panel".into())
                .child(header_controls)
                .child(summary)
                .child(list)
                .into_any_element();
        }

        let header = header_controls
            .w_full()
            .max_w(px(620.))
            .px(page_radius(cx));
        let panel = toolbar_panel(cx)
            .w_full()
            .max_w(px(620.))
            .occlude()
            .pt_2()
            .pb_3()
            .gap_3()
            .debug_selector(|| "vault-search-panel".into())
            .child(summary)
            .child(list);
        self.toolbar_search_dialog(header, panel, Some(FocusScope::new(&self.focus)), cx)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_case_whole_word_and_regex_matching() {
        let text = "Orin saw orinoco and ORIN by Lake Orin.";
        let re = compile_pattern("orin", FindOptions::default()).unwrap().unwrap();
        let hits = find_matches_in_text(text, 0, &re);
        assert_eq!(hits.len(), 4);

        let whole = compile_pattern(
            "orin",
            FindOptions {
                whole_word: true,
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        let hits = find_matches_in_text(text, 0, &whole);
        assert_eq!(hits.len(), 3);

        let sensitive = compile_pattern(
            "Orin",
            FindOptions {
                case_sensitive: true,
                whole_word: true,
                use_regex: false,
            },
        )
        .unwrap()
        .unwrap();
        let hits = find_matches_in_text(text, 0, &sensitive);
        assert_eq!(hits.len(), 2);

        let regex = compile_pattern(
            r"Lake\s+(\w+)",
            FindOptions {
                use_regex: true,
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        let hits = find_matches_in_text(text, 0, &regex);
        assert_eq!(hits.len(), 1);
        assert_eq!(
            replace_match_text(&text[hits[0].clone()], "Sea of $1", &regex, true),
            "Sea of Orin"
        );
    }

    #[test]
    fn vault_search_finds_lines_and_respects_live_editor_edits() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();
        let p1 = vault.create(Kind::Text, "Chapter One").unwrap();
        vault
            .save_editor_text(&p1, "The lantern flickered in the fog.\nThen silence.".into())
            .unwrap();
        let p2 = vault.create(Kind::Wiki, "Lantern").unwrap();
        vault
            .save_editor_text(&p2, "A brass lantern from the harbour.".into())
            .unwrap();

        let res = search_vault_text(&vault, &HashMap::new(), "lantern", FindOptions::default());
        assert_eq!(res.total_matches, 2);
        assert_eq!(res.matching_files, 2);

        // Live unsaved edit overrides disk contents in results.
        let mut live = HashMap::new();
        live.insert(p1.clone(), "The torch flickered in the fog.".into());
        let res = search_vault_text(&vault, &live, "lantern", FindOptions::default());
        assert_eq!(res.total_matches, 1);
        assert_eq!(res.hits[0].path, p2);
    }
}
