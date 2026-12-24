use stwdiu_ui::layout::preview_card;
use stwdiu_ui::layout::row;
use std::{
    cell::Cell,
    ops::Range,
    path::{Path, PathBuf},
};

use stwdiu_ui::controls::TextInput;
use stwdiu_ui::theme::ActiveTheme;
use gpui::{
    Anchor, AnyElement, App, Context, Entity, Keystroke, Pixels, Point, ScrollHandle, WeakEntity,
    Window, anchored, point, prelude::*, px,
};
use pulldown_cmark::{Event, Tag};

use super::{
    Form, Workspace,
    plugin_links::PluginLinks,
    visual_text::VisualText,
};

#[derive(Clone, Copy, Default)]
pub(super) struct Selection {
    index: usize,
    dismissed: Option<usize>,
}

struct Draft<'a> {
    span: Range<usize>,
    query: &'a str,
    label: Option<&'a str>,
}

impl<'a> Draft<'a> {
    fn at(text: &'a str, caret: usize) -> Option<Self> {
        let line = text[..caret].rfind('\n').map_or(0, |index| index + 1);
        let start = line + text[line..caret].rfind("[[")?;
        let escaped = text[..start]
            .bytes()
            .rev()
            .take_while(|byte| *byte == b'\\')
            .count();
        let query = &text[start + 2..caret];
        if escaped % 2 != 0 || query.contains(['[', ']', '|', '#', '\r']) {
            return None;
        }

        let tail = text[caret..].split(['\r', '\n']).next().unwrap_or("");
        let (end, label) = if let Some((rest, _)) = tail.split_once("]]")
            && !rest.contains(['[', ']'])
        {
            let (target, label) = rest
                .split_once('|')
                .map_or((rest, None), |(target, label)| (target, Some(label)));
            if target.contains('#') {
                return None;
            }
            (caret + rest.len() + 2, label)
        } else if let Some(label) = tail.strip_prefix('|') {
            (caret + tail.len(), Some(label))
        } else {
            (caret, None)
        };
        if crate::vault::markdown(text).any(|(event, span)| {
            span.contains(&start)
                && matches!(event, Event::Code(_) | Event::Start(Tag::CodeBlock(_)))
        }) {
            return None;
        }
        Some(Self {
            span: start..end,
            query,
            label,
        })
    }
}

// Board fields are short-lived and can live in a child view. Keep only the
// focused field here, without keeping the board or its edit session alive.
pub(super) struct PluginInput {
    slot: usize,
    input: WeakEntity<TextInput>,
    completion: Cell<Selection>,
    menu: ScrollHandle,
    showing: Cell<bool>,
}

struct FocusedField<'a> {
    path: &'a Path,
    input: Entity<TextInput>,
    completion: &'a Cell<Selection>,
    visual: Option<&'a VisualText>,
}

impl PluginLinks {
    pub(super) fn watch(&self, input: &Entity<TextInput>, window: &mut Window, cx: &mut App) {
        let workspace = self.workspace.clone();
        let slot = self.slot;
        // The field can be focused in its creation frame, before Focus events
        // are subscribed. Observe edits (including IME composition) and caret
        // moves directly, ignoring notifications from the blinking caret.
        let mut previous = None;
        window
            .observe(input, cx, move |input, window, cx| {
                let field = input.read(cx);
                let current = field
                    .focus()
                    .is_focused(window)
                    .then(|| (field.edits(), field.selection()));
                if previous == current {
                    return;
                }
                previous = current;
                let _ = workspace.update(cx, |ws, cx| {
                    if previous.is_some() {
                        ws.active = slot;
                        ws.plugin_link_input = Some(PluginInput {
                            slot,
                            input: input.downgrade(),
                            completion: Cell::default(),
                            menu: ScrollHandle::new(),
                            showing: Cell::new(false),
                        });
                        ws.index_mobile_links(&input, cx);
                    } else if ws
                        .plugin_link_input
                        .as_ref()
                        .is_some_and(|p| p.input == input.downgrade())
                    {
                        ws.plugin_link_input = None;
                    }
                    cx.notify();
                });
            })
            .detach();
    }
}

impl Workspace {
    pub(super) fn over_link_menu(&self, position: Point<Pixels>) -> bool {
        self.plugin_link_input
            .as_ref()
            .is_some_and(|p| p.showing.get() && p.menu.bounds().contains(&position))
    }

    fn focused_link_editor(&self, window: &Window, cx: &Context<Self>) -> Option<FocusedField<'_>> {
        if self.form.is_some() || self.context_menu.is_some() {
            return None;
        }
        let pane = &self.panes[self.active];
        let focused = |input: &Entity<TextInput>| {
            let field = input.read(cx);
            field.focus().is_focused(window) && field.selection().is_empty()
        };
        if let Some(active) = &self.plugin_link_input
            && active.slot == self.active
            && self.vault.is_some()
            && let Some(input) = active.input.upgrade().filter(&focused)
        {
            return Some(FocusedField {
                path: pane.document().unwrap_or(Path::new("")),
                input,
                completion: &active.completion,
                visual: None,
            });
        }
        let editor = pane.editor()?;
        focused(&editor.input).then(|| FocusedField {
            path: &editor.path,
            input: editor.input.clone(),
            completion: &editor.completion,
            visual: Some(&editor.visual),
        })
    }

    fn completion_options(&self, slot: usize, query: &str) -> Vec<PathBuf> {
        self.link_options(slot, Form::InsertLink, query)
            .into_iter()
            .take(7)
            .collect()
    }

    pub(super) fn link_completion_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if key.modifiers.modified()
            || !matches!(key.key.as_str(), "up" | "down" | "escape" | "enter" | "tab")
        {
            return false;
        }
        let Some(editor) = self.focused_link_editor(window, cx) else {
            return false;
        };
        let state = editor.completion.get();
        let field = editor.input.read(cx);
        let Some(draft) = Draft::at(field.text(), field.cursor())
            .filter(|draft| state.dismissed != Some(draft.span.start))
        else {
            return false;
        };
        let options = self.completion_options(self.active, draft.query);
        if options.is_empty() {
            return false;
        }
        let index = state.index.min(options.len() - 1);
        match key.key.as_str() {
            "enter" | "tab" => self.complete_link(&options[index], window, cx),
            "escape" => editor.completion.set(Selection {
                dismissed: Some(draft.span.start),
                ..state
            }),
            _ => {
                let index = if key.key == "up" {
                    index.saturating_sub(1)
                } else {
                    (index + 1).min(options.len() - 1)
                };
                editor.completion.set(Selection { index, ..state });
                if let Some(plugin) = &self.plugin_link_input
                    && plugin.showing.get()
                {
                    plugin.menu.scroll_to_item(index);
                }
            }
        }
        cx.notify();
        true
    }

    fn complete_link(&mut self, to: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.focused_link_editor(window, cx) else {
            return;
        };
        let field = editor.input.read(cx);
        let Some(draft) = Draft::at(field.text(), field.cursor()) else {
            return;
        };
        let replacement =
            self.vault
                .as_ref()
                .unwrap()
                .wikilink_with_label(editor.path, to, draft.label);
        let span = draft.span;
        let input = editor.input.clone();
        match replacement {
            Ok(link) => input.update(cx, |input, cx| {
                input.select(span, cx);
                input.insert(&link, window, cx);
            }),
            Err(error) => self.set_status(error, cx),
        }
    }

    pub(super) fn link_completion_view(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if let Some(plugin) = &self.plugin_link_input {
            plugin.showing.set(false);
        }
        let editor = self.focused_link_editor(window, cx)?;
        let state = editor.completion.get();
        let field = editor.input.read(cx);
        let draft = Draft::at(field.text(), field.cursor())?;
        if state.dismissed == Some(draft.span.start) {
            return None;
        }
        let options = self.completion_options(self.active, draft.query);
        let selected = options.len().checked_sub(1)?.min(state.index);
        let position = editor
            .visual
            .and_then(|visual| visual.caret(draft.span.start))
            .or_else(|| field.caret_bounds(cx))?;
        let vault = self.vault.as_ref()?;
        let colors = &cx.theme().colors;
        let card =
            preview_card(cx)
                .id("link-completion")
                .debug_selector(|| "link-completion".into())
                .occlude()
                .overflow_y_scroll()
                .p_2()
                .children(options.into_iter().enumerate().map(|(index, path)| {
                    row()
                        .id(("link-completion-option", index))
                        .debug_selector(move || format!("link-completion-option-{index}"))
                        .px_2()
                        .py_1()
                        .gap_2()
                        .cursor_pointer()
                        .flex_shrink_0()
                        .when(self.touch_ui(), |item| item.min_h(px(44.)))
                        .when(index == selected, |row| row.bg(colors.selection))
                        .hover(|row| row.bg(colors.hover))
                        .child(
                            gpui::div()
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .child(vault.entries[&path].title.clone()),
                        )
                        .child(
                            gpui::div()
                                .max_w(px(95.))
                                .truncate()
                                .text_color(colors.fg_muted)
                                .child(path.parent().map_or_else(String::new, |parent| {
                                    parent.display().to_string()
                                })),
                        )
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.complete_link(&path, window, cx)
                        }))
                }));
        if editor.visual.is_none()
            && let Some(plugin) = &self.plugin_link_input
        {
            // Inline editors can sit immediately above the on-screen keyboard.
            // Keep the text visible and scroll the results on the roomier side.
            let margin = window.insets().effective().map(|edge| *edge + px(8.));
            let size = window.viewport_size();
            let above = position.top() - margin.top - px(4.);
            let below = size.height - margin.bottom - position.bottom() - px(4.);
            let (anchor, y) = if above > below {
                (Anchor::BottomLeft, position.top() - px(4.))
            } else {
                (Anchor::TopLeft, position.bottom() + px(4.))
            };
            let width = px(255.).min((size.width - margin.left - margin.right).max(px(0.)));
            let x = position
                .left()
                .min(size.width - margin.right - width)
                .max(margin.left);
            plugin.showing.set(true);
            let card = card
                .w(width)
                .max_h(above.max(below).max(px(0.)))
                .track_scroll(&plugin.menu);
            return Some(
                anchored()
                    .anchor(anchor)
                    .position(point(x, y))
                    .child(stwdiu_ui::surfaces::Cutout::floating(
                        "link-completion-cutout",
                        card,
                    ))
                    .into_any_element(),
            );
        }
        Some(
            stwdiu_ui::surfaces::Cutout::anchored(
                window,
                "link-completion-cutout",
                point(position.left(), position.bottom() + px(4.)),
                card,
            )
            .into_any_element(),
        )
    }
}
