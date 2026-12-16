use std::{
    ops::Range,
    path::{Path, PathBuf},
};

use ely_core::theme::ActiveTheme;
use gpui::{AnyElement, Context, Keystroke, Window, anchored, point, prelude::*, px};
use pulldown_cmark::{Event, Tag};

use super::{
    Form, Workspace,
    editor::Editor,
    view::{preview_card, row},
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

impl Workspace {
    fn focused_link_editor(&self, window: &Window, cx: &Context<Self>) -> Option<(usize, &Editor)> {
        if self.form.is_some() || self.context_menu.is_some() {
            return None;
        }
        let editor = self.panes[self.active].editor()?;
        let field = editor.input.read(cx);
        (field.focus().is_focused(window) && field.selection().is_empty())
            .then_some((self.active, editor))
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
        let Some((slot, editor)) = self.focused_link_editor(window, cx) else {
            return false;
        };
        let state = editor.completion.get();
        let field = editor.input.read(cx);
        let Some(draft) = Draft::at(field.text(), field.cursor())
            .filter(|draft| state.dismissed != Some(draft.span.start))
        else {
            return false;
        };
        let options = self.completion_options(slot, draft.query);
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
            }
        }
        cx.notify();
        true
    }

    fn complete_link(&mut self, to: &Path, window: &Window, cx: &mut Context<Self>) {
        let Some((_, editor)) = self.focused_link_editor(window, cx) else {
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
                .wikilink_with_label(&editor.path, to, draft.label);
        let span = draft.span;
        let input = editor.input.clone();
        match replacement {
            Ok(link) => input.update(cx, |input, cx| {
                input.select(span, cx);
                input.insert(&link, cx);
            }),
            Err(error) => self.set_status(error, cx),
        }
    }

    pub(super) fn link_completion_view(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let (slot, editor) = self.focused_link_editor(window, cx)?;
        let state = editor.completion.get();
        let field = editor.input.read(cx);
        let draft = Draft::at(field.text(), field.cursor())?;
        if state.dismissed == Some(draft.span.start) {
            return None;
        }
        let options = self.completion_options(slot, draft.query);
        let selected = options.len().checked_sub(1)?.min(state.index);
        let position = editor
            .visual
            .caret(draft.span.start)
            .or_else(|| field.caret_bounds())?;
        let vault = self.vault.as_ref()?;
        let colors = &cx.theme().colors;
        let card =
            preview_card(cx)
                .id("link-completion")
                .debug_selector(|| "link-completion".into())
                .occlude()
                .when(self.mobile.is_some(), |card| {
                    let viewport = window.viewport_size();
                    card.max_w((viewport.width - px(16.)).max(px(40.)))
                        .max_h((viewport.height * 0.48).max(px(48.)))
                        .overflow_y_scroll()
                })
                .p_2()
                .children(options.into_iter().enumerate().map(|(index, path)| {
                    row()
                        .id(("link-completion-option", index))
                        .debug_selector(move || format!("link-completion-option-{index}"))
                        .px_2()
                        .py_1()
                        .gap_2()
                        .cursor_pointer()
                        .when(self.mobile.is_some(), |item| {
                            item.min_h(px(44.)).flex_shrink_0()
                        })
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
        Some(
            anchored()
                .position(point(position.left(), position.bottom() + px(4.)))
                .snap_to_window()
                .child(super::edge_surface::Cutout::floating(
                    "link-completion-cutout",
                    card,
                ))
                .into_any_element(),
        )
    }
}
