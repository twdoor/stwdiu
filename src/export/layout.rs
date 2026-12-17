use std::{
    collections::{BTreeSet, HashSet},
    path::PathBuf,
};

use super::{
    fonts::{FontRole, ResolvedFontFamily},
    model::{Block, ExportDocument, InlineSpan, InlineStyle},
    templates::{ExportTemplate, FootnoteStyle, HeadingNumbering},
};

#[derive(Clone, Debug)]
pub struct LayoutDocument {
    pub page_width: f32,
    pub page_height: f32,
    pub pages: Vec<LayoutPage>,
}

#[derive(Clone, Debug)]
pub struct LayoutPage {
    pub number: usize,
    pub rects: Vec<LayoutRect>,
    pub rules: Vec<LayoutRule>,
    pub images: Vec<LayoutImage>,
    pub lines: Vec<LayoutLine>,
}

#[derive(Clone, Debug)]
pub struct LayoutRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub gray: f32,
}

#[derive(Clone, Debug)]
pub struct LayoutRule {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
    pub thickness: f32,
    pub gray: f32,
}

#[derive(Clone, Debug)]
pub struct LayoutImage {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub path: PathBuf,
}

#[derive(Clone, Debug)]
pub struct LayoutLine {
    pub y: f32, // baseline y from top of page in pt
    pub runs: Vec<LayoutRun>,
}

#[derive(Clone, Debug)]
pub struct LayoutRun {
    pub x: f32,
    pub y_offset: f32, // negative moves upward (superscript)
    pub font_size: f32,
    pub face: FontRole,
    pub text: String,
    pub width: f32,
    pub strike: bool,
    pub muted: bool,
}

#[derive(Clone)]
struct WordPiece {
    text: String,
    face: FontRole,
    font_size: f32,
    y_offset: f32,
    width: f32,
    strike: bool,
    muted: bool,
    is_space: bool,
    footnote_ref: Option<usize>,
}

#[derive(Clone)]
struct WrappedLine {
    pieces: Vec<WordPiece>,
    width: f32,
    is_last: bool,
    referenced_footnotes: Vec<usize>,
}

pub fn layout_document(
    doc: &ExportDocument,
    template: &ExportTemplate,
    fonts: &ResolvedFontFamily,
) -> LayoutDocument {
    let (page_width, page_height) = template.dimensions_pt();
    let mut engine = LayoutEngine::new(doc, template, fonts, page_width, page_height);
    engine.run();
    engine.finish()
}

struct LayoutEngine<'a> {
    doc: &'a ExportDocument,
    template: &'a ExportTemplate,
    fonts: &'a ResolvedFontFamily,
    page_width: f32,
    page_height: f32,
    pages: Vec<LayoutPage>,
    col: usize,
    y: f32,
    page_col_top: f32,
    /// Footnote numbers referenced on the current page (for FootnoteStyle::Page).
    page_footnotes: Vec<usize>,
    page_footnote_set: HashSet<usize>,
    reserved_footnote_height: f32,
    heading_counters: [usize; 6],
    after_heading_or_break: bool,
}

impl<'a> LayoutEngine<'a> {
    fn new(
        doc: &'a ExportDocument,
        template: &'a ExportTemplate,
        fonts: &'a ResolvedFontFamily,
        page_width: f32,
        page_height: f32,
    ) -> Self {
        let mut engine = Self {
            doc,
            template,
            fonts,
            page_width,
            page_height,
            pages: Vec::new(),
            col: 0,
            y: template.margin_top,
            page_col_top: template.margin_top,
            page_footnotes: Vec::new(),
            page_footnote_set: HashSet::new(),
            reserved_footnote_height: 0.0,
            heading_counters: [0; 6],
            after_heading_or_break: true,
        };
        engine.start_page();
        engine
    }

    fn content_width(&self) -> f32 {
        (self.page_width - self.template.margin_left - self.template.margin_right).max(120.0)
    }

    fn col_width(&self) -> f32 {
        let cols = f32::from(self.template.columns.max(1));
        ((self.content_width() - self.template.column_gap * (cols - 1.0)) / cols).max(80.0)
    }

    fn col_x(&self, col: usize) -> f32 {
        self.template.margin_left + col as f32 * (self.col_width() + self.template.column_gap)
    }

    fn col_bottom(&self) -> f32 {
        self.page_height - self.template.margin_bottom - self.reserved_footnote_height
    }

    fn start_page(&mut self) {
        self.flush_page_footnotes();
        let number = self.pages.len() + 1;
        self.pages.push(LayoutPage {
            number,
            rects: Vec::new(),
            rules: Vec::new(),
            images: Vec::new(),
            lines: Vec::new(),
        });
        self.col = 0;
        self.page_col_top = self.template.margin_top;
        self.y = self.template.margin_top;
        self.page_footnotes.clear();
        self.page_footnote_set.clear();
        self.reserved_footnote_height = 0.0;
    }

    fn next_column_or_page(&mut self) {
        let cols = usize::from(self.template.columns.max(1));
        if self.col + 1 < cols {
            self.col += 1;
            self.y = self.page_col_top;
        } else {
            self.start_page();
        }
    }

    fn ensure_space(&mut self, needed: f32) {
        if self.y + needed > self.col_bottom() && self.y > self.page_col_top + 1.0 {
            self.next_column_or_page();
        }
    }

    fn current_page_mut(&mut self) -> &mut LayoutPage {
        self.pages.last_mut().expect("at least one page")
    }

    fn run(&mut self) {
        self.render_title_block();

        let multi_section = self.doc.sections.len() > 1;
        for (index, section) in self.doc.sections.iter().enumerate() {
            if index > 0 && self.template.chapter_break && !section.part_heading {
                self.start_page();
            } else if index > 0 {
                self.y += self.template.font_size * 0.9;
            }
            if section.part_heading {
                if let Some(title) = &section.title {
                    if index > 0 && self.template.chapter_break {
                        self.start_page();
                    }
                    self.render_heading(
                        1,
                        &[InlineSpan::Text {
                            text: title.clone(),
                            style: InlineStyle::default(),
                        }],
                        true,
                    );
                }
                continue;
            }
            if let Some(title) = &section.title {
                let centered = self.template.center_title || multi_section;
                self.render_heading(
                    1,
                    &[InlineSpan::Text {
                        text: title.clone(),
                        style: InlineStyle::default(),
                    }],
                    centered,
                );
            }
            for block in &section.blocks {
                self.render_block(block, 0.0);
            }
        }

        self.render_trailing_notes();
        self.flush_page_footnotes();
        self.paint_headers_and_footers();
    }

    fn render_title_block(&mut self) {
        if self.doc.title.trim().is_empty() {
            return;
        }
        let span_full = self.template.title_span_columns || self.template.columns == 1;
        let width = if span_full {
            self.content_width()
        } else {
            self.col_width()
        };
        let x0 = if span_full {
            self.template.margin_left
        } else {
            self.col_x(self.col)
        };
        let title_size = (self.template.font_size * 1.95).clamp(16.0, 26.0);
        let leading = title_size * 1.22;

        let pieces = self.spans_to_pieces(
            &[InlineSpan::Text {
                text: self.doc.title.clone(),
                style: InlineStyle {
                    bold: true,
                    ..Default::default()
                },
            }],
            title_size,
            FontRole::Bold,
            false,
        );
        let lines = self.wrap_pieces(&pieces, width, 0.0, 0.0);
        for line in &lines {
            let baseline = self.y + title_size * 0.85;
            self.emit_line(line, x0, width, baseline, self.template.center_title, false);
            self.y += leading;
        }

        if !self.doc.subtitle.trim().is_empty() {
            let sub_size = (self.template.font_size * 1.15).clamp(10.0, 15.0);
            let sub_pieces = self.spans_to_pieces(
                &[InlineSpan::Text {
                    text: self.doc.subtitle.clone(),
                    style: InlineStyle {
                        italic: true,
                        ..Default::default()
                    },
                }],
                sub_size,
                FontRole::Italic,
                true,
            );
            self.y += 4.0;
            for line in self.wrap_pieces(&sub_pieces, width, 0.0, 0.0) {
                let baseline = self.y + sub_size * 0.85;
                self.emit_line(&line, x0, width, baseline, self.template.center_title, false);
                self.y += sub_size * 1.3;
            }
        }

        if !self.doc.author.trim().is_empty() {
            let auth_size = (self.template.font_size * 1.05).clamp(9.5, 13.0);
            let auth_pieces = self.spans_to_pieces(
                &[InlineSpan::Text {
                    text: self.doc.author.clone(),
                    style: InlineStyle::default(),
                }],
                auth_size,
                FontRole::Regular,
                true,
            );
            self.y += 6.0;
            for line in self.wrap_pieces(&auth_pieces, width, 0.0, 0.0) {
                let baseline = self.y + auth_size * 0.85;
                self.emit_line(&line, x0, width, baseline, self.template.center_title, false);
                self.y += auth_size * 1.3;
            }
        }

        self.y += self.template.font_size * 1.4;
        if span_full && self.template.columns > 1 {
            self.page_col_top = self.y;
        }
        self.after_heading_or_break = true;
    }

    fn format_heading_prefix(&mut self, level: u8) -> String {
        let idx = usize::from(level.clamp(1, 6)) - 1;
        match self.template.number_headings {
            HeadingNumbering::None => String::new(),
            HeadingNumbering::Decimal => {
                self.heading_counters[idx] += 1;
                for c in &mut self.heading_counters[idx + 1..] {
                    *c = 0;
                }
                let mut parts = Vec::new();
                for &c in &self.heading_counters[..=idx] {
                    parts.push(c.max(1).to_string());
                }
                format!("{}. ", parts.join("."))
            }
            HeadingNumbering::Ieee => match level {
                1 | 2 => {
                    self.heading_counters[0] += 1;
                    for c in &mut self.heading_counters[1..] {
                        *c = 0;
                    }
                    format!("{}. ", roman(self.heading_counters[0]))
                }
                3 => {
                    self.heading_counters[1] += 1;
                    for c in &mut self.heading_counters[2..] {
                        *c = 0;
                    }
                    let ch = (b'A' + ((self.heading_counters[1] - 1) % 26) as u8) as char;
                    format!("{ch}. ")
                }
                _ => {
                    self.heading_counters[2] += 1;
                    format!("{}) ", self.heading_counters[2])
                }
            },
        }
    }

    fn render_heading(&mut self, level: u8, spans: &[InlineSpan], centered_override: bool) {
        let ieee = self.template.number_headings == HeadingNumbering::Ieee;
        let prefix = self.format_heading_prefix(level);
        let (size, base_role, centered, uppercase) = if ieee {
            match level {
                1 | 2 => (self.template.font_size * 1.05, FontRole::Bold, true, true),
                3 => (self.template.font_size * 1.0, FontRole::Italic, false, false),
                _ => (self.template.font_size * 0.98, FontRole::Italic, false, false),
            }
        } else {
            let scale = match level {
                1 => 1.48,
                2 => 1.26,
                3 => 1.12,
                _ => 1.02,
            };
            (
                self.template.font_size * scale,
                FontRole::Bold,
                centered_override && level == 1,
                false,
            )
        };

        let mut combined = Vec::new();
        if !prefix.is_empty() {
            combined.push(InlineSpan::Text {
                text: prefix,
                style: InlineStyle {
                    bold: base_role == FontRole::Bold,
                    italic: base_role == FontRole::Italic,
                    ..Default::default()
                },
            });
        }
        for span in spans {
            match span {
                InlineSpan::Text { text, style } => {
                    let mut s = style.clone();
                    if base_role == FontRole::Bold {
                        s.bold = true;
                    } else if base_role == FontRole::Italic {
                        s.italic = true;
                    }
                    combined.push(InlineSpan::Text {
                        text: if uppercase {
                            text.to_uppercase()
                        } else {
                            text.clone()
                        },
                        style: s,
                    });
                }
                other => combined.push(other.clone()),
            }
        }

        let leading = size * 1.28;
        let space_before = if self.y <= self.page_col_top + 1.0 {
            0.0
        } else {
            size * 0.95
        };
        let width = self.col_width();
        let pieces = self.spans_to_pieces(&combined, size, base_role, false);
        let lines = self.wrap_pieces(&pieces, width, 0.0, 0.0);
        // Keep heading together with at least one following prose line.
        self.ensure_space(space_before + lines.len() as f32 * leading + self.template.font_size * 1.6);
        if self.y > self.page_col_top + 1.0 {
            self.y += space_before;
        }
        let x0 = self.col_x(self.col);
        for line in &lines {
            let baseline = self.y + size * 0.85;
            self.emit_line(line, x0, width, baseline, centered, false);
            self.y += leading;
        }
        self.y += size * 0.35;
        self.after_heading_or_break = true;
    }

    fn render_block(&mut self, block: &Block, left_inset: f32) {
        match block {
            Block::Heading { level, spans } => {
                self.render_heading(*level, spans, false);
            }
            Block::Paragraph(spans) => {
                let first_indent = if left_inset > 0.0 || self.after_heading_or_break {
                    0.0
                } else {
                    self.template.paragraph_indent
                };
                self.render_paragraph(spans, left_inset, first_indent, 0.0, false);
                self.after_heading_or_break = false;
            }
            Block::BlockQuote(children) => {
                let inset = left_inset + 14.0;
                let start_y = self.y;
                let start_page = self.pages.len();
                let start_col = self.col;
                for child in children {
                    self.render_block(child, inset);
                }
                if self.pages.len() == start_page && self.col == start_col && self.y > start_y {
                    let rule_x = self.col_x(self.col) + left_inset + 4.0;
                    let end_y = (self.y - self.template.paragraph_spacing).max(start_y + 4.0);
                    self.current_page_mut().rules.push(LayoutRule {
                        x1: rule_x,
                        y1: start_y + 2.0,
                        x2: rule_x,
                        y2: end_y,
                        thickness: 1.5,
                        gray: 0.65,
                    });
                }
                self.after_heading_or_break = true;
            }
            Block::List {
                ordered_start,
                items,
            } => {
                let item_indent = left_inset + 16.0;
                for (idx, item) in items.iter().enumerate() {
                    let marker = match ordered_start {
                        Some(start) => format!("{}.", start + idx as u64),
                        None => "•".into(),
                    };
                    if let Some(Block::Paragraph(first_spans)) = item.first() {
                        let size = self.template.font_size;
                        let leading = size * self.template.line_height;
                        self.ensure_space(leading);
                        let marker_x = self.col_x(self.col) + left_inset + 2.0;
                        let baseline = self.y + size * 0.82;
                        let mw = self.fonts.measure(FontRole::Regular, &marker, size);
                        self.current_page_mut().lines.push(LayoutLine {
                            y: baseline,
                            runs: vec![LayoutRun {
                                x: marker_x,
                                y_offset: 0.0,
                                font_size: size,
                                face: FontRole::Regular,
                                text: marker,
                                width: mw,
                                strike: false,
                                muted: true,
                            }],
                        });
                        self.render_paragraph(first_spans, item_indent, 0.0, 0.0, false);
                        for rest in item.iter().skip(1) {
                            self.render_block(rest, item_indent);
                        }
                    } else {
                        for child in item {
                            self.render_block(child, item_indent);
                        }
                    }
                }
                self.after_heading_or_break = true;
            }
            Block::CodeBlock { code, .. } => {
                let size = (self.template.font_size * 0.86).max(7.5);
                let leading = size * 1.32;
                let width = (self.col_width() - left_inset).max(40.0);
                let pad = 6.0;
                let code_lines: Vec<&str> = code.trim_end_matches('\n').lines().collect();
                let block_h = code_lines.len().max(1) as f32 * leading + pad * 2.0;
                self.ensure_space(block_h.min(self.page_height * 0.4));
                let x0 = self.col_x(self.col) + left_inset;
                let start_y = self.y;
                let rect_h = block_h.min((self.col_bottom() - start_y).max(leading + pad * 2.0));
                self.current_page_mut().rects.push(LayoutRect {
                    x: x0,
                    y: start_y,
                    width,
                    height: rect_h,
                    gray: 0.94,
                });
                self.y += pad;
                for raw in code_lines {
                    self.ensure_space(leading);
                    let baseline = self.y + size * 0.82;
                    let truncated = self.fit_mono_line(raw, size, width - pad * 2.0);
                    let w = self.fonts.measure(FontRole::Mono, &truncated, size);
                    let line_x = self.col_x(self.col) + left_inset + pad;
                    self.current_page_mut().lines.push(LayoutLine {
                        y: baseline,
                        runs: vec![LayoutRun {
                            x: line_x,
                            y_offset: 0.0,
                            font_size: size,
                            face: FontRole::Mono,
                            text: truncated,
                            width: w,
                            strike: false,
                            muted: false,
                        }],
                    });
                    self.y += leading;
                }
                self.y += pad + self.template.paragraph_spacing;
                self.after_heading_or_break = true;
            }
            Block::Table { headers, rows } => {
                self.render_table(headers, rows, left_inset);
                self.after_heading_or_break = true;
            }
            Block::SceneBreak => {
                let size = self.template.font_size;
                let leading = size * self.template.line_height;
                self.ensure_space(leading * 1.8);
                self.y += leading * 0.45;
                let width = self.col_width() - left_inset;
                let x0 = self.col_x(self.col) + left_inset;
                if self.template.scene_break.trim().is_empty() {
                    let rule_y = self.y + leading * 0.35;
                    self.current_page_mut().rules.push(LayoutRule {
                        x1: x0 + width * 0.25,
                        y1: rule_y,
                        x2: x0 + width * 0.75,
                        y2: rule_y,
                        thickness: 0.6,
                        gray: 0.55,
                    });
                } else {
                    let pieces = self.spans_to_pieces(
                        &[InlineSpan::Text {
                            text: self.template.scene_break.clone(),
                            style: InlineStyle::default(),
                        }],
                        size,
                        FontRole::Regular,
                        true,
                    );
                    let lines = self.wrap_pieces(&pieces, width, 0.0, 0.0);
                    for line in &lines {
                        let baseline = self.y + size * 0.82;
                        self.emit_line(line, x0, width, baseline, true, false);
                    }
                }
                self.y += leading * 1.05;
                self.after_heading_or_break = true;
            }
            Block::Image { path, .. } => {
                let max_w = (self.col_width() - left_inset).max(40.0);
                let (iw, ih) = image::image_dimensions(path).unwrap_or((640, 400));
                let aspect = ih.max(1) as f32 / iw.max(1) as f32;
                let draw_w = max_w.min(iw as f32 * 0.75);
                let draw_h = (draw_w * aspect).min((self.page_height - self.template.margin_top - self.template.margin_bottom) * 0.65);
                let draw_w = if aspect > 0.0 { (draw_h / aspect).min(max_w) } else { draw_w };
                self.ensure_space(draw_h + 12.0);
                let x0 = self.col_x(self.col) + left_inset + (max_w - draw_w) * 0.5;
                let img_y = self.y;
                self.current_page_mut().images.push(LayoutImage {
                    x: x0,
                    y: img_y,
                    width: draw_w,
                    height: draw_h,
                    path: path.clone(),
                });
                self.y += draw_h + self.template.paragraph_spacing + 6.0;
                self.after_heading_or_break = true;
            }
        }
    }

    fn render_table(
        &mut self,
        headers: &[Vec<InlineSpan>],
        rows: &[Vec<Vec<InlineSpan>>],
        left_inset: f32,
    ) {
        let ncols = headers
            .len()
            .max(rows.iter().map(Vec::len).max().unwrap_or(0));
        if ncols == 0 {
            return;
        }
        let width = (self.col_width() - left_inset).max(60.0);
        let col_w = width / ncols as f32;
        let size = (self.template.font_size * 0.9).max(7.5);
        let row_h = size * 1.55;
        let pad = 4.0;

        let draw_row = |engine: &mut Self, cells: &[Vec<InlineSpan>], bold: bool, shaded: bool| {
            engine.ensure_space(row_h);
            let x0 = engine.col_x(engine.col) + left_inset;
            let y0 = engine.y;
            if shaded {
                engine.current_page_mut().rects.push(LayoutRect {
                    x: x0,
                    y: y0,
                    width,
                    height: row_h,
                    gray: 0.93,
                });
            }
            for (ci, cell) in cells.iter().enumerate() {
                let text = InlineSpan::plain_text(cell);
                let role = if bold {
                    FontRole::Bold
                } else {
                    FontRole::Regular
                };
                let fitted = engine.fit_text_width(&text, role, size, (col_w - pad * 2.0).max(16.0));
                let w = engine.fonts.measure(role, &fitted, size);
                engine.current_page_mut().lines.push(LayoutLine {
                    y: y0 + size * 1.08,
                    runs: vec![LayoutRun {
                        x: x0 + ci as f32 * col_w + pad,
                        y_offset: 0.0,
                        font_size: size,
                        face: role,
                        text: fitted,
                        width: w,
                        strike: false,
                        muted: false,
                    }],
                });
            }
            engine.current_page_mut().rules.push(LayoutRule {
                x1: x0,
                y1: y0 + row_h,
                x2: x0 + width,
                y2: y0 + row_h,
                thickness: if bold { 0.8 } else { 0.4 },
                gray: if bold { 0.35 } else { 0.78 },
            });
            engine.y += row_h;
        };

        if !headers.is_empty() {
            draw_row(self, headers, true, true);
        }
        for row in rows {
            draw_row(self, row, false, false);
        }
        self.y += self.template.paragraph_spacing;
    }

    fn render_paragraph(
        &mut self,
        spans: &[InlineSpan],
        left_inset: f32,
        first_indent: f32,
        hanging_indent: f32,
        muted: bool,
    ) {
        let size = self.template.font_size;
        let leading = size * self.template.line_height;
        let width = (self.col_width() - left_inset).max(40.0);
        let pieces = self.spans_to_pieces(spans, size, FontRole::Regular, muted);
        let lines = self.wrap_pieces(&pieces, width, first_indent, hanging_indent);
        for (idx, line) in lines.iter().enumerate() {
            // Reserve space for any page-bottom footnotes introduced on this line.
            if self.template.footnotes == FootnoteStyle::Page {
                let extra = self.additional_footnote_height(&line.referenced_footnotes);
                if self.y + leading + extra > self.col_bottom() && self.y > self.page_col_top + 1.0 {
                    self.next_column_or_page();
                }
                self.register_page_footnotes(&line.referenced_footnotes);
            } else {
                self.ensure_space(leading);
            }
            let indent = if idx == 0 { first_indent } else { hanging_indent };
            let x0 = self.col_x(self.col) + left_inset + indent;
            let avail = (width - indent).max(20.0);
            let baseline = self.y + size * 0.82;
            let justify = self.template.justify && !line.is_last;
            self.emit_line(line, x0, avail, baseline, false, justify);
            self.y += leading;
        }
        self.y += self.template.paragraph_spacing;
    }

    fn additional_footnote_height(&self, refs: &[usize]) -> f32 {
        let mut added = 0.0;
        let mut seen = BTreeSet::new();
        let fn_size = (self.template.font_size * 0.82).max(7.2);
        let fn_leading = fn_size * 1.28;
        let width = self.content_width();
        let had_any = !self.page_footnotes.is_empty();
        for &num in refs {
            if self.page_footnote_set.contains(&num) || !seen.insert(num) {
                continue;
            }
            if !had_any && added == 0.0 {
                added += 12.0; // separator rule + top breathing room
            }
            if let Some(entry) = self.doc.footnotes.get(num - 1) {
                let spans = self.footnote_entry_spans(entry, false);
                let pieces = self.spans_to_pieces(&spans, fn_size, FontRole::Regular, false);
                let lines = self.wrap_pieces(&pieces, width, 0.0, 14.0);
                added += lines.len().max(1) as f32 * fn_leading + 2.0;
            }
        }
        added
    }

    fn register_page_footnotes(&mut self, refs: &[usize]) {
        let extra = self.additional_footnote_height(refs);
        for &num in refs {
            if self.page_footnote_set.insert(num) {
                self.page_footnotes.push(num);
            }
        }
        self.reserved_footnote_height += extra;
    }

    fn flush_page_footnotes(&mut self) {
        if self.pages.is_empty()
            || self.template.footnotes != FootnoteStyle::Page
            || self.page_footnotes.is_empty()
        {
            return;
        }
        let fn_size = (self.template.font_size * 0.82).max(7.2);
        let fn_leading = fn_size * 1.28;
        let x0 = self.template.margin_left;
        let width = self.content_width();
        let nums = std::mem::take(&mut self.page_footnotes);
        self.page_footnote_set.clear();

        let mut blocks = Vec::new();
        let mut total_h = 10.0;
        for num in nums {
            if let Some(entry) = self.doc.footnotes.get(num - 1) {
                let spans = self.footnote_entry_spans(entry, false);
                let pieces = self.spans_to_pieces(&spans, fn_size, FontRole::Regular, false);
                let lines = self.wrap_pieces(&pieces, width, 0.0, 14.0);
                total_h += lines.len().max(1) as f32 * fn_leading + 2.0;
                blocks.push(lines);
            }
        }
        let top_y = (self.page_height - self.template.margin_bottom - total_h).max(self.template.margin_top);
        self.current_page_mut().rules.push(LayoutRule {
            x1: x0,
            y1: top_y + 2.0,
            x2: x0 + (width * 0.36).min(160.0),
            y2: top_y + 2.0,
            thickness: 0.5,
            gray: 0.45,
        });
        let mut cy = top_y + 10.0;
        for lines in blocks {
            for (idx, line) in lines.iter().enumerate() {
                let indent = if idx == 0 { 0.0 } else { 14.0 };
                let baseline = cy + fn_size * 0.82;
                self.emit_line(line, x0 + indent, width - indent, baseline, false, false);
                cy += fn_leading;
            }
            cy += 2.0;
        }
        self.reserved_footnote_height = 0.0;
    }

    fn render_trailing_notes(&mut self) {
        if self.doc.footnotes.is_empty() {
            return;
        }
        let ieee = self.template.footnotes == FootnoteStyle::IeeeReferences;
        if self.template.footnotes == FootnoteStyle::Page {
            return;
        }
        let title = if ieee { "REFERENCES" } else { "Notes" };
        // Render heading without auto-numbering so "REFERENCES" stays clean IEEE style.
        let saved_numbering = self.template.number_headings;
        let heading_size = if ieee {
            self.template.font_size * 1.05
        } else {
            self.template.font_size * 1.3
        };
        let space_before = heading_size * 1.1;
        self.ensure_space(space_before + heading_size * 2.5);
        if self.y > self.page_col_top + 1.0 {
            self.y += space_before;
        }
        let width = self.col_width();
        let x0 = self.col_x(self.col);
        let pieces = self.spans_to_pieces(
            &[InlineSpan::Text {
                text: title.into(),
                style: InlineStyle {
                    bold: true,
                    ..Default::default()
                },
            }],
            heading_size,
            FontRole::Bold,
            false,
        );
        for line in self.wrap_pieces(&pieces, width, 0.0, 0.0) {
            let baseline = self.y + heading_size * 0.85;
            self.emit_line(&line, x0, width, baseline, ieee, false);
            self.y += heading_size * 1.3;
        }
        let _ = saved_numbering;
        self.y += heading_size * 0.25;

        let ref_size = if ieee {
            (self.template.font_size * 0.88).max(7.8)
        } else {
            (self.template.font_size * 0.92).max(8.0)
        };
        let leading = ref_size * 1.25;
        let hanging = if ieee { 18.0 } else { 15.0 };

        for entry in &self.doc.footnotes {
            let spans = self.footnote_entry_spans(entry, ieee);
            let pieces = self.spans_to_pieces(&spans, ref_size, FontRole::Regular, false);
            let lines = self.wrap_pieces(&pieces, width, 0.0, hanging);
            for (idx, line) in lines.iter().enumerate() {
                self.ensure_space(leading);
                let indent = if idx == 0 { 0.0 } else { hanging };
                let lx = self.col_x(self.col) + indent;
                let baseline = self.y + ref_size * 0.82;
                let justify = self.template.justify && !line.is_last;
                self.emit_line(line, lx, (width - indent).max(20.0), baseline, false, justify);
                self.y += leading;
            }
            self.y += 3.0;
        }
    }

    fn footnote_entry_spans(
        &self,
        entry: &super::model::FootnoteEntry,
        ieee: bool,
    ) -> Vec<InlineSpan> {
        let mut spans = vec![InlineSpan::Text {
            text: if ieee {
                format!("[{}] ", entry.number)
            } else {
                format!("{}. ", entry.number)
            },
            style: InlineStyle {
                bold: ieee,
                ..Default::default()
            },
        }];
        spans.extend(entry.spans.iter().cloned());
        spans
    }

    fn paint_headers_and_footers(&mut self) {
        let total = self.pages.len();
        let small = (self.template.font_size * 0.82).clamp(7.5, 10.0);
        for page_idx in 0..total {
            let page_num = page_idx + 1;
            let show_header = self.template.running_header && page_num > 1 && !self.doc.title.is_empty();
            let show_num = self.template.page_numbers
                && !(page_num == 1 && self.template.center_title && self.template.columns == 1);

            if show_header {
                let text = self.doc.title.clone();
                let w = self.fonts.measure(FontRole::Italic, &text, small);
                let x = (self.page_width - w) * 0.5;
                let y = (self.template.margin_top * 0.58).max(small + 8.0);
                self.pages[page_idx].lines.push(LayoutLine {
                    y,
                    runs: vec![LayoutRun {
                        x,
                        y_offset: 0.0,
                        font_size: small,
                        face: FontRole::Italic,
                        text,
                        width: w,
                        strike: false,
                        muted: true,
                    }],
                });
            }
            if show_num {
                let text = page_num.to_string();
                let w = self.fonts.measure(FontRole::Regular, &text, small);
                let x = (self.page_width - w) * 0.5;
                let y = self.page_height - (self.template.margin_bottom * 0.45).max(16.0);
                self.pages[page_idx].lines.push(LayoutLine {
                    y,
                    runs: vec![LayoutRun {
                        x,
                        y_offset: 0.0,
                        font_size: small,
                        face: FontRole::Regular,
                        text,
                        width: w,
                        strike: false,
                        muted: true,
                    }],
                });
            }
        }
    }

    fn spans_to_pieces(
        &self,
        spans: &[InlineSpan],
        base_size: f32,
        default_role: FontRole,
        muted: bool,
    ) -> Vec<WordPiece> {
        let mut pieces = Vec::new();
        for span in spans {
            match span {
                InlineSpan::LineBreak => {
                    pieces.push(WordPiece {
                        text: "\n".into(),
                        face: default_role,
                        font_size: base_size,
                        y_offset: 0.0,
                        width: 0.0,
                        strike: false,
                        muted,
                        is_space: false,
                        footnote_ref: None,
                    });
                }
                InlineSpan::FootnoteRef(num) => {
                    let ieee = self.template.footnotes == FootnoteStyle::IeeeReferences;
                    let (text, size, y_offset) = if ieee {
                        (format!("[{num}]"), base_size, 0.0)
                    } else {
                        (format!("{num}"), base_size * 0.68, -base_size * 0.34)
                    };
                    let width = self.fonts.measure(default_role, &text, size);
                    pieces.push(WordPiece {
                        text,
                        face: default_role,
                        font_size: size,
                        y_offset,
                        width,
                        strike: false,
                        muted,
                        is_space: false,
                        footnote_ref: Some(*num),
                    });
                }
                InlineSpan::Text { text, style } => {
                    let face = if style.code {
                        FontRole::Mono
                    } else if style.bold && style.italic {
                        FontRole::BoldItalic
                    } else if style.bold {
                        FontRole::Bold
                    } else if style.italic {
                        FontRole::Italic
                    } else {
                        default_role
                    };
                    let font_size = if style.code {
                        base_size * 0.88
                    } else if style.superscript {
                        base_size * 0.68
                    } else {
                        base_size
                    };
                    let y_offset = if style.superscript {
                        -base_size * 0.34
                    } else {
                        0.0
                    };
                    // Split into alternating whitespace / word tokens.
                    let mut start = 0;
                    let mut chars = text.char_indices().peekable();
                    while let Some(&(i, ch)) = chars.peek() {
                        let space = ch.is_whitespace();
                        start = i;
                        while let Some(&(_, c)) = chars.peek() {
                            if c.is_whitespace() != space {
                                break;
                            }
                            chars.next();
                        }
                        let end = chars.peek().map_or(text.len(), |&(j, _)| j);
                        let tok = if space { " " } else { &text[start..end] };
                        let width = self.fonts.measure(face, tok, font_size);
                        pieces.push(WordPiece {
                            text: tok.to_owned(),
                            face,
                            font_size,
                            y_offset,
                            width,
                            strike: style.strike,
                            muted,
                            is_space: space,
                            footnote_ref: None,
                        });
                    }
                    let _ = start;
                }
            }
        }
        pieces
    }

    fn wrap_pieces(
        &self,
        pieces: &[WordPiece],
        max_width: f32,
        first_indent: f32,
        hanging_indent: f32,
    ) -> Vec<WrappedLine> {
        let mut lines = Vec::new();
        let mut current: Vec<WordPiece> = Vec::new();
        let mut current_w = 0.0f32;
        let mut current_refs: Vec<usize> = Vec::new();
        let mut limit = (max_width - first_indent).max(20.0);

        let finish_line = |lines: &mut Vec<WrappedLine>,
                           current: &mut Vec<WordPiece>,
                           current_w: &mut f32,
                           current_refs: &mut Vec<usize>,
                           is_last: bool| {
            while current.last().is_some_and(|p| p.is_space) {
                if let Some(sp) = current.pop() {
                    *current_w = (*current_w - sp.width).max(0.0);
                }
            }
            if !current.is_empty() {
                lines.push(WrappedLine {
                    pieces: std::mem::take(current),
                    width: *current_w,
                    is_last,
                    referenced_footnotes: std::mem::take(current_refs),
                });
            }
            *current_w = 0.0;
        };

        for piece in pieces {
            if piece.text == "\n" {
                finish_line(&mut lines, &mut current, &mut current_w, &mut current_refs, true);
                limit = (max_width - hanging_indent).max(20.0);
                continue;
            }
            if piece.is_space && current.is_empty() {
                continue;
            }
            if !piece.is_space && !current.is_empty() && current_w + piece.width > limit {
                finish_line(&mut lines, &mut current, &mut current_w, &mut current_refs, false);
                limit = (max_width - hanging_indent).max(20.0);
            }
            if let Some(n) = piece.footnote_ref {
                current_refs.push(n);
            }
            current_w += piece.width;
            current.push(piece.clone());
        }
        finish_line(&mut lines, &mut current, &mut current_w, &mut current_refs, true);
        lines
    }

    fn emit_line(
        &mut self,
        line: &WrappedLine,
        x0: f32,
        avail_width: f32,
        baseline: f32,
        centered: bool,
        justify: bool,
    ) {
        let space_count = line.pieces.iter().filter(|p| p.is_space).count();
        let extra_per_space = if justify && space_count > 0 && line.width < avail_width {
            let gap = (avail_width - line.width) / space_count as f32;
            if gap <= self.template.font_size * 0.9 {
                gap
            } else {
                0.0
            }
        } else {
            0.0
        };

        let mut x = if centered {
            x0 + ((avail_width - line.width) * 0.5).max(0.0)
        } else {
            x0
        };

        let mut runs: Vec<LayoutRun> = Vec::new();
        for piece in &line.pieces {
            if piece.is_space {
                x += piece.width + extra_per_space;
                // Merge ordinary space into previous run when not stretching for justification.
                if extra_per_space == 0.0
                    && let Some(prev) = runs.last_mut()
                    && prev.face == piece.face
                    && (prev.font_size - piece.font_size).abs() < 0.01
                    && (prev.y_offset - piece.y_offset).abs() < 0.01
                    && prev.strike == piece.strike
                    && prev.muted == piece.muted
                {
                    prev.text.push(' ');
                    prev.width += piece.width;
                }
                continue;
            }
            if extra_per_space == 0.0
                && let Some(prev) = runs.last_mut()
                && prev.face == piece.face
                && (prev.font_size - piece.font_size).abs() < 0.01
                && (prev.y_offset - piece.y_offset).abs() < 0.01
                && prev.strike == piece.strike
                && prev.muted == piece.muted
                && (prev.x + prev.width - x).abs() < 0.5
            {
                prev.text.push_str(&piece.text);
                prev.width += piece.width;
                x += piece.width;
            } else {
                runs.push(LayoutRun {
                    x,
                    y_offset: piece.y_offset,
                    font_size: piece.font_size,
                    face: piece.face,
                    text: piece.text.clone(),
                    width: piece.width,
                    strike: piece.strike,
                    muted: piece.muted,
                });
                x += piece.width;
            }
        }
        if !runs.is_empty() {
            self.current_page_mut().lines.push(LayoutLine { y: baseline, runs });
        }
    }

    fn fit_mono_line(&self, text: &str, size: f32, max_w: f32) -> String {
        self.fit_text_width(text, FontRole::Mono, size, max_w)
    }

    fn fit_text_width(&self, text: &str, role: FontRole, size: f32, max_w: f32) -> String {
        if self.fonts.measure(role, text, size) <= max_w {
            return text.to_owned();
        }
        let mut out = String::new();
        for ch in text.chars() {
            let mut candidate = out.clone();
            candidate.push(ch);
            candidate.push('…');
            if self.fonts.measure(role, &candidate, size) > max_w {
                out.push('…');
                return out;
            }
            out.push(ch);
        }
        out
    }

    fn finish(self) -> LayoutDocument {
        LayoutDocument {
            page_width: self.page_width,
            page_height: self.page_height,
            pages: self.pages,
        }
    }
}

fn roman(mut n: usize) -> String {
    let table = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    for (val, sym) in table {
        while n >= val {
            out.push_str(sym);
            n -= val;
        }
    }
    out
}
