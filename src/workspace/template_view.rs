use contwr::theme::corner_radius;
use contwr::icons::resolve_icon;
use contwr::layout::column;
use contwr::layout::icon;
use contwr::layout::row;
use contwr::layout::small_label;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use contwr::controls::{Button, ButtonVariant};
use contwr::icons::IconName;
use contwr::theme::{ActiveTheme, ControlSize};
use contwr::markdown::{Inline, MarkdownBlock, Style};
use gpui::{
    AnyElement, App, Context, ElementId, FontWeight, IntoElement, MouseButton, ParentElement,
    SharedString, Styled, Window, div, prelude::*, px, relative,
};

use crate::{
    templates::{SectionLayout, SectionStyle, SectionTone, TemplateField, TemplateFieldKind},
};

use super::{
    Form, Workspace,
    markdown_view::READING_TEXT_SIZE,
    references::{self, InlineRole, ReferenceHandlers},
};

#[derive(Default)]
pub(super) struct Sections {
    root: Vec<AnyElement>,
    open: Vec<Section>,
}

struct Section {
    heading: SharedString,
    level: u8,
    style: SectionStyle,
    collapsed: bool,
    has_body: bool,
    tasks_done: usize,
    tasks_total: usize,
    children: Vec<AnyElement>,
}

impl Sections {
    pub(super) fn children(&mut self) -> &mut Vec<AnyElement> {
        self.open
            .last_mut()
            .map_or(&mut self.root, |section| &mut section.children)
    }

    pub(super) fn start(
        &mut self,
        heading: &str,
        level: u8,
        style: SectionStyle,
        toggled: &HashSet<String>,
    ) {
        let default_collapsed = style.layout == SectionLayout::Collapsed;
        let is_toggled = toggled.contains(heading);
        let collapsed = if default_collapsed {
            !is_toggled
        } else if style.collapsible {
            is_toggled
        } else {
            false
        };
        self.open.push(Section {
            heading: heading.to_owned().into(),
            level,
            style,
            collapsed,
            has_body: false,
            tasks_done: 0,
            tasks_total: 0,
            children: Vec::new(),
        });
    }

    pub(super) fn mark_body(&mut self) {
        if let Some(section) = self.open.last_mut() {
            section.has_body = true;
        }
    }

    pub(super) fn is_open_empty_prose(&self) -> bool {
        self.open.last().is_some_and(|section| {
            !section.collapsed
                && !section.has_body
                && !matches!(
                    section.style.layout,
                    SectionLayout::Fields | SectionLayout::Grid
                )
        })
    }

    pub(super) fn layout(&self) -> Option<SectionLayout> {
        self.open.last().map(|section| section.style.layout)
    }

    pub(super) fn columns(&self) -> u8 {
        self.open
            .last()
            .and_then(|section| section.style.columns)
            .unwrap_or(2)
            .clamp(1, 4)
    }

    pub(super) fn is_collapsed(&self) -> bool {
        self.open.iter().any(|section| section.collapsed)
    }

    pub(super) fn record_tasks(&mut self, blocks: &[MarkdownBlock]) {
        let Some(section) = self.open.last_mut() else {
            return;
        };
        if section.style.layout != SectionLayout::Checklist {
            return;
        }
        count_tasks(blocks, &mut section.tasks_done, &mut section.tasks_total);
    }

    pub(super) fn close_from(
        &mut self,
        level: u8,
        slot: usize,
        writing_size: f32,
        ui_font: &SharedString,
        cx: &Context<Workspace>,
    ) {
        let colors = &cx.theme().colors;
        while self
            .open
            .last()
            .is_some_and(|section| section.level >= level)
        {
            let mut section = self.open.pop().unwrap();
            let tone = match section.style.tone {
                SectionTone::Neutral => colors.border,
                SectionTone::Accent => colors.accent,
                SectionTone::Success => colors.success,
                SectionTone::Warning => colors.warning,
                SectionTone::Danger => colors.danger,
            };
            let heading_key = section.heading.to_string();
            let is_property_card = matches!(
                section.style.layout,
                SectionLayout::Fields | SectionLayout::Grid
            );
            let collapsible =
                section.style.collapsible || section.style.layout == SectionLayout::Collapsed;
            let checklist_progress =
                section.style.layout == SectionLayout::Checklist && section.tasks_total > 0;

            let selector_heading = section.heading.clone();
            let mut container = column()
                .debug_selector(move || format!("template-section/{selector_heading}"))
                .min_w_0();

            // Structured property sheets use Wiki's quiet surface card; prose sections breathe directly on the writing paper.
            container = match section.style.layout {
                SectionLayout::Fields | SectionLayout::Grid => container
                    .gap_2()
                    .px_4()
                    .py_3()
                    .rounded(corner_radius(cx))
                    .bg(colors.surface),
                SectionLayout::Banner => container
                    .px_4()
                    .py_3()
                    .rounded(corner_radius(cx))
                    .bg(colors.surface.blend(if section.style.tone == SectionTone::Neutral {
                        colors.accent.opacity(0.05)
                    } else {
                        tone.opacity(0.07)
                    })),
                SectionLayout::Callout => container
                    .pl_4()
                    .py_1()
                    .border_l_2()
                    .border_color(if section.style.tone == SectionTone::Neutral {
                        colors.accent.opacity(0.65)
                    } else {
                        tone.opacity(0.65)
                    }),
                SectionLayout::Quote => container
                    .pl_4()
                    .py_1()
                    .border_l_2()
                    .border_color(colors.border)
                    .italic(),
                SectionLayout::Collapsed | SectionLayout::Checklist => container.pt_1(),
                SectionLayout::Card => {
                    if section.style.tone == SectionTone::Neutral {
                        container
                            .pt_3()
                            .border_t_1()
                            .border_color(colors.border.opacity(0.35))
                    } else {
                        container
                            .pl_3p5()
                            .py_0p5()
                            .border_l_2()
                            .border_color(tone.opacity(0.45))
                    }
                }
            };

            if is_property_card && !section.collapsed {
                container = container.child(
                    div()
                        .font_family(ui_font.clone())
                        .child(small_label(section.heading.clone(), colors.fg_muted)),
                );
            }

            if collapsible && section.collapsed {
                let toggle_key = heading_key.clone();
                container = container.child(
                    row()
                        .id(SharedString::from(format!(
                            "section-toggle-{slot}-{heading_key}"
                        )))
                        .gap_1p5()
                        .items_center()
                        .min_w_0()
                        .cursor_pointer()
                        .py_0p5()
                        .text_color(colors.fg_muted)
                        .hover(|s| s.text_color(colors.fg))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(icon(IconName::ChevronRight, colors.fg_muted))
                        .child(
                            div()
                                .text_size(px(writing_size * 1.15))
                                .line_height(relative(1.3))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(section.heading.clone()),
                        )
                        .when_some(section.style.badge.clone(), |r, badge| {
                            r.child(
                                div()
                                    .font_family(ui_font.clone())
                                    .pl_1()
                                    .text_size(px(11.5))
                                    .text_color(colors.fg_muted)
                                    .child(badge),
                            )
                        })
                        .on_click(cx.listener(move |view, _, _, cx| {
                            let set = &mut view.panes[slot].template_toggled;
                            if !set.remove(&toggle_key) {
                                set.insert(toggle_key.clone());
                            }
                            cx.notify();
                        })),
                );
            } else {
                // Keep any badge / checklist progress quiet and compact.
                if section.style.badge.is_some() || checklist_progress {
                    let icon_tint = if section.style.tone == SectionTone::Neutral {
                        colors.fg_muted
                    } else {
                        tone
                    };
                    let mut bar = row()
                        .font_family(ui_font.clone())
                        .gap_2()
                        .items_center()
                        .justify_between();
                    let mut left = row().gap_1p5().items_center().min_w_0();
                    if let Some(badge) = &section.style.badge {
                        if let Some(icon_name) = &section.style.icon {
                            left = left.child(icon(
                                resolve_icon(Some(icon_name), IconName::Bookmark),
                                icon_tint,
                            ));
                        }
                        left = left.child(
                            div()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if section.style.tone == SectionTone::Neutral {
                                    colors.fg_muted
                                } else {
                                    tone
                                })
                                .child(badge.clone()),
                        );
                    }
                    bar = bar.child(left);
                    if checklist_progress {
                        let pct =
                            (section.tasks_done as f32 / section.tasks_total as f32).clamp(0., 1.);
                        let bar_tint = if section.style.tone == SectionTone::Neutral {
                            colors.accent
                        } else {
                            tone
                        };
                        bar = bar.child(
                            row()
                                .gap_2()
                                .items_center()
                                .child(
                                    div()
                                        .w(px(64.))
                                        .h(px(3.))
                                        .rounded_full()
                                        .bg(colors.border)
                                        .overflow_hidden()
                                        .child(div().h_full().w(relative(pct)).bg(bar_tint)),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(colors.fg_muted)
                                        .child(format!(
                                            "{}/{}",
                                            section.tasks_done, section.tasks_total
                                        )),
                                ),
                        );
                    }
                    container = container.child(bar);
                }

                // Inline chevron right beside the heading when expanded (no floating "Collapse" line).
                if collapsible && !section.children.is_empty() {
                    let first = section.children.remove(0);
                    let toggle_key = heading_key.clone();
                    container = container.child(
                        row()
                            .items_center()
                            .gap_1p5()
                            .min_w_0()
                            .child(
                                div()
                                    .id(SharedString::from(format!(
                                        "section-toggle-{slot}-{heading_key}"
                                    )))
                                    .flex_shrink_0()
                                    .cursor_pointer()
                                    .p_0p5()
                                    .rounded(corner_radius(cx))
                                    .hover(|s| s.bg(colors.hover))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .child(icon(IconName::ChevronDown, colors.fg_muted))
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        let set = &mut view.panes[slot].template_toggled;
                                        if !set.remove(&toggle_key) {
                                            set.insert(toggle_key.clone());
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(div().flex_1().min_w_0().child(first)),
                    );
                }
                container = container.children(section.children);
            }
            self.children().push(container.into_any_element());
        }
    }

    pub(super) fn finish(
        mut self,
        slot: usize,
        writing_size: f32,
        ui_font: &SharedString,
        cx: &Context<Workspace>,
    ) -> Vec<AnyElement> {
        self.close_from(0, slot, writing_size, ui_font, cx);
        self.root
    }
}

pub(super) fn is_field_list(blocks: &[MarkdownBlock]) -> bool {
    extract_field_items(blocks).is_some()
}

fn count_tasks(blocks: &[MarkdownBlock], done: &mut usize, total: &mut usize) {
    for block in blocks {
        if let MarkdownBlock::List { items, .. } = block {
            for (task, nested) in items {
                if let Some(checked) = task {
                    *total += 1;
                    if *checked {
                        *done += 1;
                    }
                }
                count_tasks(nested, done, total);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn field_list(
    view: &Workspace,
    slot: usize,
    source_start: usize,
    template_fields: &[TemplateField],
    id: &SharedString,
    blocks: &[MarkdownBlock],
    source: &str,
    handlers: &ReferenceHandlers,
    cx: &Context<Workspace>,
) -> Option<AnyElement> {
    let items = extract_field_items(blocks)?;
    let theme = cx.theme();
    let colors = &theme.colors;
    let body_size = theme.text_size(READING_TEXT_SIZE);
    let rule = theme.underline_thickness();
    let mut list = column().debug_selector(|| "template-fields".into());
    let last = items.len().saturating_sub(1);
    for (index, item) in items.into_iter().enumerate() {
        let label_el = references::formatted_fragment(
            ElementId::from(SharedString::from(format!("{id}/field/{index}/label"))),
            &item.label,
            InlineRole::Paragraph,
            handlers,
            colors,
            body_size,
            rule,
            Some((item.inline, 0)),
        );
        let value_el = render_field_value(
            view,
            slot,
            source_start,
            template_fields,
            &item,
            source,
            format!("{id}/field/{index}"),
            handlers,
            cx,
        )?;
        list = list.child(
            row()
                .items_start()
                .gap_3()
                .py_1p5()
                .when(index < last, |r| {
                    r.border_b_1().border_color(colors.border.opacity(0.45))
                })
                .child(
                    div()
                        .w(relative(0.28))
                        .min_w_0()
                        .text_color(colors.fg_muted)
                        .child(label_el),
                )
                .child(div().flex_1().min_w_0().w_full().child(value_el)),
        );
    }
    Some(list.into_any_element())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn field_grid(
    view: &Workspace,
    slot: usize,
    source_start: usize,
    template_fields: &[TemplateField],
    id: &SharedString,
    blocks: &[MarkdownBlock],
    source: &str,
    columns: u8,
    handlers: &ReferenceHandlers,
    cx: &Context<Workspace>,
) -> Option<AnyElement> {
    let items = extract_field_items(blocks)?;
    let theme = cx.theme();
    let colors = &theme.colors;
    let body_size = theme.text_size(READING_TEXT_SIZE);
    let rule = theme.underline_thickness();
    let mut cells = div().debug_selector(|| "template-grid".into()).gap_y_2p5();
    for (index, item) in items.into_iter().enumerate() {
        let label_el = references::formatted_fragment(
            ElementId::from(SharedString::from(format!("{id}/grid/{index}/label"))),
            &item.label,
            InlineRole::Paragraph,
            handlers,
            colors,
            body_size,
            rule,
            Some((item.inline, 0)),
        );
        let value_el = render_field_value(
            view,
            slot,
            source_start,
            template_fields,
            &item,
            source,
            format!("{id}/grid/{index}"),
            handlers,
            cx,
        )?;
        cells = cells.child(
            column()
                .min_w_0()
                .gap_0p5()
                .pb_2()
                .border_b_1()
                .border_color(colors.border.opacity(0.45))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.fg_muted)
                        .child(label_el),
                )
                .child(div().min_w_0().w_full().child(value_el)),
        );
    }
    Some(
        contwr::layout::grid(
            SharedString::from(format!("{id}/grid")),
            u16::from(columns.clamp(1, 4)),
            px(164.),
            px(20.),
            cells,
        )
        .into_any_element(),
    )
}

#[allow(clippy::too_many_arguments)]
fn render_field_value(
    view: &Workspace,
    slot: usize,
    source_start: usize,
    template_fields: &[TemplateField],
    item: &ParsedField<'_>,
    source: &str,
    id_prefix: String,
    handlers: &ReferenceHandlers,
    cx: &Context<Workspace>,
) -> Option<AnyElement> {
    let label_offset = references::source_offset(item.inline, source, 0)?;
    let line_start_in_body = source[..label_offset]
        .rfind('\n')
        .map_or(0, |pos| pos + 1);
    let abs_line_start = source_start + line_start_in_body;
    let form = Form::TemplateField(abs_line_start);

    let colors = &cx.theme().colors;
    let select_options = template_fields
        .iter()
        .find(|spec| {
            spec.kind == TemplateFieldKind::Select
                && !spec.options.is_empty()
                && (spec.label.eq_ignore_ascii_case(&item.label.text)
                    || spec.key.eq_ignore_ascii_case(&item.label.text))
        })
        .map(|spec| spec.options.clone());

    if view.platform().inline_forms && view.form == Some((slot, form)) {
        let current_value = item.value.to_owned();
        let ui_font = view.interface_font.clone();
        return Some(
            column()
                .id(("template-inline-field", abs_line_start))
                .debug_selector(|| "template-inline-field".into())
                .w_full()
                .min_w_0()
                .gap_1p5()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down_out(cx.listener(move |view, _, window, cx| {
                    if view.form == Some((slot, form)) {
                        let text = view.form_input.read(cx).text().to_owned();
                        view.submit_template_field(slot, abs_line_start, &text, window, cx);
                    }
                }))
                .child(view.form_input.clone())
                .when_some(select_options, |col, options| {
                    col.child(
                        row()
                            .font_family(ui_font)
                            .flex_wrap()
                            .gap_1()
                            .children(options.into_iter().enumerate().map(|(opt_idx, opt)| {
                                let selected = opt.eq_ignore_ascii_case(&current_value);
                                let pick = opt.clone();
                                div()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .child(
                                        Button::new(
                                            SharedString::from(format!(
                                                "tfield-opt-{abs_line_start}-{opt_idx}"
                                            )),
                                            opt,
                                        )
                                        .size(ControlSize::Sm)
                                        .variant(if selected {
                                            ButtonVariant::Subtle
                                        } else {
                                            ButtonVariant::Ghost
                                        })
                                        .on_click(cx.listener(move |view, _, window, cx| {
                                            view.submit_template_field(
                                                slot,
                                                abs_line_start,
                                                &pick,
                                                window,
                                                cx,
                                            );
                                        })),
                                    )
                            })),
                    )
                })
                .into_any_element(),
        );
    }

    let label_name = item.label.text.clone();
    let is_empty = item.value.is_empty();
    let selector = if is_empty {
        format!("empty-template-field/{label_name}")
    } else {
        format!("template-field/{label_name}")
    };
    let display = if is_empty {
        div()
            .id(gpui::SharedString::from(format!("{id_prefix}/empty-value")))
            .text_color(colors.fg_muted.opacity(0.65))
            .hover(|s| s.text_color(colors.fg_muted))
            .child("Set value")
            .into_any_element()
    } else {
        let theme = cx.theme();
        let value =
            references::inline_fragment(item.inline, item.value_start..item.inline.text.len());
        references::formatted_fragment(
            ElementId::from(SharedString::from(format!("{id_prefix}/value"))),
            &value,
            InlineRole::Paragraph,
            handlers,
            colors,
            theme.text_size(READING_TEXT_SIZE),
            theme.underline_thickness(),
            Some((item.inline, item.value_start)),
        )
        .into_any_element()
    };

    Some(
        div()
            .id(("template-field-cell", abs_line_start))
            .debug_selector(move || selector.clone())
            .w_full()
            .min_w_0()
            .cursor_text()
            .when(view.touch_ui(), |cell| cell.min_h(px(36.)).py_1())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &gpui::MouseDownEvent, window, cx| {
                    if event.modifiers.secondary(cx) {
                        return;
                    }
                    cx.stop_propagation();
                    view.show_form(slot, form, window, cx);
                }),
            )
            .child(display)
            .into_any_element(),
    )
}

struct ParsedField<'a> {
    inline: &'a Inline,
    label: Inline,
    value: &'a str,
    value_start: usize,
}

fn extract_field_items(blocks: &[MarkdownBlock]) -> Option<Vec<ParsedField<'_>>> {
    let [MarkdownBlock::List { start: None, items }] = blocks else {
        return None;
    };
    let mut parsed = Vec::with_capacity(items.len());
    for (task, blocks) in items {
        let [MarkdownBlock::Paragraph(inline)] = blocks.as_slice() else {
            return None;
        };
        if task.is_some() || inline.styles.iter().any(|(_, style)| *style == Style::Math) {
            return None;
        }
        let label_end = inline.styles.iter().find_map(|(range, style)| {
            (*style == Style::Strong && range.start == 0 && !range.is_empty()).then_some(range.end)
        })?;
        let tail = &inline.text[label_end..];
        let value = if tail.trim().is_empty() {
            ""
        } else {
            tail.trim_start().strip_prefix(':')?.trim_start()
        };
        let value_start = inline.text.len() - value.len();
        let label = references::inline_fragment(inline, 0..label_end);
        parsed.push(ParsedField {
            inline,
            label,
            value,
            value_start,
        });
    }
    Some(parsed)
}

fn parse_field_line(line: &str) -> Option<(String, String)> {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
        i += 1;
    }
    if i + 1 >= bytes.len()
        || !matches!(bytes[i], b'-' | b'*' | b'+')
        || !matches!(bytes[i + 1], b' ' | b'\t')
    {
        return None;
    }
    i += 2;
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
        i += 1;
    }
    let delim = if line[i..].starts_with("**") {
        "**"
    } else if line[i..].starts_with("__") {
        "__"
    } else {
        return None;
    };
    let label_start = i + delim.len();
    let close_rel = line[label_start..].find(delim)?;
    if close_rel == 0 {
        return None;
    }
    let after_bold = label_start + close_rel + delim.len();
    let rest = &line[after_bold..];
    let trimmed_rest = rest.trim_start_matches([' ', '\t']);
    if let Some(after_colon) = trimmed_rest.strip_prefix(':') {
        let colon_pos = line.len() - trimmed_rest.len();
        let prefix = line[..=colon_pos].to_owned();
        let value = after_colon.trim().to_owned();
        Some((prefix, value))
    } else if trimmed_rest.is_empty() {
        let prefix = format!("{}:", &line[..after_bold]);
        Some((prefix, String::new()))
    } else {
        None
    }
}

impl Workspace {
    fn template_field_document(&self, slot: usize, cx: &App) -> Option<(PathBuf, String)> {
        let path = self.panes[slot].document()?.to_owned();
        let text = if let Some(editor) = self.panes[slot]
            .editors
            .get(&path)
            .or_else(|| self.other_editor(slot, &path))
        {
            editor.input.read(cx).text().to_owned()
        } else {
            self.markdown_source(slot, &path, cx).ok()?
        };
        Some((path, text))
    }

    pub(super) fn template_field_value(
        &self,
        slot: usize,
        line_start: usize,
        cx: &App,
    ) -> Option<String> {
        let (_, source) = self.template_field_document(slot, cx)?;
        if line_start > source.len() || !source.is_char_boundary(line_start) {
            return None;
        }
        let line_end = source[line_start..]
            .find(['\r', '\n'])
            .map_or(source.len(), |pos| line_start + pos);
        let (_, value) = parse_field_line(&source[line_start..line_end])?;
        Some(value)
    }

    pub(super) fn save_template_field(
        &mut self,
        slot: usize,
        line_start: usize,
        raw_value: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((path, source)) = self.template_field_document(slot, cx) else {
            return true;
        };
        if line_start > source.len() || !source.is_char_boundary(line_start) {
            return true;
        }
        let line_end = source[line_start..]
            .find(['\r', '\n'])
            .map_or(source.len(), |pos| line_start + pos);
        let Some((prefix, _)) = parse_field_line(&source[line_start..line_end]) else {
            return true;
        };
        let cleaned = raw_value.replace(['\r', '\n'], " ");
        let cleaned = cleaned.trim();
        let replacement = if cleaned.is_empty() {
            prefix
        } else {
            format!("{prefix} {cleaned}")
        };
        if replacement == source[line_start..line_end] {
            return true;
        }

        if let Some(editor) = self.panes[slot]
            .editors
            .get(&path)
            .or_else(|| self.other_editor(slot, &path))
        {
            editor.input.update(cx, |input, cx| {
                input.select(line_start..line_end, cx);
                input.insert_deferred(&replacement, cx);
            });
            return true;
        }

        let mut updated = source;
        updated.replace_range(line_start..line_end, &replacement);
        match self.save_template_markdown(&path, updated, cx) {
            Ok(()) => true,
            Err(error) => {
                self.set_status(error, cx);
                false
            }
        }
    }

    pub(super) fn submit_template_field(
        &mut self,
        slot: usize,
        line_start: usize,
        raw_value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.save_template_field(slot, line_start, raw_value, cx) {
            self.close_form(window, cx);
        }
    }

    fn save_template_markdown(
        &mut self,
        path: &Path,
        body: String,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let vault = self.vault.as_mut().ok_or_else(|| anyhow::anyhow!("No open vault"))?;
        vault.save_editor_text(path, body)?;
        self.sync_mobile(cx);
        cx.notify();
        Ok(())
    }
}
