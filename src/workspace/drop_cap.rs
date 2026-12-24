use std::{ops::Range, rc::Rc};

use stwdiu_ui::theme::ActiveTheme;
use stwdiu_ui::markdown::Inline;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, InteractiveElement, IntoElement, LayoutId, ParentElement, Pixels,
    SharedString, TextStyle, Window, div, point, px, relative, size,
};

use super::{
    markdown_view::READING_TEXT_SIZE,
    references::{self, InlineRole, ReferenceHandlers},
};

pub(super) struct DropCap {
    pub(super) paragraph: Rc<Inline>,
    pub(super) initial: usize,
    pub(super) handlers: ReferenceHandlers,
    pub(super) id: ElementId,
}

struct Flow {
    cap_width: Pixels,
    split: usize,
    head_height: Pixels,
    height: Pixels,
    cap_size: Pixels,
}

fn flow(
    paragraph: &Inline,
    initial: usize,
    width: Pixels,
    style: &TextStyle,
    highlights: &[(Range<usize>, gpui::HighlightStyle)],
    rem: Pixels,
    window: &Window,
) -> Flow {
    let font_size = style.font_size.to_pixels(rem);
    let line_height = style.line_height_in_pixels(rem);
    let cap_size = font_size * 3.;
    let cap_width = window
        .text_system()
        .shape_line(
            SharedString::from(&paragraph.text[..initial]),
            cap_size,
            &references::inline_runs(highlights, 0..initial, style),
            None,
        )
        .width
        .ceil()
        + font_size * 0.4;
    let narrow = (width - cap_width).max(px(1.));
    let end = paragraph.text.len();
    let shape = |range: Range<usize>, width| {
        if range.is_empty() {
            return Default::default();
        }
        window
            .text_system()
            .shape_text(
                SharedString::from(&paragraph.text[range.clone()]),
                font_size,
                &references::inline_runs(highlights, range, style),
                Some(width),
                None,
            )
            .unwrap_or_default()
    };
    let rows_beside = (cap_size / line_height).ceil() as usize;
    let mut offset = initial;
    let mut row_starts = Vec::new();
    for line in shape(initial..end, narrow) {
        row_starts.push(offset);
        row_starts.extend(line.wrap_boundaries.iter().map(|boundary| {
            offset + line.unwrapped_layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix].index
        }));
        offset += line.len() + 1;
    }
    let split = row_starts.get(rows_beside).copied().unwrap_or(end);
    let head_height = line_height * rows_beside.min(row_starts.len()).max(1) as f32;
    let tail_rows: usize = shape(split..end, width)
        .iter()
        .map(|line| line.wrap_boundaries.len() + 1)
        .sum();
    Flow {
        cap_width,
        split,
        head_height,
        height: head_height.max(cap_size) + line_height * tail_rows as f32,
        cap_size,
    }
}

impl Element for DropCap {
    type RequestLayoutState = ();
    type PrepaintState = Vec<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let paragraph = self.paragraph.clone();
        let initial = self.initial;
        let mut style = gpui::Style::default();
        style.size.width = relative(1.).into();
        let text_style = window.text_style();
        let rem = window.rem_size();
        let highlights = references::inline_highlights(
            &paragraph,
            &cx.theme().colors,
            cx.theme().underline_thickness(),
        );
        let id = window.request_measured_layout(style, move |known, available, window, _| {
            let width = known
                .width
                .or(match available.width {
                    AvailableSpace::Definite(width) => Some(width),
                    _ => None,
                })
                .unwrap_or(px(480.))
                .max(px(1.));
            size(
                width,
                flow(
                    &paragraph,
                    initial,
                    width,
                    &text_style,
                    &highlights,
                    rem,
                    window,
                )
                .height,
            )
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        let colors = cx.theme().colors.clone();
        let body_size = cx.theme().text_size(READING_TEXT_SIZE);
        let rule = cx.theme().underline_thickness();
        let highlights = references::inline_highlights(&self.paragraph, &colors, rule);
        let Flow {
            cap_width,
            split,
            head_height,
            cap_size,
            ..
        } = flow(
            &self.paragraph,
            self.initial,
            bounds.size.width,
            &window.text_style(),
            &highlights,
            window.rem_size(),
            window,
        );
        let narrow = (bounds.size.width - cap_width).max(px(1.));
        [
            (
                "initial",
                0..self.initial,
                point(px(0.), px(0.)),
                cap_width,
                InlineRole::DropCap(cap_size),
            ),
            (
                "opening",
                self.initial..split,
                point(cap_width, px(0.)),
                narrow,
                InlineRole::Paragraph,
            ),
            (
                "continuation",
                split..self.paragraph.text.len(),
                point(px(0.), head_height),
                bounds.size.width,
                InlineRole::Paragraph,
            ),
        ]
        .into_iter()
        .filter(|(_, range, ..)| !range.is_empty())
        .map(|(name, range, origin, width, role)| {
            let piece = references::inline_fragment(&self.paragraph, range.clone());
            let mut element = div()
                .debug_selector(move || format!("drop-cap-{name}"))
                .child(references::formatted_fragment(
                    (self.id.clone(), name).into(),
                    &piece,
                    role,
                    &self.handlers,
                    &colors,
                    body_size,
                    rule,
                    Some((&self.paragraph, range.start)),
                ))
                .into_any_element();
            element.prepaint_as_root(
                bounds.origin + origin,
                size(AvailableSpace::Definite(width), AvailableSpace::MaxContent),
                window,
                cx,
            );
            element
        })
        .collect()
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        children: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        for child in children {
            child.paint(window, cx);
        }
    }
}
