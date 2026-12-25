use std::{ops::Range, rc::Rc, sync::Arc};

use contwr::controls::Checkbox;
use contwr::theme::{ActiveTheme, Palette, TextSize};
use contwr::markdown::{Inline, Latex, MarkdownBlock, MarkdownRenderer, Style};
use gpui::prelude::*;
use gpui::{
    AbsoluteLength, AnyElement, App, Bounds, ElementId, FontStyle, FontWeight, HighlightStyle,
    Hsla, InteractiveText, IntoElement, MouseButton, ParentElement, Pixels, Rems,
    StrikethroughStyle, Styled, StyledText, TextLayout, UnderlineStyle, Window, canvas,
    combine_highlights, div, fill, point, px, relative, size,
};

use super::markdown_images::MarkdownPicture;
use crate::vault::is_automatic_mention;

pub(super) fn paint_reference(bounds: Bounds<Pixels>, color: Hsla, window: &mut Window) {
    let y = (bounds.bottom() - px(4.)).round();
    let mut x = bounds.left().ceil();
    while x < bounds.right() {
        let dot = Bounds::new(point(x, y), size(px(1.).min(bounds.right() - x), px(1.)));
        window.paint_quad(fill(dot, color));
        x += px(3.);
    }
}

type FollowLink = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type HoverReference =
    Rc<dyn Fn(ElementId, Option<(Range<usize>, &str, gpui::Point<Pixels>)>, &mut App)>;
pub(super) type ToggleTask = Rc<dyn Fn(usize, bool, &mut Window, &mut App)>;
pub(super) type DrawImage = Rc<dyn Fn(ElementId, &MarkdownBlock, AnyElement) -> AnyElement>;
type PointSource = Rc<dyn Fn(usize, &mut Window, &mut App)>;

#[derive(Clone)]
pub(super) struct VisualSelection {
    pub(super) geometry: Rc<super::visual_text::VisualText>,
    pub(super) source: Rc<str>,
    pub(super) source_offset: Rc<dyn Fn(usize) -> usize>,
    pub(super) selection: Range<usize>,
    pub(super) literal: Option<Range<usize>>,
    pub(super) editing: bool,
}

#[derive(Clone)]
pub(super) struct FindHighlights {
    pub(super) source: Rc<str>,
    pub(super) source_offset: Rc<dyn Fn(usize) -> usize>,
    pub(super) matches: Rc<Vec<Range<usize>>>,
    pub(super) active: Option<usize>,
}

#[derive(Clone)]
pub(super) struct ReferenceHandlers {
    pub(super) follow: FollowLink,
    pub(super) hold: Option<FollowLink>,
    pub(super) hover: HoverReference,
    pub(super) point: Option<(Rc<str>, PointSource)>,
    pub(super) activate_on_down: bool,
    pub(super) visual: Option<VisualSelection>,
    pub(super) toggle_task: Option<ToggleTask>,
    pub(super) image: Option<DrawImage>,
    pub(super) spellcheck: Option<Rc<crate::spellcheck::Spellchecker>>,
    pub(super) active_caret: Option<usize>,
    pub(super) find: Option<FindHighlights>,
}
    pub(super) struct MarkdownLayout {
    pub(super) size: TextSize,
    pub(super) body_px: Option<Pixels>,
    pub(super) base: Option<Arc<std::path::Path>>,
    pub(super) image_radius: AbsoluteLength,
}

struct Drawing {
    layout: MarkdownLayout,
    handlers: ReferenceHandlers,
    colors: Palette,
    body_size: Rems,
    rule: Pixels,
    math_scale: f32,
    pointable: bool,
    tasks: std::cell::RefCell<std::vec::IntoIter<usize>>,
}

struct ListItem {
    checked: Option<bool>,
    marker: Option<usize>,
    blocks: Vec<MarkdownBlock>,
}

/// Draw Markdown blocks directly through `MarkdownRenderer`'s paragraph, heading, list, and image hooks.
pub(super) fn render_blocks(
    id: impl Into<ElementId>,
    mut blocks: Vec<MarkdownBlock>,
    handlers: ReferenceHandlers,
    layout: MarkdownLayout,
    tasks: Vec<usize>,
    cx: &App,
) -> MarkdownRenderer {
    let theme = cx.theme();
    let math_scale = math_font_scale(cx, &theme.font_family);
    prepare_math_blocks(&mut blocks, math_scale);
    let pointable = handlers.point.is_some()
        || handlers.visual.is_some()
        || handlers.spellcheck.is_some()
        || handlers.find.is_some();
    Rc::new(Drawing {
        body_size: theme.text_size(layout.size),
        colors: theme.colors.clone(),
        rule: theme.underline_thickness(),
        math_scale,
        pointable,
        tasks: std::cell::RefCell::new(tasks.into_iter()),
        layout,
        handlers,
    })
    .render(id.into(), Rc::from(blocks), 0)
}

impl Drawing {
    fn renderer(&self, id: ElementId, blocks: Rc<[MarkdownBlock]>) -> MarkdownRenderer {
        let follow = self.handlers.follow.clone();
        let mut renderer = MarkdownRenderer::blocks(id, blocks)
            .text_size(self.layout.size)
            .on_link(move |url, window, cx| follow(url, window, cx));
        if let Some(body_px) = self.layout.body_px {
            renderer = renderer.body_px(body_px);
        }
        if let Some(base) = &self.layout.base {
            renderer = renderer.base(base.clone());
        }
        renderer
    }

    fn render(
        self: &Rc<Self>,
        id: ElementId,
        blocks: Rc<[MarkdownBlock]>,
        depth: usize,
    ) -> MarkdownRenderer {
        let drawing_p = self.clone();
        let drawing_h = self.clone();
        let drawing_l = self.clone();
        let drawing_i = self.clone();
        self.renderer(id, blocks)
            .paragraph(move |id, inline| {
                if inline.styles.iter().any(|(_, style)| *style == Style::Math) {
                    let mut inline = inline.clone();
                    for (range, style) in &mut inline.styles {
                        if *style == Style::Link
                            && inline
                                .links
                                .iter()
                                .any(|(link, url)| link == range && is_automatic_mention(url))
                        {
                            *style = Style::Underline;
                        }
                    }
                    scale_inline_math(&mut inline, drawing_p.math_scale);
                    return drawing_p
                        .renderer(id, Rc::from([MarkdownBlock::Paragraph(inline)]))
                        .into_any_element();
                }
                if !drawing_p.pointable && inline.links.is_empty() {
                    return drawing_p
                        .renderer(id, Rc::from([MarkdownBlock::Paragraph(inline.clone())]))
                        .into_any_element();
                }
                drawing_p.inline(id, inline, None)
            })
            .heading(move |id, level, inline| {
                if inline.styles.iter().any(|(_, style)| *style == Style::Math) {
                    let mut inline = inline.clone();
                    for (range, style) in &mut inline.styles {
                        if *style == Style::Link
                            && inline
                                .links
                                .iter()
                                .any(|(link, url)| link == range && is_automatic_mention(url))
                        {
                            *style = Style::Underline;
                        }
                    }
                    scale_inline_math(&mut inline, drawing_h.math_scale);
                    return drawing_h
                        .renderer(id, Rc::from([MarkdownBlock::Heading(level, inline)]))
                        .into_any_element();
                }
                drawing_h.inline(id, inline, Some(level))
            })
            .list(move |id, start, items| {
                let converted: Vec<ListItem> = items
                    .iter()
                    .map(|(checked, blocks)| ListItem {
                        checked: *checked,
                        marker: checked.and_then(|_| drawing_l.tasks.borrow_mut().next()),
                        blocks: blocks.clone(),
                    })
                    .collect();
                drawing_l.list(id, start, depth, &converted)
            })
            .image(move |id, block| {
                let MarkdownBlock::Image { alt, url, link, .. } = block else {
                    return drawing_i
                        .renderer(id, Rc::from([block.clone()]))
                        .into_any_element();
                };
                let picture = MarkdownPicture {
                    id: id.clone(),
                    alt: alt.clone(),
                    url: url.clone(),
                    base: drawing_i.layout.base.clone(),
                    radius: drawing_i.layout.image_radius,
                }
                .into_any_element();
                if let Some(draw) = &drawing_i.handlers.image {
                    draw(id, block, picture)
                } else if let Some(address) = link {
                    let address = address.clone();
                    let follow = drawing_i.handlers.follow.clone();
                    div()
                        .id(id)
                        .role(gpui::Role::Link)
                        .aria_label(alt.clone())
                        .tab_index(0)
                        .cursor_pointer()
                        .child(picture)
                        .on_click(move |_, window, cx| follow(&address, window, cx))
                        .into_any_element()
                } else {
                    picture
                }
            })
    }

    fn inline(&self, id: ElementId, inline: &Inline, heading: Option<u8>) -> AnyElement {
        let size: AbsoluteLength = self
            .layout
            .body_px
            .map_or_else(|| self.body_size.into(), Into::into);
        formatted_inline(
            id,
            inline,
            heading,
            &self.handlers,
            &self.colors,
            size,
            self.rule,
        )
    }

    fn list(
        self: &Rc<Self>,
        id: ElementId,
        start: Option<u64>,
        depth: usize,
        items: &[ListItem],
    ) -> AnyElement {
        let normal_bullet = match depth {
            0 => "•",
            1 => "◦",
            _ => "▪",
        };
        let body_px = self.layout.body_px;
        let row_gap = body_px.map(|p| (p * 0.22).max(px(1.)));
        let gutter_gap = body_px.map(|p| (p * 0.45).max(px(2.)));
        let gutter_w = body_px.map(|p| (p * 1.15).max(px(6.)));
        let compact_checkbox = body_px.filter(|&p| p < px(11.0));
        let marker_h: AbsoluteLength = body_px
            .map(|p| AbsoluteLength::Pixels(p * 1.6))
            .unwrap_or_else(|| (self.body_size * 1.6).into());

        div()
            .flex()
            .flex_col()
            .map(|d| match row_gap {
                Some(g) => d.gap(g),
                None => d.gap_1(),
            })
            .children(items.iter().enumerate().map(|(index, item)| {
                let item_id: ElementId = (id.clone(), format!("item-{index}")).into();
                let marker = if let Some(checked) = item.checked {
                    let click = self.handlers.toggle_task.clone().zip(item.marker);
                    let offset = item.marker;
                    let control = if let Some(px_size) = compact_checkbox {
                        let box_size = (px_size * 0.92).max(px(4.5));
                        let mut mini = div()
                            .id((item_id.clone(), "checkbox-mini"))
                            .size(box_size)
                            .rounded((box_size * 0.25).max(px(1.)))
                            .border_1()
                            .border_color(if checked {
                                self.colors.accent
                            } else {
                                self.colors.border_strong
                            })
                            .bg(if checked {
                                self.colors.accent
                            } else {
                                self.colors.surface
                            });
                        if let Some((toggle, offset)) = click {
                            mini = mini.cursor_pointer().on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                toggle(offset, !checked, window, cx);
                            });
                        }
                        mini.into_any_element()
                    } else {
                        let mut checkbox = Checkbox::new((item_id.clone(), "checkbox"), checked)
                            .name("Toggle task")
                            .disabled(click.is_none());
                        if let Some((toggle, offset)) = click {
                            checkbox = checkbox.on_change(move |checked, window, cx| {
                                cx.stop_propagation();
                                toggle(offset, checked, window, cx);
                            });
                        }
                        checkbox.into_any_element()
                    };
                    div()
                        .id((item_id.clone(), "task-marker"))
                        .debug_selector(move || {
                            format!("markdown-task-{}", offset.unwrap_or(index))
                        })
                        .h(marker_h)
                        .flex()
                        .items_center()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(control)
                        .into_any_element()
                } else {
                    div()
                        .text_color(self.colors.fg_muted)
                        .when(start.is_none(), |mark| {
                            mark.debug_selector(move || format!("markdown-bullet-{depth}"))
                        })
                        .child(start.map_or_else(
                            || normal_bullet.to_owned(),
                            |first| format!("{}.", first + index as u64),
                        ))
                        .into_any_element()
                };
                div()
                    .flex()
                    .map(|d| match gutter_gap {
                        Some(g) => d.gap(g),
                        None => d.gap_2(),
                    })
                    .child(
                        div()
                            .flex_none()
                            .map(|d| match gutter_w {
                                Some(w) => d.min_w(w),
                                None => d.min_w_5(),
                            })
                            .flex()
                            .justify_end()
                            .child(marker),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .map(|d| match row_gap {
                                Some(g) => d.gap(g),
                                None => d.gap_1(),
                            })
                            .children(item.blocks.iter().enumerate().map(|(part, block)| {
                                self.render(
                                    (item_id.clone(), format!("body-{part}")).into(),
                                    Rc::from([block.clone()]),
                                    depth + 1,
                                )
                            })),
                    )
            }))
            .into_any_element()
    }
}

fn prepare_math_blocks(blocks: &mut [MarkdownBlock], math_scale: f32) {
    for block in blocks {
        match block {
            MarkdownBlock::Math(tex) => {
                if let Some(scaled) = scaled_tex(tex, math_scale) {
                    *tex = scaled;
                }
            }
            MarkdownBlock::Code { language, text, .. } if language.as_deref() == Some("math") => {
                let tex = scaled_tex(text, math_scale).unwrap_or_else(|| std::mem::take(text));
                *block = MarkdownBlock::Math(tex);
            }
            MarkdownBlock::Quote(body)
            | MarkdownBlock::Footnote { body, .. }
            | MarkdownBlock::Alert { body, .. } => {
                prepare_math_blocks(body, math_scale);
            }
            MarkdownBlock::List { items, .. } => {
                for (_, body) in items {
                    prepare_math_blocks(body, math_scale);
                }
            }
            MarkdownBlock::Table { head, rows, .. } => {
                for cell in head.iter_mut().chain(rows.iter_mut().flatten()) {
                    prepare_math_blocks(cell, math_scale);
                }
            }
            _ => {}
        }
    }
}

fn math_font_scale(cx: &App, family: &gpui::SharedString) -> f32 {
    const TEX_X_HEIGHT: f32 = 0.431;
    let text_system = cx.text_system();
    let font = text_system.resolve_font(&gpui::font(family.clone()));
    let x_height = text_system.x_height(font, px(1.)).as_f32();
    if x_height.is_finite() && x_height > 0. {
        x_height / TEX_X_HEIGHT
    } else {
        1.2 // The default writing font, DejaVu Serif, has an x-height of about 0.52 em.
    }
}

fn scaled_tex(tex: &str, scale: f32) -> Option<String> {
    // MarkdownRenderer already passes the writing size to RaTeX. Scale the formula's ink to match the prose.
    // RaTeX's font-size wrapper preserves display style and all relative script sizes.
    let scaled = format!("\\htmlStyle{{font-size:{scale:.3}em}}{{{tex}\n}}");
    Latex::parse("scaled-formula", &scaled).ok()?;
    Some(scaled)
}

fn scale_inline_math(inline: &mut Inline, scale: f32) {
    let mut formulas: Vec<_> = inline
        .styles
        .iter()
        .filter(|(range, style)| *style == Style::Math && !range.is_empty())
        .map(|(range, _)| range.clone())
        .collect();
    formulas.sort_unstable_by_key(|range| range.start);
    for range in formulas.into_iter().rev() {
        let Some(scaled) = scaled_tex(&inline.text[range.clone()], scale) else {
            continue;
        };
        let extra = scaled.len() - range.len();
        let end = range.end;
        inline.text.replace_range(range, &scaled);
        for at in inline
            .styles
            .iter_mut()
            .map(|(range, _)| range)
            .chain(inline.links.iter_mut().map(|(range, _)| range))
            .flat_map(|range| [&mut range.start, &mut range.end])
            .chain(inline.sources.iter_mut().map(|(start, ..)| start))
        {
            if *at >= end {
                *at += extra;
            }
        }
    }
}

#[test]
fn scaling_inline_math_keeps_neighboring_styles_and_formula_links() {
    let source = "[$x$](https://example.com) then $y$ and **bold**";
    let tree = contwr::markdown::markdown_tree(source);
    let reader = contwr::markdown::MarkdownReader::joined(source, &tree);
    let mut blocks = Vec::new();
    reader.block(&tree.children().unwrap()[0], &mut blocks);
    let [MarkdownBlock::Paragraph(inline)] = blocks.as_mut_slice() else {
        panic!("expected a paragraph");
    };
    scale_inline_math(inline, 1.2);
    let x = scaled_tex("x", 1.2).unwrap();
    let y = scaled_tex("y", 1.2).unwrap();
    assert_eq!(inline.text, format!("{x} then {y} and bold"));
    let [(range, url)] = inline.links.as_slice() else {
        panic!("expected the formula link");
    };
    assert_eq!(&inline.text[range.clone()], x);
    assert_eq!(url, "https://example.com");
    assert!(inline.styles.iter().any(|(range, style)| {
        *style == Style::Strong && &inline.text[range.clone()] == "bold"
    }));
    assert!(scaled_tex("x^{", 1.2).is_none());
}

#[derive(Clone, Copy)]
pub(super) enum InlineRole {
    Paragraph,
    Heading(u8),
    DropCap(Pixels),
}

fn formatted_inline(
    id: ElementId,
    inline: &Inline,
    heading: Option<u8>,
    handlers: &ReferenceHandlers,
    colors: &Palette,
    body_size: AbsoluteLength,
    rule: Pixels,
) -> AnyElement {
    let role = heading.map_or(InlineRole::Paragraph, InlineRole::Heading);
    formatted_fragment(id, inline, role, handlers, colors, body_size, rule, None)
}

pub(super) fn inline_highlights(
    inline: &Inline,
    colors: &Palette,
    rule: Pixels,
) -> Vec<(Range<usize>, HighlightStyle)> {
    inline
        .styles
        .iter()
        .filter_map(|(range, style)| {
            let highlight = match style {
                Style::Strong => HighlightStyle {
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                },
                Style::Emphasis => HighlightStyle {
                    font_style: Some(FontStyle::Italic),
                    ..Default::default()
                },
                Style::Strike => HighlightStyle {
                    strikethrough: Some(StrikethroughStyle {
                        thickness: rule,
                        color: Some(colors.fg_muted),
                    }),
                    ..Default::default()
                },
                Style::Code | Style::Math => HighlightStyle {
                    background_color: Some(colors.sunken),
                    color: Some(colors.fg),
                    ..Default::default()
                },
                Style::Link
                    if inline
                        .links
                        .iter()
                        .any(|(link, url)| link == range && is_automatic_mention(url)) =>
                {
                    return None;
                }
                Style::Link => HighlightStyle {
                    underline: Some(UnderlineStyle {
                        thickness: rule,
                        color: Some(colors.link.opacity(0.4)),
                        wavy: false,
                    }),
                    color: Some(colors.link),
                    ..Default::default()
                },
                Style::Footnote => HighlightStyle {
                    color: Some(colors.fg_subtle),
                    ..Default::default()
                },
                Style::Underline => HighlightStyle {
                    underline: Some(UnderlineStyle {
                        thickness: rule,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                Style::Mark => HighlightStyle {
                    background_color: Some(colors.warning_subtle),
                    ..Default::default()
                },
            };
            Some((range.clone(), highlight))
        })
        .collect()
}

pub(super) fn inline_runs(
    highlights: &[(Range<usize>, HighlightStyle)],
    span: Range<usize>,
    style: &gpui::TextStyle,
) -> Vec<gpui::TextRun> {
    let highlights = highlights.iter().filter_map(|(range, highlight)| {
        let start = span.start.max(range.start);
        let end = span.end.min(range.end);
        (start < end).then_some((start..end, *highlight))
    });
    let mut at = span.start;
    let mut runs = Vec::new();
    for (range, highlight) in combine_highlights(highlights, []) {
        if at < range.start {
            runs.push(style.to_run(range.start - at));
        }
        let length = range.len();
        at = range.end;
        runs.push(style.clone().highlight(highlight).to_run(length));
    }
    if at < span.end {
        runs.push(style.to_run(span.end - at));
    }
    runs
}

pub(super) fn inline_fragment(paragraph: &Inline, span: Range<usize>) -> Inline {
    let intersect = |range: &Range<usize>| {
        let start = range.start.max(span.start);
        let end = range.end.min(span.end);
        (start < end).then(|| start - span.start..end - span.start)
    };
    Inline {
        text: paragraph.text[span.clone()].to_owned(),
        styles: paragraph
            .styles
            .iter()
            .filter_map(|(range, style)| Some((intersect(range)?, *style)))
            .collect(),
        links: paragraph
            .links
            .iter()
            .filter_map(|(range, url)| Some((intersect(range)?, url.clone())))
            .collect(),
        sources: Vec::new(),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn formatted_fragment(
    id: ElementId,
    inline: &Inline,
    role: InlineRole,
    handlers: &ReferenceHandlers,
    colors: &Palette,
    body_size: impl Into<AbsoluteLength>,
    rule: Pixels,
    original: Option<(&Inline, usize)>,
) -> AnyElement {
    let body_size = body_size.into();
    let heading = match role {
        InlineRole::Heading(level) => Some(level),
        _ => None,
    };
    let references: Vec<_> = inline
        .links
        .iter()
        .filter(|(_, url)| is_automatic_mention(url))
        .map(|(range, _)| range.clone())
        .collect();
    let mut highlights = inline_highlights(inline, colors, rule);
    let offsets = handlers.visual.as_ref().map(|visual| {
        let (original, start) = original.unwrap_or((inline, 0));
        let end = start + inline.text.len();
        if let Some(literal) = &visual.literal {
            return inline
                .text
                .char_indices()
                .map(|(index, _)| index)
                .chain(std::iter::once(inline.text.len()))
                .map(|index| (index, (literal.start + start + index).min(literal.end)))
                .collect();
        }
        source_offsets(original, &visual.source, start..end)
            .into_iter()
            .map(|(index, source)| (index - start, (visual.source_offset)(source)))
            .collect::<Vec<_>>()
    });
    if let Some(checker) = &handlers.spellcheck
        && !matches!(role, InlineRole::DropCap(_))
    {
        let mut skip_ranges: Vec<Range<usize>> = inline
            .styles
            .iter()
            .filter(|(_, style)| matches!(style, Style::Code | Style::Math | Style::Footnote))
            .map(|(range, _)| range.clone())
            .collect();
        if handlers
            .visual
            .as_ref()
            .and_then(|visual| visual.literal.as_ref())
            .is_some()
        {
            skip_ranges.extend(literal_spell_skip_ranges(&inline.text));
        }
        let caret = handlers.active_caret.and_then(|source_caret| {
            let map = offsets.as_deref()?;
            let first = map.first()?.1;
            let last = map.last()?.1;
            (first..=last).contains(&source_caret).then(|| {
                map.iter()
                    .min_by_key(|(_, source)| source.abs_diff(source_caret))
                    .map_or(0, |(display, _)| *display)
            })
        });
        for range in checker.misspelled_ranges(&inline.text, &skip_ranges, caret) {
            highlights.push((
                range,
                HighlightStyle {
                    underline: Some(UnderlineStyle {
                        thickness: rule,
                        color: Some(colors.danger.opacity(0.85)),
                        wavy: true,
                    }),
                    ..Default::default()
                },
            ));
        }
    }
    if let Some(find) = &handlers.find
        && !find.matches.is_empty()
    {
        let find_offsets;
        let map = if let Some(existing) = offsets.as_deref() {
            existing
        } else {
            let (original, start) = original.unwrap_or((inline, 0));
            let end = start + inline.text.len();
            find_offsets = source_offsets(original, &find.source, start..end)
                .into_iter()
                .map(|(index, source)| (index - start, (find.source_offset)(source)))
                .collect::<Vec<_>>();
            &find_offsets
        };
        if let (Some(&(_, first)), Some(&(_, last))) = (map.first(), map.last()) {
            for (index, range) in find.matches.iter().enumerate() {
                if range.end <= first || range.start >= last {
                    continue;
                }
                let display = super::visual_text::display_range(map, range);
                if !display.is_empty() {
                    let is_active = find.active == Some(index);
                    highlights.push((
                        display,
                        HighlightStyle {
                            background_color: Some(if is_active {
                                colors.accent.opacity(0.42)
                            } else {
                                colors.accent.opacity(0.18)
                            }),
                            ..Default::default()
                        },
                    ));
                }
            }
        }
    }
    let selection = handlers
        .visual
        .as_ref()
        .zip(offsets.as_deref())
        .filter(|(visual, offsets)| !visual.selection.is_empty() && !offsets.is_empty())
        .map(|(visual, offsets)| super::visual_text::display_range(offsets, &visual.selection));
    let text =
        StyledText::new(inline.text.clone()).with_highlights(combine_highlights(highlights, []));
    let layout = text.layout().clone();
    let (ranges, urls): (Vec<_>, Vec<_>) = inline.links.iter().cloned().unzip();
    let follow = handlers.follow.clone();
    let editing = handlers
        .visual
        .as_ref()
        .is_some_and(|visual| visual.editing);
    let hover = handlers.hover.clone();
    let leave = hover.clone();
    let hover_layout = layout.clone();
    let hover_links = inline.links.clone();
    let hover_id = id.clone();
    let leave_id = hover_id.clone();
    let color = colors.fg_muted;
    let has_references = !references.is_empty();
    div()
        .id(ElementId::NamedChild(
            Arc::new(id.clone()),
            "references".into(),
        ))
        .when(has_references, |block| {
            block.debug_selector(|| "formatted-reference-block".into())
        })
        .when_some(heading, |block, level| {
            block.debug_selector(move || format!("markdown-heading-level-{level}"))
        })
        .when(
            handlers.activate_on_down && handlers.point.is_some() && !inline.links.is_empty(),
            |block| {
                let layout = layout.clone();
                let links = inline.links.clone();
                block.on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    if event.modifiers.modified() {
                        return;
                    }
                    if let Ok(at) = layout.index_for_position(event.position)
                        && links.iter().any(|(range, _)| range.contains(&at))
                    {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                })
            },
        )
        .when(!handlers.activate_on_down, |block| {
            block.when_some(handlers.point.clone(), |block, (source, point)| {
                let layout = layout.clone();
                let (original, start) = original.unwrap_or((inline, 0));
                let original = original.clone();
                let inline = inline.clone();
                block.on_click(move |event, window, cx| {
                    if event.modifiers().modified() {
                        return;
                    }
                    if let Ok(at) = layout.index_for_position(event.position())
                        && inline.links.iter().any(|(range, _)| range.contains(&at))
                    {
                        return;
                    }
                    let at = layout
                        .index_for_position(event.position())
                        .unwrap_or_else(|near| near);
                    if let Some(offset) = source_offset(&original, &source, start + at) {
                        cx.stop_propagation();
                        point(offset, window, cx);
                    }
                })
            })
        })
        .on_mouse_move(move |event, _, cx| {
            let target = hover_layout
                .index_for_position(event.position)
                .ok()
                .and_then(|index| hover_links.iter().find(|(range, _)| range.contains(&index)))
                .map(|(range, url)| (range.clone(), url.as_str(), event.position));
            hover(hover_id.clone(), target, cx);
        })
        .on_hover(move |inside, _, cx| {
            if !inside {
                leave(leave_id.clone(), None, cx);
            }
        })
        .relative()
        .when_some(
            handlers.hold.clone().filter(|_| !inline.links.is_empty()),
            |block, hold| {
                let layout = layout.clone();
                let links = inline.links.clone();
                block.child(super::mobile::link_hold(move |position, window, cx| {
                    let Ok(index) = layout.index_for_position(position) else {
                        return false;
                    };
                    let Some((_, url)) = links.iter().find(|(range, _)| range.contains(&index))
                    else {
                        return false;
                    };
                    hold(url, window, cx);
                    true
                }))
            },
        )
        .text_color(match role {
            InlineRole::DropCap(_) => colors.accent,
            InlineRole::Heading(6) => color,
            _ => colors.fg,
        })
        .map(|field| match role {
            InlineRole::DropCap(size) => field
                .debug_selector(|| "chapter-drop-cap".into())
                .text_size(size)
                .line_height(size),
            _ => field,
        })
        .when_some(heading, |field, level| {
            let scale = heading_scale(level);
            let field = match body_size {
                AbsoluteLength::Pixels(p) => field.pt(p * 0.35).text_size(p * scale),
                AbsoluteLength::Rems(r) => field.pt_2().text_size(r * scale),
            };
            field
                .line_height(relative(1.3))
                .font_weight(FontWeight::BOLD)
        })
        .when_some(selection, |block, selection| {
            let layout = layout.clone();
            let color = colors.selection;
            block.child(
                canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        inline_range_bounds(&layout, std::slice::from_ref(&selection), |bounds| {
                            window.paint_quad(fill(bounds, color));
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
        })
        .map(|block| {
            if cfg!(target_os = "android") && !editing && !ranges.is_empty() {
                // A short tap can start and end between frames. InteractiveText
                // installs its mouse-up handler on the frame after mouse-down.
                let layout = layout.clone();
                block.child(text).on_click(move |event, window, cx| {
                    if let Ok(at) = layout.index_for_position(event.position())
                        && let Some(ix) = ranges.iter().position(|range| range.contains(&at))
                    {
                        follow(&urls[ix], window, cx);
                    }
                })
            } else {
                block.child(InteractiveText::new(id, text).on_click(
                    ranges,
                    move |ix, window, cx| {
                        if !editing || window.modifiers().secondary(cx) {
                            follow(&urls[ix], window, cx);
                        }
                    },
                ))
            }
        })
        .when_some(
            handlers
                .visual
                .as_ref()
                .zip(offsets)
                .map(|(visual, offsets)| (visual.geometry.clone(), offsets, layout.clone())),
            |block, (geometry, offsets, layout)| {
                block.child(
                    canvas(
                        move |_, _, _| geometry.add(layout, offsets),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
            },
        )
        .child(
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    paint_formatted_references(&layout, &references, color, window);
                },
            )
            .absolute()
            .inset_0(),
        )
        .into_any_element()
}

fn source_offsets(inline: &Inline, source: &str, range: Range<usize>) -> Vec<(usize, usize)> {
    let mut offsets = Vec::new();
    for (index, (start, span, _)) in inline.sources.iter().enumerate() {
        let end = inline
            .sources
            .get(index + 1)
            .map_or(inline.text.len(), |(next, ..)| *next);
        if end < range.start || *start > range.end {
            continue;
        }
        let Some(drawn) = inline.text.get(*start..end) else {
            continue;
        };
        let Some(mut raw) = source.get(span.clone()) else {
            continue;
        };
        if raw == drawn {
            offsets.extend(
                drawn
                    .char_indices()
                    .map(|(at, _)| (start + at, span.start + at))
                    .filter(|(at, _)| range.contains(at)),
            );
        } else {
            for (at, ch) in drawn.char_indices() {
                let (written, count) = written_character(raw, ch);
                raw = written;
                if range.contains(&(start + at)) {
                    offsets.push((start + at, span.end - raw.len()));
                }
                raw = &raw[count..];
            }
        }
    }
    if let Some(end) = source_offset(inline, source, range.end) {
        offsets.push((range.end, end));
    }
    offsets
}

fn written_character(mut written: &str, ch: char) -> (&str, usize) {
    if written.starts_with('\\') && written[1..].starts_with(ch) && ch.is_ascii_punctuation() {
        written = &written[1..];
    }
    let count = match written.chars().next() {
        Some('&') if ch != '&' || written.starts_with("&amp;") => {
            written.find(';').map_or(1, |end| end + 1)
        }
        Some('\r') if written.starts_with("\r\n") => 2,
        _ => written.chars().next().map_or(0, char::len_utf8),
    };
    (written, count)
}

pub(super) fn source_offset(inline: &Inline, source: &str, at: usize) -> Option<usize> {
    let next = inline.sources.partition_point(|(start, ..)| *start <= at);
    let (start, span, _) = inline.sources.get(next.checked_sub(1)?)?;
    let end = inline
        .sources
        .get(next)
        .map_or(inline.text.len(), |(next, ..)| *next);
    let drawn = inline.text.get(*start..end)?;
    let mut written = source.get(span.clone())?;
    let target = at - start;
    if written == drawn {
        return Some(span.start + target.min(written.len()));
    }
    for (index, ch) in drawn.char_indices() {
        let (raw, count) = written_character(written, ch);
        written = raw;
        if index >= target {
            return Some(span.end - written.len());
        }
        written = &written[count..];
    }
    Some(span.end - written.len())
}

pub(super) fn heading_scale(level: u8) -> f32 {
    match level {
        1 => 2.25,
        2 => 1.75,
        3 => 1.5,
        4 => 1.25,
        5 => 1.125,
        _ => 1.0,
    }
}

fn paint_formatted_references(
    layout: &TextLayout,
    ranges: &[Range<usize>],
    color: Hsla,
    window: &mut Window,
) {
    inline_range_bounds(layout, ranges, |bounds| {
        paint_reference(bounds, color, window)
    });
}

fn inline_range_bounds(
    layout: &TextLayout,
    ranges: &[Range<usize>],
    mut visit: impl FnMut(Bounds<Pixels>),
) {
    let height = layout.line_height();
    let mut origin = layout.bounds().origin;
    let mut offset = 0;
    for line in layout.line_layouts() {
        let shaped = &line.unwrapped_layout;
        let mut start = 0;
        for end in line
            .wrap_boundaries()
            .iter()
            .map(|wrap| shaped.runs[wrap.run_ix].glyphs[wrap.glyph_ix].index)
            .chain([line.len()])
        {
            let left = shaped.x_for_index(start);
            for range in ranges {
                let from = range.start.max(offset + start);
                let to = range.end.min(offset + end);
                if from < to {
                    let x1 = shaped.x_for_index(from - offset);
                    let x2 = shaped.x_for_index(to - offset);
                    visit(Bounds::new(
                        origin + point(x1 - left, px(0.)),
                        size(x2 - x1, height),
                    ));
                }
            }
            origin.y += height;
            start = end;
        }
        offset += line.len() + 1;
    }
}

fn literal_spell_skip_ranges(text: &str) -> Vec<Range<usize>> {
    let mut skips = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if text[i..].starts_with("<!--") {
            let end = text[i + 4..]
                .find("-->")
                .map_or(bytes.len(), |pos| i + 4 + pos + 3);
            skips.push(i..end);
            i = end;
        } else if bytes[i] == b'`' {
            let tick_count = bytes[i..].iter().take_while(|&&b| b == b'`').count();
            let marker = &text[i..i + tick_count];
            if let Some(rel) = text[i + tick_count..].find(marker) {
                let end = i + tick_count + rel + tick_count;
                skips.push(i..end);
                i = end;
            } else {
                i += tick_count;
            }
        } else if bytes[i] == b'$' {
            let count = if bytes.get(i + 1) == Some(&b'$') { 2 } else { 1 };
            let marker = &text[i..i + count];
            if let Some(rel) = text[i + count..].find(marker) {
                let end = i + count + rel + count;
                skips.push(i..end);
                i = end;
            } else {
                i += count;
            }
        } else if text[i..].starts_with("](") {
            if let Some(rel) = text[i + 2..].find(')') {
                let end = i + 2 + rel + 1;
                skips.push(i + 1..end);
                i = end;
            } else {
                i += 2;
            }
        } else {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    skips
}
