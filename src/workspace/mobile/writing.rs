use stwdiu_ui::layout::column;
use stwdiu_ui::layout::icon;
use stwdiu_ui::layout::row;
use std::ops::Range;

use stwdiu_ui::controls::{Copy, Cut, Paste};
use stwdiu_ui::icons::IconName;
use stwdiu_ui::theme::ActiveTheme;
use gpui::{App, Context, Div, Keystroke, MouseButton, Role, Window, prelude::*, px};
use unicode_segmentation::UnicodeSegmentation;

use super::{Workspace, view::mobile_dock};
use crate::{
    actions::Action,
    templates::DocumentView,
    vault::{body_without_title, file_title},
    workspace::{
        markdown_view::{CaretReveal, click_selection},
    },
};

#[derive(Clone)]
pub(super) enum Tool {
    Style(Action),
    Edit,
    Word,
    All,
    Copy,
    Cut,
    Paste,
    Left,
    Right,
}

impl Workspace {
    // Match the source slice painted by Workspace::document. A text's hidden
    // title and template binding must survive Select All, Cut and Backspace.
    pub(super) fn mobile_body_start(&self, cx: &App) -> usize {
        let Some(editor) = self.panes[0].editor() else {
            return 0;
        };
        let entry = &self.vault.as_ref().unwrap().entries[&editor.path];
        if !matches!(self.templates.view(entry), DocumentView::Markdown { .. }) {
            return 0;
        }
        let text = editor.input.read(cx).text();
        let title = self
            .phone()
            .chapter
            .as_ref()
            .map_or(&entry.title, |ch| &ch.title);
        text.len() - body_without_title(text, &[title, &file_title(&editor.path)]).len()
    }

    pub(super) fn writing_bar(&self, compact: bool, in_split: bool, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let editing = self.phone().edit_tools;
        let selected = !self.panes[0]
            .editor()
            .unwrap()
            .input
            .read(cx)
            .selection()
            .is_empty();
        let tools = |items: Vec<Tool>| {
            row()
                .w_full()
                .h(px(if compact { 42. } else { 44. }))
                .px_1p5()
                .gap_1()
                .flex_shrink_0()
                .children(items.into_iter().map(|tool| {
                    let (label, glyph) = match &tool {
                        Tool::Style(action) => (action.name(), Some(action.icon())),
                        Tool::Edit => (if compact && editing { "Aa" } else { "Edit" }.into(), None),
                        Tool::Word => ("Word".into(), None),
                        Tool::All => ("All".into(), None),
                        Tool::Copy => ("Copy".into(), Some(IconName::Copy)),
                        Tool::Cut => ("Cut".into(), Some(IconName::Scissors)),
                        Tool::Paste => ("Paste".into(), Some(IconName::Clipboard)),
                        Tool::Left => ("Move left".into(), Some(IconName::ArrowLeft)),
                        Tool::Right => ("Move right".into(), Some(IconName::ArrowRight)),
                    };
                    let is_toggle = matches!(tool, Tool::Edit);
                    let active = is_toggle && editing;
                    let enabled = selected || !matches!(tool, Tool::Copy | Tool::Cut);
                    let color = if is_toggle { colors.accent } else { colors.fg };
                    let button = row()
                        .id(gpui::SharedString::from(format!("write-{label}")))
                        .role(Role::Button)
                        .aria_label(label.clone())
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .flex_1()
                        .min_w_0()
                        .h(px(if compact { 34. } else { 36. }))
                        .rounded(stwdiu_ui::theme::corner_radius(cx))
                        .justify_center()
                        .text_color(color)
                        .text_size(px(13.))
                        .when(is_toggle, |item| {
                            item.font_weight(gpui::FontWeight::MEDIUM).bg(if active {
                                colors.accent.opacity(0.18)
                            } else {
                                colors.surface
                            })
                        })
                        .active(|button| button.bg(colors.active))
                        .when(!enabled, |item| item.opacity(0.35))
                        .when(enabled, |item| {
                            item.on_click(cx.listener(move |view, _, window, cx| {
                                view.use_tool(tool.clone(), window, cx)
                            }))
                        });
                    if let Some(glyph) = glyph {
                        button.child(icon(glyph, color))
                    } else {
                        button.child(label)
                    }
                }))
        };
        let mut bar = if compact {
            column().flex_shrink_0()
        } else if in_split {
            column().flex_shrink_0().py_1().gap_1()
        } else {
            mobile_dock().py_1().gap_1()
        };
        if editing {
            let mut edit = vec![
                Tool::Left,
                Tool::Right,
                Tool::Word,
                Tool::All,
                Tool::Cut,
                Tool::Copy,
                Tool::Paste,
            ];
            if compact {
                edit.push(Tool::Edit);
            }
            bar = bar.child(tools(edit));
        }
        if !editing || !compact {
            let formatting = Action::FORMATTING
                .iter()
                .filter(|a| **a != Action::Link)
                .cloned()
                .map(Tool::Style)
                .chain([Tool::Edit])
                .collect();
            bar = bar.child(tools(formatting));
        }
        bar
    }

    pub(super) fn mobile_spellcheck_bar(&self, cx: &Context<Self>) -> Option<gpui::Stateful<Div>> {
        let checker = self.active_spellchecker()?;
        let editor = self.panes[0].editor()?;
        let field = editor.input.read(cx);
        if field.edits().1 || !field.selection().is_empty() {
            return None;
        }
        let body_start = self.mobile_body_start(cx);
        let cursor = field.cursor();
        if cursor < body_start {
            return None;
        }
        let text = field.text();
        let body = &text[body_start..];
        let rel_cursor = cursor - body_start;
        let ranges = checker.misspelled_ranges(body, &[], None);
        let rel_range = ranges
            .into_iter()
            .find(|r| r.start <= rel_cursor && rel_cursor <= r.end)?;
        let word = body[rel_range.clone()].to_owned();
        let abs_range = body_start + rel_range.start..body_start + rel_range.end;
        let suggestions = checker.suggestions(&word, 4);
        let colors = &cx.theme().colors;
        let input = editor.input.clone();

        let chip = |id: gpui::SharedString, label: String, accent: bool| {
            gpui::div()
                .id(id)
                .role(Role::Button)
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .px_2p5()
                .py_1()
                .rounded(stwdiu_ui::theme::corner_radius(cx))
                .bg(if accent {
                    colors.accent.opacity(0.16)
                } else {
                    colors.surface
                })
                .text_color(if accent { colors.accent } else { colors.fg })
                .text_size(px(13.))
                .cursor_pointer()
                .active(|el| el.bg(colors.active))
                .child(label)
        };

        let mut strip = row()
            .id("mobile-spellcheck-bar")
            .debug_selector(|| "mobile-spellcheck-bar".into())
            .w_full()
            .h(px(38.))
            .px_2()
            .gap_1p5()
            .flex_shrink_0()
            .overflow_x_scroll()
            .border_t_1()
            .border_color(colors.border)
            .bg(colors.sunken);

        for (i, suggestion) in suggestions.into_iter().enumerate() {
            let input = input.clone();
            let range = abs_range.clone();
            let replacement = suggestion.clone();
            strip = strip.child(
                chip(
                    gpui::SharedString::from(format!("mobile-spell-sug-{i}")),
                    suggestion,
                    true,
                )
                .on_click(cx.listener(move |_, _, window, cx| {
                    let end = range.start + replacement.len();
                    input.update(cx, |field, cx| {
                        field.select(range.clone(), cx);
                        field.insert(&replacement, window, cx);
                        field.select(end..end, cx);
                    });
                    cx.notify();
                })),
            );
        }

        let vault_word = word.clone();
        strip = strip.child(
            chip("mobile-spell-add-vault".into(), "+ Vault".into(), false).on_click(
                cx.listener(move |view, _, _, cx| {
                    view.add_word_to_vault_dictionary(&vault_word, cx);
                }),
            ),
        );
        let personal_word = word;
        strip = strip.child(
            chip("mobile-spell-add-personal".into(), "+ Personal".into(), false).on_click(
                cx.listener(move |view, _, _, cx| {
                    view.add_word_to_personal_dictionary(&personal_word, cx);
                }),
            ),
        );

        Some(strip)
    }

    pub(super) fn use_tool(&mut self, tool: Tool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.panes[0].editor() else {
            return;
        };
        let field = editor.input.read(cx);
        if field.edits().1 || !field.focus().is_focused(window) {
            return;
        }
        editor.visual.reset_navigation();
        editor.reveal.set(Some(CaretReveal::KeepVisible));
        match tool {
            Tool::Style(action) => self.run_action(0, action, window, cx),
            Tool::Edit => self.phone_mut().edit_tools = !self.phone().edit_tools,
            Tool::Copy => window.dispatch_action(Box::new(Copy), cx),
            Tool::Cut => window.dispatch_action(Box::new(Cut), cx),
            Tool::Paste => window.dispatch_action(Box::new(Paste), cx),
            Tool::Word => {
                let at = field.cursor().max(self.mobile_body_start(cx));
                let range = click_selection(field.text(), at, 2);
                editor.input.update(cx, |input, cx| input.select(range, cx));
            }
            Tool::All => {
                let range = self.mobile_body_start(cx)..field.text().len();
                editor.input.update(cx, |input, cx| input.select(range, cx));
            }
            Tool::Left | Tool::Right => {
                let at = step(
                    field.text(),
                    self.mobile_body_start(cx),
                    field.selection(),
                    matches!(tool, Tool::Right),
                );
                editor
                    .input
                    .update(cx, |input, cx| input.select(at..at, cx));
            }
        }
        cx.notify();
    }

    pub(in crate::workspace) fn mobile_edit_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.phone().loading {
            return false;
        }
        if self.panes[1].picker.is_some() && self.form.is_none() {
            if key.key == "escape" {
                self.mobile_back(window, cx);
                return true;
            }
            return self.split_picker_key(key, window, cx);
        }
        if let Some((slot, form)) = self.form {
            if self.creation_key(key, window, cx)
                || (self.settings_picker.is_some() && self.settings_picker_key(key, window, cx))
            {
                return true;
            }
            if self.creation_fields.picker.is_some()
                || self.settings_picker.is_some()
                || self
                    .creation_fields
                    .initial
                    .as_ref()
                    .is_some_and(|input| input.read(cx).focus().is_focused(window))
            {
                return false;
            }
            if self.chapter_form().is_some() {
                return self.chapter_key(slot, form, key, window, cx);
            }
            if !form.multiline() && key.key == "enter" && !key.modifiers.modified() {
                self.submit_form(window, cx);
                return true;
            }
            return false;
        }
        let Some(editor) = self.panes[0].editor() else {
            return false;
        };
        let field = editor.input.read(cx);
        if !field.focus().is_focused(window) || field.edits().1 {
            return false;
        }
        if key.key == "a" && key.modifiers.secondary(cx) && !key.modifiers.alt {
            self.use_tool(Tool::All, window, cx);
            return true;
        }
        if key.modifiers.modified() {
            return false;
        }
        let selection = field.selection();
        match key.key.as_str() {
            "backspace"
                if self.phone().chapter.is_some()
                    && selection.is_empty()
                    && field.cursor() <= self.mobile_body_start(cx) =>
            {
                self.chapter_backspace(0, window, cx);
                true
            }
            "backspace" | "left"
                if selection.is_empty() && field.cursor() <= self.mobile_body_start(cx) =>
            {
                true
            }
            "enter" if selection.is_empty() => {
                let Some((range, replacement)) = continuation(field.text(), field.cursor()) else {
                    if self.manuscript_editor(0).is_some() {
                        self.write_manuscript_enter(0, window, cx);
                        return true;
                    }
                    return false;
                };
                editor.input.update(cx, |input, cx| {
                    input.select(range, cx);
                    input.insert(&replacement, window, cx);
                });
                true
            }
            _ => false,
        }
    }
}

fn step(text: &str, start: usize, selection: Range<usize>, right: bool) -> usize {
    if !selection.is_empty() {
        return (if right {
            selection.end
        } else {
            selection.start
        })
        .max(start);
    }
    let at = selection.start.max(start);
    if right {
        at + text[at..].graphemes(true).next().map_or(0, str::len)
    } else {
        at - text[start..at]
            .graphemes(true)
            .next_back()
            .map_or(0, str::len)
    }
}

// Continue Stwdiu's list and quote controls on Return. A second Return on
// the empty marker ends the block. Leave literal Markdown examples alone.
fn continuation(text: &str, at: usize) -> Option<(Range<usize>, String)> {
    let line = text[..at].rsplit('\n').next()?;
    let content = line.trim_start_matches([' ', '\t']);
    let marker = ["- ", "* ", "+ ", "> "]
        .into_iter()
        .find(|m| content.starts_with(m))?;
    let start = at - line.len();
    // The parser starts an indented code block after its leading spaces.
    let marker_start = at - content.len();
    if crate::vault::markdown(text)
        .take_while(|(_, span)| span.start <= marker_start)
        .any(|(event, span)| {
            matches!(
                event,
                pulldown_cmark::Event::Start(pulldown_cmark::Tag::CodeBlock(_))
            ) && span.contains(&marker_start)
        })
    {
        return None;
    }
    if content.trim_end() == marker.trim_end() && text[at..].split('\n').next()?.trim().is_empty() {
        return Some((start..at, String::new()));
    }
    let indent = &line[..line.len() - content.len()];
    Some((at..at, format!("\n{indent}{marker}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_steps_over_whole_graphemes_and_stops_at_the_body() {
        let start = "# Draft\n\n".len();
        let text = "# Draft\n\ne\u{301}👩🏽‍💻";
        let middle = start + "e\u{301}".len();
        let end = text.len();
        assert_eq!(step(text, start, start..start, false), start);
        assert_eq!(step(text, start, start..start, true), middle);
        assert_eq!(step(text, start, middle..middle, true), end);
        assert_eq!(step(text, start, end..end, false), middle);
        assert_eq!(step(text, start, start..end, false), start);
        assert_eq!(step(text, start, start..end, true), end);
    }

    #[test]
    fn return_continues_or_ends_markdown_blocks_but_leaves_examples_alone() {
        for (text, prefix) in [
            ("- One", "\n- "),
            ("* One\n  + Two", "\n  + "),
            ("> Hello", "\n> "),
        ] {
            let at = text.len();
            assert_eq!(continuation(text, at), Some((at..at, prefix.to_owned())));
        }
        let text = "- One\n  - ";
        assert_eq!(
            continuation(text, text.len()),
            Some((6..text.len(), String::new()))
        );
        assert_eq!(continuation("> ", 2), Some((0..2, String::new())));
        assert_eq!(continuation("- Two", 2), Some((2..2, "\n- ".to_owned())));
        for text in ["Plain text", "```md\n- One", "    - code"] {
            assert_eq!(continuation(text, text.len()), None);
        }
    }
}
