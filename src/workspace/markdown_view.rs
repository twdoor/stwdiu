use contwr::layout::column;
use std::{cell::Cell, ops::Range, path::Path, rc::Rc, sync::Arc};

use anyhow::{Context as _, Result};
use contwr::controls::{Paste, TextInput};
use contwr::theme::{ActiveTheme, TextSize};
use contwr::markdown::MarkdownBlock;
use gpui::{
    AnyElement, App, Bounds, Context, Div, ElementId, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Pixels, ScrollHandle, SharedString, Stateful, Styled, Window, canvas, div,
    point, prelude::*, px,
};

use crate::{
    templates::{self, MarkdownStyle, SectionLayout},
    vault::Kind,
};

use super::{
    HoverTarget, LinkHover, Workspace,
    editor::Editor,
    external_link, references,
    template_view::{self, Sections},
};

pub(super) const READING_TEXT_SIZE: TextSize = TextSize::Lg;
// MarkdownRenderer uses this leading for its body.
const READING_LINE_SPACING: f32 = 1.6;

pub(super) enum ReadingMode {
    Plain {
        start: usize,
    },
    ReadOnly,
    ClickToEdit {
        start: usize,
        chapter: bool,
        visual: Rc<super::visual_text::VisualText>,
    },
    Editing {
        start: usize,
        cursor: usize,
        visual: Rc<super::visual_text::VisualText>,
        selection: Range<usize>,
    },
}

#[derive(Clone, Copy)]
pub(super) enum CaretReveal {
    KeepVisible,
    Center,
}

fn reveal_caret(
    input: &TextInput,
    scroll: &ScrollHandle,
    padding: &Rc<Cell<(Pixels, Pixels)>>,
    mode: CaretReveal,
    window: &mut Window,
    cx: &App,
) -> bool {
    if !input.focus().is_focused(window) {
        return false;
    }
    let Some(caret) = input.caret_bounds(cx) else {
        return false;
    };
    reveal_visual_caret(caret, scroll, padding, mode, window)
}

fn reveal_visual_caret(
    caret: Bounds<Pixels>,
    scroll: &ScrollHandle,
    padding: &Rc<Cell<(Pixels, Pixels)>>,
    mode: CaretReveal,
    window: &mut Window,
) -> bool {
    let viewport = scroll.bounds();
    let offset = scroll.offset();
    let (mut top, mut bottom) = padding.get();
    let target = match mode {
        CaretReveal::Center => {
            let delta = viewport.center().y - caret.center().y;
            if delta.abs() <= px(1.) {
                offset.y
            } else {
                let wanted = offset.y + delta;
                let adjusted = if wanted > px(0.) {
                    top += wanted;
                    px(0.)
                } else if top > px(0.) {
                    let reclaim = (-wanted).min(top);
                    top -= reclaim;
                    wanted + reclaim
                } else {
                    wanted
                };
                if adjusted < -scroll.max_offset().y {
                    // Add only the room needed to center the caret near the end of the document.
                    let content_height = scroll
                        .bounds_for_item(0)
                        .map_or(viewport.size.height, |content| content.size.height);
                    bottom += (viewport.size.height - content_height - adjusted)
                        .max(px(0.))
                        .ceil();
                }
                adjusted
            }
        }
        CaretReveal::KeepVisible => {
            let upper = viewport.top() + px(24.);
            let lower = viewport.bottom() - px(28.);
            offset.y
                + if caret.top() < upper {
                    upper - caret.top()
                } else if caret.bottom() > lower {
                    lower - caret.bottom()
                } else {
                    px(0.)
                }
        }
    };
    let target = target.min(px(0.));
    if target != offset.y || (top, bottom) != padding.get() {
        let scroll = scroll.clone();
        let padding = padding.clone();
        window.on_next_frame(move |window, _| {
            padding.set((top, bottom));
            scroll.set_offset(point(offset.x, target));
            window.refresh();
        });
    }
    true
}

// MarkdownRenderer takes explicit pixel sizing directly via `.body_px(...)`.

// The live Markdown layer paints its own text, so pointer selection needs
// the same word and line gestures that the source field gets from gpui-base.
pub(super) fn click_selection(text: &str, at: usize, clicks: usize) -> Range<usize> {
    use unicode_segmentation::UnicodeSegmentation;
    let at = text.floor_char_boundary(at);
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = text[at..].find('\n').map_or(text.len(), |i| i + at);
    if clicks >= 3 {
        return start..end;
    }
    let mut previous = None;
    for (offset, word) in text[start..end].split_word_bound_indices() {
        let span = start + offset..start + offset + word.len();
        if at == span.start
            && word.trim().is_empty()
            && let Some(previous) = previous
        {
            return previous;
        }
        if span.contains(&at) {
            return span;
        }
        previous = Some(span);
    }
    previous.unwrap_or(at..at)
}

impl Workspace {
    pub(super) fn live_editor(
        &self,
        slot: usize,
        editor: &Editor,
        start: usize,
        style: MarkdownStyle<'_>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let field = editor.input.read(cx);
        let visual = editor.visual.clone();
        let painted = self.reading_view(
            slot,
            &editor.path,
            &field.text()[start..],
            ReadingMode::Editing {
                start,
                cursor: field.text().floor_char_boundary(
                    visual
                        .editing_offset(field.cursor(), &field.selection())
                        .min(field.text().len()),
                ),
                visual: visual.clone(),
                selection: field.selection(),
            },
            style,
            cx,
        );
        let input = editor.input.clone();
        let paste_input = input.clone();
        let paste_path = editor.path.clone();
        let drag_input = input.clone();
        let paint_input = input.clone();
        let context_visual = visual.clone();
        let context_path = editor.path.clone();
        let down = visual.clone();
        let drag = visual.clone();
        let clear = visual.clone();
        let scroll = self.panes[slot].scroll.clone();
        let padding = self.panes[slot].writing_padding.clone();
        let reveal = editor.reveal.clone();
        let click_reveal = reveal.clone();
        let color = cx.theme().colors.focus;
        div()
            .id(("visual-editor", input.entity_id()))
            .debug_selector(|| "visual-markdown-editor".into())
            .relative()
            .min_h(px(self.appearance.typography.line_height))
            .cursor_text()
            .capture_action(cx.listener(move |view, _: &Paste, window, cx| {
                view.paste_image(&paste_path, &paste_input, window, cx);
            }))
            // Keep the text field's input handler, history and clipboard on the same focus handle.
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .overflow_hidden()
                    .opacity(0.)
                    .child(input.clone()),
            )
            .child(
                div()
                    .id("rendered-input")
                    .block_mouse_except_scroll()
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                            let offset = context_visual
                                .offset(event.position)
                                .unwrap_or(start)
                                .max(start);
                            view.open_writing_menu(slot, &context_path, offset, event, window, cx);
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                            if event.modifiers.secondary(cx) {
                                return;
                            }
                            window.prevent_default();
                            down.reset_navigation();
                            let field = input.read(cx);
                            let offset = down
                                .offset(event.position)
                                .unwrap_or(start)
                                .min(field.text().len());
                            if event.click_count >= 2 && !event.modifiers.shift {
                                let range = click_selection(
                                    field.text(),
                                    offset.max(start),
                                    event.click_count,
                                );
                                window.focus(&field.focus().clone(), cx);
                                input.update(cx, |input, cx| input.select(range, cx));
                                if view.appearance.layout.typewriter_mode {
                                    click_reveal.set(Some(CaretReveal::Center));
                                }
                                cx.notify();
                                return;
                            }
                            let original = field.cursor();
                            let anchor = if event.modifiers.shift {
                                original
                            } else {
                                offset
                            };
                            down.anchor.set(Some(anchor));
                            window.focus(&field.focus().clone(), cx);
                            input.update(cx, |input, cx| {
                                input.select(anchor.min(offset)..anchor.max(offset), cx)
                            });
                            if view.appearance.layout.typewriter_mode {
                                click_reveal.set(Some(CaretReveal::Center));
                            }
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(cx.listener(move |_, event: &gpui::MouseMoveEvent, _, cx| {
                        if event.pressed_button == Some(MouseButton::Left)
                            && let Some(anchor) = drag.anchor.get()
                            && let Some(offset) = drag.offset(event.position)
                        {
                            let offset = offset.min(drag_input.read(cx).text().len());
                            drag_input.update(cx, |input, cx| {
                                input.select(anchor.min(offset)..anchor.max(offset), cx)
                            });
                            cx.notify();
                        }
                    }))
                    .child(
                        canvas(move |_, _, _| clear.clear(), |_, _, _, _| {})
                            .absolute()
                            .inset_0(),
                    )
                    .child(painted),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| {
                        let input = paint_input.read(cx);
                        let focused = input.focus().is_focused(window);
                        let pending_reveal = reveal.get();
                        if !focused && pending_reveal.is_none() {
                            return;
                        }
                        let caret = visual.caret(input.cursor()).or_else(|| {
                            input.text().trim().is_empty().then(|| {
                                Bounds::new(
                                    bounds.origin,
                                    gpui::size(px(1.5), window.line_height()),
                                )
                            })
                        });
                        if let Some(caret) = caret {
                            if focused && input.selection().is_empty() {
                                window.paint_quad(gpui::fill(caret, color));
                            }
                            if let Some(mode) = pending_reveal
                                && reveal_visual_caret(caret, &scroll, &padding, mode, window)
                            {
                                reveal.set(None);
                            }
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
    }

    pub(super) fn editor_view(
        &self,
        slot: usize,
        editor: &Editor,
        cx: &Context<Self>,
    ) -> AnyElement {
        let input = editor.input.clone();
        let scroll = self.panes[slot].scroll.clone();
        let padding = self.panes[slot].writing_padding.clone();
        let reveal = editor.reveal.clone();
        let writing = &self.appearance.typography;
        let paste_input = input.clone();
        let paste_path = editor.path.clone();
        let context_input = input.clone();
        let context_path = editor.path.clone();
        self.reference_input(slot, &editor.path, &editor.input, cx)
            .w_full()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    let offset = context_input.read(cx).offset_for_point(event.position, cx);
                    view.open_writing_menu(slot, &context_path, offset, event, window, cx);
                }),
            )
            .capture_action(cx.listener(move |view, _: &Paste, window, cx| {
                view.paste_image(&paste_path, &paste_input, window, cx);
            }))
            .text_size(px(writing.writing_size))
            .line_height(px(writing.line_height))
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, window, cx| {
                        if let Some(mode) = reveal.get()
                            && reveal_caret(input.read(cx), &scroll, &padding, mode, window, cx)
                        {
                            reveal.set(None);
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element()
    }

    #[cfg(test)]
    fn reading_rem(&self, cx: &App) -> Pixels {
        px(self.appearance.typography.writing_size / cx.theme().text_size(READING_TEXT_SIZE).0)
    }

    pub(super) fn reading_view(
        &self,
        slot: usize,
        path: &Path,
        text: &str,
        mode: ReadingMode,
        style: MarkdownStyle<'_>,
        cx: &Context<Self>,
    ) -> AnyElement {
        self.reading_view_scaled(slot, path, text, mode, style, None, cx)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn reading_view_scaled(
        &self,
        slot: usize,
        path: &Path,
        text: &str,
        mode: ReadingMode,
        style: MarkdownStyle<'_>,
        font_px: Option<f32>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors.clone();
        if text.trim().is_empty() && !matches!(mode, ReadingMode::Editing { .. }) {
            return div()
                .text_color(colors.fg_muted)
                .child("This document is empty.")
                .into_any_element();
        }
        let vault = self.vault.as_ref().unwrap();
        let source_start = match &mode {
            ReadingMode::Plain { start }
            | ReadingMode::ClickToEdit { start, .. }
            | ReadingMode::Editing { start, .. } => Some(*start),
            ReadingMode::ReadOnly => None,
        };
        let plugin_blocks = self.plugins.registered_block_languages();
        let document = self.panes[slot].markdown.get(
            vault,
            path,
            text,
            &self.plugins.revision,
            &plugin_blocks,
        );
        let (point_source, visual, active) = match mode {
            ReadingMode::ClickToEdit {
                start,
                chapter,
                visual,
            } => {
                let source_offset = document.source_offset.clone();
                let visual_source_offset = document.source_offset.clone();
                let workspace = cx.weak_entity();
                let page = path.to_owned();
                type PointClick = Rc<dyn Fn(usize, &mut Window, &mut App)>;
                let click: PointClick = Rc::new(move |offset, window, cx| {
                        let _ = workspace.update(cx, |view, cx| {
                            if chapter || view.panes[slot].document() == Some(page.as_path()) {
                                view.start_editor(
                                    slot,
                                    page.clone(),
                                    Some(start + source_offset(offset)),
                                    window,
                                    cx,
                                );
                            }
                        });
                    });
                let visual = references::VisualSelection {
                    geometry: visual,
                    source: document.markdown.clone(),
                    source_offset: Rc::new(move |offset| start + visual_source_offset(offset)),
                    selection: 0..0,
                    literal: None,
                    editing: false,
                };
                (Some((document.markdown.clone(), click)), Some(visual), None)
            }
            ReadingMode::Editing {
                start,
                cursor,
                visual,
                selection,
            } => {
                let source_offset = document.source_offset.clone();
                let visual = references::VisualSelection {
                    geometry: visual,
                    source: document.markdown.clone(),
                    source_offset: Rc::new(move |offset| start + source_offset(offset)),
                    selection,
                    literal: None,
                    editing: true,
                };
                (
                    None,
                    Some(visual),
                    Some((start, cursor.saturating_sub(start).min(text.len()))),
                )
            }
            _ => (None, None, None),
        };
        let base: Arc<Path> = Arc::from(vault.root.join(path.parent().unwrap_or(Path::new(""))));
        let from = path.to_owned();
        let task_path = from.clone();
        let task_workspace = cx.weak_entity();
        let workspace = cx.weak_entity();
        let writing = &self.appearance.typography;
        let scaled_size = font_px.unwrap_or(writing.writing_size);
        let rem = px(scaled_size / cx.theme().text_size(READING_TEXT_SIZE).0);
        let follow = Rc::new(move |url: &str, window: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            let _ = workspace.update(cx, |view, cx| view.follow(slot, &from, url, window, cx));
        });
        let hover_workspace = cx.weak_entity();
        let hover_from = path.to_owned();
        let spellcheck = (font_px.is_none()
            && vault
                .entries
                .get(path)
                .is_none_or(|entry| entry.kind != Kind::Outline))
            .then(|| self.active_spellchecker())
            .flatten();
        let active_caret = active.map(|(start, caret)| start + caret);
        let find = source_start.and_then(|start| {
            self.find_highlights_for(
                slot,
                path,
                start,
                document.markdown.clone(),
                document.source_offset.clone(),
                cx,
            )
        });
        let handlers = references::ReferenceHandlers {
            follow,
            hold: (self.mobile.is_some() && slot == 0).then(|| {
                let workspace = cx.weak_entity();
                let from = path.to_owned();
                Rc::new(move |url: &str, window: &mut Window, cx: &mut App| {
                    let _ = workspace.update(cx, |view, cx| {
                        view.hold_link(&from, url, false, window, cx);
                    });
                }) as _
            }),
            point: point_source,
            activate_on_down: self.mobile.is_none(),
            visual,
            spellcheck,
            active_caret,
            find,
            image: Some(self.markdown_image_controls(
                slot,
                path,
                base.clone(),
                source_start,
                document.source_offset.clone(),
                cx,
            )),
            toggle_task: source_start.map(|start| {
                Rc::new(move |offset, checked, window: &mut Window, cx: &mut App| {
                    let _ = task_workspace.update(cx, |view, cx| {
                        view.toggle_markdown_task(
                            slot,
                            &task_path,
                            start + offset,
                            checked,
                            window,
                            cx,
                        );
                    });
                }) as references::ToggleTask
            }),
            hover: Rc::new(move |source, target, cx| {
                let _ = hover_workspace.update(cx, |view, cx| {
                    if let Some((range, url, location)) = target
                        && let Some(target) = crate::vault::internal_path(url)
                            .or_else(|| view.vault.as_ref()?.resolve(&hover_from, url, false))
                            .map(HoverTarget::Document)
                            .or_else(|| {
                                external_link(url).then(|| HoverTarget::External(url.to_owned()))
                            })
                    {
                        view.show_link_hover(
                            slot,
                            LinkHover {
                                source,
                                target,
                                range,
                                location,
                                on_card: false,
                            },
                            cx,
                        );
                    } else {
                        view.leave_link_hover(slot, &source, cx);
                    }
                });
            }),
        };
        let font_size = px(scaled_size);
        let leading = (font_size * READING_LINE_SPACING).round();
        let gap = rem * 0.75;
        let render_blocks = |index: usize, blocks: &[MarkdownBlock]| {
            let id = ElementId::from(SharedString::from(format!(
                "{index}/{slot}/{}",
                path.display()
            )));
            references::render_blocks(
                id,
                blocks.to_vec(),
                handlers.clone(),
                references::MarkdownLayout {
                    size: READING_TEXT_SIZE,
                    body_px: Some(font_size),
                    base: Some(base.clone()),
                    image_radius: px(self.appearance.layout.corner_radius).into(),
                },
                document.blocks[index].tasks.clone(),
                cx,
            )
            .body_px(font_size)
            .into_any_element()
        };
        let active_block = active.and_then(|(_, caret)| document.active_block(caret));
        let anchor = self.panes[slot]
            .markdown_anchor
            .as_ref()
            .and_then(|target| {
                let (page, id) = target;
                (page == path)
                    .then(|| {
                        document
                            .blocks
                            .iter()
                            .position(|block| block.anchors.contains(id))
                    })
                    .flatten()
                    .map(|index| (index, target))
            });
        let geometry = handlers
            .visual
            .as_ref()
            .map(|visual| visual.geometry.clone());
        let start = source_start.unwrap_or(0);
        let field_source_start = start;
        let template_fields: Vec<crate::templates::TemplateField> = vault
            .entries
            .get(path)
            .and_then(|entry| self.templates.template_for(entry))
            .map(|tpl| tpl.fields.clone())
            .unwrap_or_default();
        let active_caret = active.map(|(start, caret)| start + caret);
        let blank_line = |span: Range<usize>, placeholder: bool| {
            let raw = text[span.clone()].to_owned();
            let geometry = geometry.clone();
            let show_prompt = placeholder
                && raw.is_empty()
                && active_caret != Some(start + span.start);
            let click_at = span.start;
            div()
                .id(("markdown-blank-line", start + span.start))
                .debug_selector(|| "markdown-blank-line".into())
                .relative()
                .w_full()
                .min_h(leading)
                .when(show_prompt, |line| {
                    line.cursor_text()
                        .text_color(colors.fg_muted.opacity(0.45))
                        .italic()
                        .child("Write here…")
                        .when(self.mobile.is_some(), |line| {
                            line.when_some(handlers.point.clone(), |line, (_, point)| {
                                line.on_click(move |event, window, cx| {
                                    if !event.modifiers().modified() {
                                        cx.stop_propagation();
                                        point(click_at, window, cx);
                                    }
                                })
                            })
                        })
                })
                .children(geometry.map(|geometry| {
                    canvas(
                        move |bounds, window, _| {
                            let mut positions = vec![(px(0.), start + span.start)];
                            if !raw.is_empty() {
                                let runs = [window.text_style().to_run(raw.len())];
                                let line = window.text_system().shape_line(
                                    raw.clone().into(),
                                    font_size,
                                    &runs,
                                    None,
                                );
                                positions.extend(raw.char_indices().skip(1).map(|(index, _)| {
                                    (line.x_for_index(index), start + span.start + index)
                                }));
                                positions.push((line.width, start + span.end));
                            }
                            geometry.add_region(bounds, positions);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0()
                }))
        };
        let blank = |span: Range<usize>| blank_line(span, false);

        let mut previous = None;
        let mut opening_seen = false;
        let mut sections = Sections::default();
        for (index, block) in document.blocks.iter().enumerate() {
            let is_field_block = matches!(
                sections.layout(),
                Some(SectionLayout::Fields | SectionLayout::Grid)
            ) && template_view::is_field_list(&block.nodes);
            let literal = active_block == Some(index) && block.shows_literal(text) && !is_field_block;
            if block.nodes.is_empty() && !literal {
                continue;
            }
            let mut lines = super::live::blank_lines(
                text,
                previous.unwrap_or(0),
                block.span.start,
                previous.is_some(),
                false,
            );
            if let Some(level) = block.heading {
                if sections.is_open_empty_prose() && !lines.is_empty() {
                    let first = lines.remove(0);
                    sections
                        .children()
                        .push(blank_line(first, true).into_any_element());
                }
                sections.close_from(
                    level,
                    slot,
                    self.appearance.typography.writing_size,
                    &self.interface_font,
                    cx,
                );
            }
            if !sections.is_collapsed() {
                let inside_property_card = matches!(
                    sections.layout(),
                    Some(SectionLayout::Fields | SectionLayout::Grid)
                );
                if !inside_property_card {
                    if previous.is_some() && lines.is_empty() {
                        sections.children().push(div().h(gap).into_any_element());
                    }
                    sections
                        .children()
                        .extend(lines.into_iter().map(|line| blank(line).into_any_element()));
                }
            }
            let mut started_section = false;
            if let Some(MarkdownBlock::Heading(level, inline)) = block.nodes.first()
                && let Some(section) = style.section(inline.text.trim())
            {
                sections.start(
                    inline.text.trim(),
                    *level,
                    section,
                    &self.panes[slot].template_toggled,
                );
                started_section = true;
            }
            if !started_section {
                sections.mark_body();
            }
            sections.record_tasks(&block.nodes);
            if sections.is_collapsed() && !literal {
                previous = Some(block.span.end);
                continue;
            }
            // Structured property cards render their section title as a compact quiet label, not an oversized H2.
            if started_section
                && matches!(
                    sections.layout(),
                    Some(SectionLayout::Fields | SectionLayout::Grid)
                )
            {
                previous = Some(block.span.end);
                continue;
            }

            let opening = block.nodes.iter().find_map(|node| match node {
                MarkdownBlock::Paragraph(paragraph) => Some(paragraph),
                _ => None,
            });
            let decorate = style.drop_cap
                && !opening_seen
                && opening.is_some()
                && block.rendered_source.is_none();
            opening_seen |= opening.is_some();
            let id = SharedString::from(format!("{index}/{}/{}", slot, path.display()));
            let preview_id = (ElementId::from(id.clone()), "preview");
            let child = if literal {
                let mut raw = text[block.span.clone()].to_owned();
                if raw.is_empty() || raw.ends_with('\n') {
                    raw.push('\u{200b}');
                }
                let mut literal_handlers = handlers.clone();
                literal_handlers.visual.as_mut().unwrap().literal =
                    Some(start + block.span.start..start + block.span.end);
                let mut styles = super::live::source_highlights(&raw, cx);
                let mut links: Vec<_> = vault
                    .editor_references(path, text)
                    .iter()
                    .filter_map(|mention| {
                        let from = mention.span.start.max(block.span.start);
                        let to = mention.span.end.min(block.span.end);
                        (from < to).then(|| {
                            let range = from - block.span.start..to - block.span.start;
                            if !mention.automatic {
                                styles.push((range.clone(), contwr::markdown::Style::Link));
                            }
                            (range, mention.url())
                        })
                    })
                    .collect();
                for link in crate::vault::written_links(&raw)
                    .into_iter()
                    .filter(|link| {
                        !link.wiki
                            && !link.label_span.is_empty()
                            && (external_link(&link.target) || link.target.starts_with('#'))
                    })
                {
                    styles.push((link.label_span.clone(), contwr::markdown::Style::Link));
                    links.push((link.label_span, link.target));
                }
                let inline = contwr::markdown::Inline {
                    text: raw,
                    styles,
                    links,
                    sources: Vec::new(),
                };
                if let Some(initial) = decorate.then(|| drop_cap_initial(&inline)).flatten() {
                    super::drop_cap::DropCap {
                        paragraph: Rc::new(inline),
                        initial,
                        handlers: literal_handlers,
                        id: id.into(),
                    }
                    .into_any_element()
                } else {
                    let role = block.heading.map_or(
                        references::InlineRole::Paragraph,
                        references::InlineRole::Heading,
                    );
                    references::formatted_fragment(
                        id.into(),
                        &inline,
                        role,
                        &literal_handlers,
                        &colors,
                        gpui::Rems(f32::from(font_size) / 16.0),
                        cx.theme().underline_thickness(),
                        None,
                    )
                }
            } else if let Some(rule) = style.scene_break
                && matches!(block.nodes.as_slice(), [MarkdownBlock::Rule])
            {
                div()
                    .py_2()
                    .text_center()
                    .text_color(colors.fg_muted)
                    .child(rule.to_owned())
                    .into_any_element()
            } else if let [
                MarkdownBlock::Code {
                    language: Some(lang),
                    text: code,
                    ..
                },
            ] = block.nodes.as_slice()
                && let Some(rendered) = self
                    .render_native_embed_block(slot, path, index, lang, code, cx)
                    .or_else(|| self.render_plugin_block(slot, path, index, lang, code, cx))
            {
                rendered
            } else if sections.layout() == Some(SectionLayout::Grid)
                && let Some(grid) = template_view::field_grid(
                    self,
                    slot,
                    field_source_start,
                    &template_fields,
                    &id,
                    &block.nodes,
                    &document.markdown,
                    sections.columns(),
                    &handlers,
                    cx,
                )
            {
                grid
            } else if sections.layout() == Some(SectionLayout::Fields)
                && let Some(fields) = template_view::field_list(
                    self,
                    slot,
                    field_source_start,
                    &template_fields,
                    &id,
                    &block.nodes,
                    &document.markdown,
                    &handlers,
                    cx,
                )
            {
                fields
            } else if decorate
                && let Some(paragraph) = opening
                && let Some(initial) = drop_cap_initial(paragraph)
                && let Some(at) = block
                    .nodes
                    .iter()
                    .position(|node| matches!(node, MarkdownBlock::Paragraph(_)))
            {
                let cap = super::drop_cap::DropCap {
                    paragraph: Rc::new(paragraph.clone()),
                    initial,
                    handlers: handlers.clone(),
                    id: id.into(),
                };
                column()
                    .gap(gap)
                    .children((at > 0).then(|| render_blocks(index, &block.nodes[..at])))
                    .child(cap)
                    .children(
                        (at + 1 < block.nodes.len())
                            .then(|| render_blocks(index, &block.nodes[at + 1..])),
                    )
                    .into_any_element()
            } else {
                render_blocks(index, &block.nodes).into_any_element()
            };
            let child = if !literal && let Some(at) = block.rendered_source {
                let offset = (document.source_offset)(at);
                div()
                    .id(preview_id)
                    .debug_selector(move || format!("markdown-preview-{index}"))
                    .relative()
                    .child(child)
                    .when(self.mobile.is_some(), |block| {
                        block.when_some(handlers.point.clone(), |block, (_, point)| {
                            block.on_click(move |event, window, cx| {
                                if !event.modifiers().modified() {
                                    cx.stop_propagation();
                                    point(at, window, cx);
                                }
                            })
                        })
                    })
                    .children(geometry.clone().map(|geometry| {
                        canvas(
                            move |bounds, _, _| {
                                geometry.add_region(
                                    bounds,
                                    vec![(bounds.size.width / 2., start + offset)],
                                );
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0()
                    }))
                    .into_any_element()
            } else if !literal
                && matches!(
                    block.nodes.as_slice(),
                    [MarkdownBlock::Rule | MarkdownBlock::Code { .. } | MarkdownBlock::Table { .. }]
                )
            {
                let at = block.span.start;
                div()
                    .id(preview_id)
                    .relative()
                    .child(child)
                    .when(self.mobile.is_some(), |block| {
                        block.when_some(handlers.point.clone(), |block, (_, point)| {
                            block.on_click(move |event, window, cx| {
                                if !event.modifiers().modified() {
                                    cx.stop_propagation();
                                    point(at, window, cx);
                                }
                            })
                        })
                    })
                    .children(geometry.clone().map(|geometry| {
                        canvas(
                            move |bounds, _, _| {
                                geometry.add_region(
                                    bounds,
                                    vec![(bounds.size.width / 2., start + at)],
                                );
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0()
                    }))
                    .into_any_element()
            } else {
                child
            };
            let child = if let Some((target_index, target)) = anchor
                && index == target_index
            {
                let target = target.clone();
                let workspace = cx.weak_entity();
                div()
                    .relative()
                    .child(child)
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, (), window, _| {
                                let workspace = workspace.clone();
                                let target = target.clone();
                                window.on_next_frame(move |_, cx| {
                                    let _ = workspace.update(cx, |view, cx| {
                                        let pane = &mut view.panes[slot];
                                        if pane.markdown_anchor.as_ref() == Some(&target) {
                                            pane.markdown_anchor = None;
                                            let scroll = &pane.scroll;
                                            let offset = scroll.offset();
                                            let y = offset.y + scroll.bounds().top() + px(22.)
                                                - bounds.top();
                                            scroll.set_offset(point(
                                                offset.x,
                                                y.clamp(-scroll.max_offset().y, px(0.)),
                                            ));
                                            cx.notify();
                                        }
                                    });
                                });
                            },
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .into_any_element()
            } else {
                child
            };
            let child = if self.appearance.layout.focus_mode
                && active.is_some()
                && active_block != Some(index)
            {
                div()
                    .debug_selector(move || format!("focus-dimmed-{index}"))
                    .opacity(0.38)
                    .child(child)
                    .into_any_element()
            } else {
                child
            };
            let child = if self.mobile.is_some() {
                super::documents::VisibleBlock {
                    child,
                    selected: active_block.is_some_and(|at| index.abs_diff(at) <= 1)
                        || anchor.is_some_and(|(at, _)| at == index),
                }
                .into_any_element()
            } else {
                child
            };
            sections.children().push(child);
            previous = Some(block.span.end);
        }
        let mut lines = super::live::blank_lines(
            text,
            previous.unwrap_or(0),
            text.len(),
            previous.is_some(),
            true,
        );
        if sections.is_open_empty_prose() && !lines.is_empty() {
            let first = lines.remove(0);
            sections
                .children()
                .push(blank_line(first, true).into_any_element());
        }
        if !sections.is_collapsed() {
            sections
                .children()
                .extend(lines.into_iter().map(|line| blank(line).into_any_element()));
        }
        column()
            .min_w_0()
            .text_size(font_size)
            .line_height(leading)
            .children(sections.finish(
                slot,
                self.appearance.typography.writing_size,
                &self.interface_font,
                cx,
            ))
            .into_any_element()
    }

    pub(super) fn markdown_source(&self, slot: usize, page: &Path, cx: &App) -> Result<String> {
        if let Some(editor) = self.panes[slot]
            .editors
            .get(page)
            .or_else(|| self.other_editor(slot, page))
        {
            return Ok(editor.input.read(cx).text().into());
        }
        let vault = self.vault.as_ref().context("Open a vault first")?;
        let entry = vault.entries.get(page).context("The page is missing")?;
        Ok(if entry.kind == Kind::Wiki {
            vault.editor_text(page, &entry.text)
        } else {
            templates::without_binding(&entry.text).into()
        })
    }

    // A rendered chapter or wiki entry can be changed without opening an
    // editor. On Android these edits still need the provider's conflict check.
    pub(super) fn save_rendered_markdown(
        &mut self,
        path: &Path,
        source: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if let Some(slot) = self.panes.iter().enumerate().position(|(slot, pane)| {
            matches!(pane.page, super::Page::Kanban(_))
                && self.native_kanban[slot]
                    .drawer
                    .as_ref()
                    .is_some_and(|drawer| drawer.card_path == path)
        }) {
            // The rendered task offset is in the complete Markdown file. Keep
            // the sheet's other fields and its save baseline in sync as well.
            let card = crate::kanban::KanbanCard::parse(&source, "")?;
            self.mutate_drawer_card(slot, window, cx, move |current| current.body = card.body);
            return Ok(());
        }
        let path = path.to_owned();
        self.mutate_vault(
            window,
            cx,
            move |vault| vault.save_editor_text(&path, source),
            |_, (), _, _| {},
        );
        Ok(())
    }

    fn toggle_markdown_task(
        &mut self,
        slot: usize,
        path: &Path,
        at: usize,
        checked: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let marker = |source: &str| {
            let span = at.checked_sub(1)?..at + 2;
            match source.get(span)? {
                "[ ]" | "[\t]" if checked => Some("x"),
                "[x]" | "[X]" if !checked => Some(" "),
                _ => None,
            }
        };
        if let Some(editor) = self.panes[slot]
            .editors
            .get(path)
            .or_else(|| self.other_editor(slot, path))
        {
            editor.input.update(cx, |input, cx| {
                if let Some(replacement) = marker(input.text()) {
                    let selection = input.selection();
                    input.select(at..at + 1, cx);
                    input.insert(replacement, window, cx);
                    input.select(selection, cx);
                }
            });
        } else if let Ok(mut source) = self.markdown_source(slot, path, cx)
            && let Some(replacement) = marker(&source)
        {
            source.replace_range(at..at + 1, replacement);
            if let Err(error) = self.save_rendered_markdown(path, source, window, cx) {
                self.set_status(error, cx);
            }
        }
        cx.notify();
    }
}

fn drop_cap_initial(paragraph: &contwr::markdown::Inline) -> Option<usize> {
    static INITIAL: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r#"^[“‘"«‹']*\p{L}\p{M}*"#).unwrap());
    let end = INITIAL.find(&paragraph.text)?.end();
    (end < paragraph.text.len()
        && !paragraph.links.iter().any(|(range, _)| range.start < end)
        && !paragraph.styles.iter().any(|(range, style)| {
            range.start < end
                && matches!(
                    style,
                    contwr::markdown::Style::Code
                        | contwr::markdown::Style::Math
                        | contwr::markdown::Style::Footnote
                )
        }))
    .then_some(end)
}

#[test]
fn drop_caps_keep_the_full_unicode_initial_and_skip_linked_openings() {
    let lead = "“E\u{301}";
    let mut paragraph = contwr::markdown::Inline {
        text: format!("{lead}lan” and more"),
        ..Default::default()
    };
    assert_eq!(drop_cap_initial(&paragraph), Some(lead.len()));
    paragraph
        .links
        .push((0..lead.len(), "https://example.com".into()));
    assert_eq!(drop_cap_initial(&paragraph), None);
}

#[gpui::test]
fn markdown_fragment_scrolls_to_an_explicit_heading_id(cx: &mut gpui::TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = crate::vault::Vault::open(directory.path()).unwrap();
    let page = vault.create(crate::vault::Kind::Text, "Anchors").unwrap();
    vault
        .save(
            &page,
            format!(
                "[Jump](#custom-id)\n\n{}## Destination {{#custom-id}}\n\n{}",
                "A paragraph.\n\n".repeat(32),
                "More text.\n\n".repeat(20),
            ),
        )
        .unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(gpui::size(px(900.), px(600.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, page.clone(), window, cx);
            view.panes[0].close_editor();
            view.follow(0, &page, "#custom-id", window, cx);
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    app.update(|window, cx| window.simulate_next_frame(cx));
    handle
        .update(cx, |view, _, _| {
            assert!(view.panes[0].markdown_anchor.is_none());
            assert!(view.panes[0].scroll.offset().y < -px(600.));
        })
        .unwrap();
}

#[gpui::test]
fn clicking_markdown_tasks_toggles_the_source_without_moving_the_caret(
    cx: &mut gpui::TestAppContext,
) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = crate::vault::Vault::open(directory.path()).unwrap();
    let page = vault.create(crate::vault::Kind::Text, "Tasks").unwrap();
    let source = "- [ ] Parent\n  - [X] Child\n\nAfter";
    vault.save(&page, source.into()).unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(gpui::size(px(1040.), px(720.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    let cursor = source.len();
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, page.clone(), window, cx);
            view.start_editor(0, page.clone(), Some(cursor), window, cx);
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    for (marker, label) in [("markdown-task-3", "Parent"), ("markdown-task-18", "Child")] {
        let bounds = app.debug_bounds(marker).expect(marker);
        let line = handle
            .update(cx, |view, _, _| {
                view.panes[0]
                    .editor()
                    .unwrap()
                    .visual
                    .caret(source.find(label).unwrap())
                    .unwrap()
            })
            .unwrap();
        assert!((bounds.center().y - line.center().y).abs() <= px(1.));
        app.simulate_click(bounds.center(), gpui::Modifiers::default());
    }
    handle
        .update(cx, |view, _, cx| {
            let editor = view.panes[0].editor().unwrap();
            let input = editor.input.read(cx);
            assert_eq!(input.cursor(), cursor);
            assert_eq!(input.text(), "- [x] Parent\n  - [ ] Child\n\nAfter");
            assert!(view.save_pane(0, cx));
        })
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(directory.path().join(&page)).unwrap(),
        "- [x] Parent\n  - [ ] Child\n\nAfter",
    );
    handle
        .update(cx, |view, _, cx| {
            view.panes[0].close_editor();
            cx.notify();
        })
        .unwrap();
    let marker = app.debug_bounds("markdown-task-3").unwrap();
    app.simulate_click(marker.center(), gpui::Modifiers::default());
    handle
        .update(cx, |view, _, _| assert!(view.panes[0].editor().is_none()))
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(directory.path().join(page)).unwrap(),
        "- [ ] Parent\n  - [ ] Child\n\nAfter",
    );
}

#[gpui::test]
fn rendered_math_and_mermaid_open_their_source_at_the_clicked_block(cx: &mut gpui::TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = crate::vault::Vault::open(directory.path()).unwrap();
    let page = vault.create(crate::vault::Kind::Wiki, "Research").unwrap();
    vault
        .save(
            &page,
            r"# Research

The fraction $\frac{1}{2}$ is inline.

$$
\sum_{k=1}^n k
$$

```math
\frac{a}{b}
```

```mermaid
flowchart TB
    Draft --> Review --> Revise --> Publish
```

End of the note."
                .into(),
        )
        .unwrap();
    let source = vault.editor_text(&page, &vault.entries[&page].text);
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(gpui::size(px(1040.), px(900.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, page.clone(), window, cx);
            view.panes[0].close_editor();
            cx.notify();
        })
        .unwrap();
    cx.run_until_parked();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    for (selector, syntax) in [
        ("markdown-preview-3", "```mermaid"),
        ("markdown-preview-1", "$$"),
        ("markdown-preview-2", "```math"),
        ("markdown-preview-0", r"$\frac"),
    ] {
        let offset = source.find(syntax).unwrap();
        app.run_until_parked();
        app.update(|window, cx| window.simulate_next_frame(cx));
        assert!(app.debug_bounds("latex-error").is_none());
        let bounds = app.debug_bounds(selector).expect(syntax);
        if syntax == "```mermaid" {
            assert!(bounds.size.height > px(140.), "{bounds:?}");
        }
        app.simulate_click(bounds.center(), gpui::Modifiers::default());
        handle
            .update(cx, |view, _, cx| {
                let input = view.panes[0].editor().unwrap().input.read(cx);
                assert_eq!(input.cursor(), offset, "{syntax}");
                assert_eq!(input.text(), source);
            })
            .unwrap();
        assert!(app.debug_bounds(selector).is_none());
    }
}

#[gpui::test]
fn rendered_formulas_match_the_writing_font_height(cx: &mut gpui::TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = crate::vault::Vault::open(directory.path()).unwrap();
    let page = vault.create(crate::vault::Kind::Text, "Formulas").unwrap();
    vault
        .save(
            &page,
            "Inline $\\rule{1em}{2em}$ math.\n\n$$\n\\rule{1em}{2em}\n$$\n\nEnd.".into(),
        )
        .unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(gpui::size(px(1040.), px(720.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, page.clone(), window, cx);
            view.panes[0].close_editor();
            cx.notify();
        })
        .unwrap();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    for setting in ["16", "28"] {
        let appearance = crate::config::write_preference(
            config.path(),
            crate::config::Preference::Size,
            setting,
        )
        .unwrap();
        let font_size = px(appearance.typography.writing_size);
        handle
            .update(cx, |view, _, cx| {
                view.update_theme(Ok(appearance), cx);
                cx.notify();
            })
            .unwrap();
        app.run_until_parked();
        app.update(|window, cx| window.simulate_next_frame(cx));
        let (height, rem) = handle
            .update(cx, |view, _, cx| {
                let text_system = cx.text_system();
                let font = text_system.resolve_font(&gpui::font(cx.theme().font_family.clone()));
                let x_height = text_system.x_height(font, font_size);
                (x_height * (2. / 0.431), view.reading_rem(cx))
            })
            .unwrap();
        let inline = app.debug_bounds("markdown-preview-0").unwrap().size.height;
        let display = app.debug_bounds("markdown-preview-1").unwrap().size.height;
        assert!((inline - height).abs() <= px(2.), "{setting}: {inline:?}");
        assert!(
            (display - rem - height).abs() <= px(2.),
            "{setting}: {display:?}"
        );
    }
}

#[gpui::test]
fn markdown_pastes_clipboard_images_as_rendered_vault_attachments(cx: &mut gpui::TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let mut vault = crate::vault::Vault::open(directory.path()).unwrap();
    let page = vault.create(crate::vault::Kind::Text, "Images").unwrap();
    cx.update(contwr::init_for_tests);
    let handle = cx.open_window(gpui::size(px(1040.), px(720.)), |window, cx| {
        Workspace::with_config_dir(
            Some(directory.path().to_owned()),
            config.path().to_owned(),
            window,
            cx,
        )
    });
    handle
        .update(cx, |view, window, cx| {
            view.open_document(0, page.clone(), window, cx);
        })
        .unwrap();
    let svg = include_bytes!("../../stwdiu_colored.svg");
    let image = gpui::Image::from_bytes(gpui::ImageFormat::Svg, svg.to_vec());
    let shortcut = if cfg!(target_os = "macos") {
        "cmd-v"
    } else {
        "ctrl-v"
    };
    cx.write_to_clipboard(gpui::ClipboardItem::new_image(&image));
    cx.simulate_keystrokes(handle.into(), shortcut);
    let asset = std::fs::read_dir(directory.path().join("Attachments"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(std::fs::read(&asset).unwrap(), svg);
    handle
        .update(cx, |view, _, cx| {
            let text = view.panes[0].editor().unwrap().input.read(cx).text();
            assert_eq!(
                text,
                format!(
                    "# Images\n\n![Pasted image](../Attachments/{})\n\n",
                    percent_encoding::utf8_percent_encode(
                        &asset.file_name().unwrap().to_string_lossy(),
                        percent_encoding::NON_ALPHANUMERIC,
                    )
                )
            );
            assert!(view.save_pane(0, cx));
        })
        .unwrap();
    cx.run_until_parked();
    let mut app = gpui::VisualTestContext::from_window(handle.into(), cx);
    assert!(app.debug_bounds("markdown-picture").is_some());
}
