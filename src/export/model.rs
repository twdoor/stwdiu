use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::vault::{Kind, Vault, body_without_title, text_title_end, written_links};

#[derive(Clone, Debug, Default)]
pub struct ExportDocument {
    pub title: String,
    pub author: String,
    pub subtitle: String,
    pub cover_image: Option<PathBuf>,
    pub sections: Vec<ExportSection>,
    /// All footnotes / references in citation order (index 0 => number 1).
    pub footnotes: Vec<FootnoteEntry>,
}

#[derive(Clone, Debug)]
pub struct ExportSection {
    pub title: Option<String>,
    pub part_heading: bool,
    /// 1-based structural depth of `title` (1 = top-level volume/part/chapter,
    /// 2 = subsection/chapter under a part, etc.), or `0` for a standalone body.
    pub level: u8,
    pub blocks: Vec<Block>,
}

impl ExportSection {
    /// Minimum Markdown heading level appearing anywhere inside `self.blocks`.
    pub fn min_block_heading_level(&self) -> Option<u8> {
        fn walk(blocks: &[Block], min: &mut Option<u8>) {
            for block in blocks {
                match block {
                    Block::Heading { level, .. } => {
                        *min = Some(min.map_or(*level, |m| m.min(*level)));
                    }
                    Block::BlockQuote(children) => walk(children, min),
                    Block::List { items, .. } => {
                        for item in items {
                            walk(item, min);
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut min = None;
        walk(&self.blocks, &mut min);
        min
    }

    /// Maps a Markdown heading level inside `self.blocks` to its 1-based structural
    /// heading level beneath this section's own `level`.
    pub fn structural_block_level(&self, raw_level: u8, min_block_level: u8) -> u8 {
        let base = if self.title.is_some() {
            self.level.max(1) + 1
        } else {
            1
        };
        (base + raw_level.saturating_sub(min_block_level)).clamp(1, 6)
    }
}

#[derive(Clone, Debug)]
pub struct FootnoteEntry {
    pub number: usize,
    pub spans: Vec<InlineSpan>,
}

#[derive(Clone, Debug)]
pub enum Block {
    Heading {
        level: u8,
        spans: Vec<InlineSpan>,
    },
    Paragraph(Vec<InlineSpan>),
    BlockQuote(Vec<Block>),
    List {
        ordered_start: Option<u64>,
        items: Vec<Vec<Block>>,
    },
    CodeBlock {
        language: String,
        code: String,
    },
    Table {
        headers: Vec<Vec<InlineSpan>>,
        rows: Vec<Vec<Vec<InlineSpan>>>,
    },
    SceneBreak,
    Image {
        alt: String,
        path: PathBuf,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineStyle {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
    pub superscript: bool,
}

impl Default for InlineStyle {
    fn default() -> Self {
        Self {
            bold: false,
            italic: false,
            code: false,
            strike: false,
            superscript: false,
        }
    }
}

#[derive(Clone, Debug)]
pub enum InlineSpan {
    Text {
        text: String,
        style: InlineStyle,
    },
    FootnoteRef(usize), // 1-based number into ExportDocument::footnotes
    LineBreak,
}

impl InlineSpan {
    pub fn plain_text(spans: &[Self]) -> String {
        let mut out = String::new();
        for span in spans {
            match span {
                Self::Text { text, .. } => out.push_str(text),
                Self::FootnoteRef(n) => out.push_str(&format!("[{n}]")),
                Self::LineBreak => out.push('\n'),
            }
        }
        out
    }
}

pub fn assemble_document(
    vault: &Vault,
    path: &Path,
    live_texts: &HashMap<PathBuf, String>,
    author: String,
    subtitle: String,
    cover_image: Option<PathBuf>,
) -> ExportDocument {
    let entry = &vault.entries[path];
    let title = entry.title.clone();
    let mut footnote_defs: HashMap<String, Vec<InlineSpan>> = HashMap::new();
    let mut raw_sections: Vec<(Option<String>, bool, u8, PathBuf, String)> = Vec::new();

    if entry.kind == Kind::Manuscript {
        let chapters = vault.chapters(path);
        let items = vault.manuscript_export_items(path, &chapters);
        for item in items {
            match item {
                crate::vault::ManuscriptExportItem::Section {
                    title: sec_title,
                    level,
                } => {
                    raw_sections.push((
                        Some(sec_title),
                        true,
                        level,
                        path.to_owned(),
                        String::new(),
                    ));
                }
                crate::vault::ManuscriptExportItem::Chapter { index, level } => {
                    let chapter = &chapters[index];
                    if let Some(ch_path) = &chapter.path
                        && let Some(ch_entry) = vault.entries.get(ch_path)
                    {
                        let raw = live_texts
                            .get(ch_path)
                            .cloned()
                            .unwrap_or_else(|| ch_entry.text.clone());
                        let cleaned =
                            clean_markdown_source(&raw, &[&chapter.title, &ch_entry.title]);
                        raw_sections.push((
                            Some(chapter.title.clone()),
                            false,
                            level,
                            ch_path.clone(),
                            cleaned,
                        ));
                    }
                }
            }
        }
    } else {
        let raw = live_texts
            .get(path)
            .cloned()
            .unwrap_or_else(|| entry.text.clone());
        let cleaned = clean_markdown_source(&raw, &[&entry.title]);
        raw_sections.push((None, false, 0, path.to_owned(), cleaned));
    }

    // Pass 1: collect all footnote definitions across all chapters/sections.
    let mut parsed_sections: Vec<(Option<String>, bool, u8, Vec<Block>, Vec<String>)> = Vec::new();
    let mut footnote_order: Vec<String> = Vec::new();
    let mut label_to_number: HashMap<String, usize> = HashMap::new();

    for (sec_title, part_heading, level, sec_path, md) in raw_sections {
        if part_heading {
            parsed_sections.push((sec_title, true, level, Vec::new(), Vec::new()));
            continue;
        }
        let base_dir = vault
            .root
            .join(sec_path.parent().unwrap_or_else(|| Path::new("")));
        let (blocks, defs, refs) = parse_markdown_blocks(&md, &base_dir);
        for (label, spans) in defs {
            footnote_defs.entry(label).or_insert(spans);
        }
        for label in &refs {
            if !label_to_number.contains_key(label) {
                let num = footnote_order.len() + 1;
                footnote_order.push(label.clone());
                label_to_number.insert(label.clone(), num);
            }
        }
        parsed_sections.push((sec_title, false, level, blocks, refs));
    }

    // Pass 2: remap placeholder FootnoteRef indices to global 1-based numbers.
    let mut sections = Vec::with_capacity(parsed_sections.len());
    for (sec_title, part_heading, level, mut blocks, local_refs) in parsed_sections {
        remap_block_footnotes(&mut blocks, &local_refs, &label_to_number);
        sections.push(ExportSection {
            title: sec_title,
            part_heading,
            level,
            blocks,
        });
    }

    let footnotes = footnote_order
        .into_iter()
        .enumerate()
        .map(|(idx, label)| {
            let spans = footnote_defs.remove(&label).unwrap_or_else(|| {
                vec![InlineSpan::Text {
                    text: label.clone(),
                    style: InlineStyle::default(),
                }]
            });
            FootnoteEntry {
                number: idx + 1,
                spans,
            }
        })
        .collect();

    ExportDocument {
        title,
        author,
        subtitle,
        cover_image,
        sections,
        footnotes,
    }
}

/// Strips Stwdiu metadata comments and leading H1 title (if requested), and turns
/// `[[Wiki Link]]` / `[[Wiki Link|Display]]` into clean prose text.
pub fn clean_markdown_source(raw: &str, strip_titles: &[&str]) -> String {
    let mut text = if !strip_titles.is_empty() {
        body_without_title(raw, strip_titles).to_owned()
    } else {
        raw[text_title_end(raw)..].to_owned()
    };

    // Strip HTML metadata comments such as `<!-- twome: ... -->`.
    text = strip_twome_comments(&text);

    // Replace `[[Target|Label]]` and `[[Target]]` outside code blocks with readable text.
    let links = written_links(&text);
    for link in links.into_iter().rev() {
        if link.wiki && link.span.end <= text.len() {
            text.replace_range(link.span, &link.label);
        }
    }
    text.trim().to_owned()
}

fn strip_twome_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start + 4..].find("-->") {
            let comment = &rest[start..start + 4 + end + 3];
            if !comment.contains("twome:") {
                out.push_str(comment);
            }
            rest = &rest[start + 4 + end + 3..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

fn remap_block_footnotes(
    blocks: &mut [Block],
    local_refs: &[String],
    label_to_number: &HashMap<String, usize>,
) {
    for block in blocks {
        match block {
            Block::Heading { spans, .. } | Block::Paragraph(spans) => {
                remap_inline_footnotes(spans, local_refs, label_to_number);
            }
            Block::BlockQuote(children) => {
                remap_block_footnotes(children, local_refs, label_to_number);
            }
            Block::List { items, .. } => {
                for item in items {
                    remap_block_footnotes(item, local_refs, label_to_number);
                }
            }
            Block::Table { headers, rows } => {
                for cell in headers {
                    remap_inline_footnotes(cell, local_refs, label_to_number);
                }
                for row in rows {
                    for cell in row {
                        remap_inline_footnotes(cell, local_refs, label_to_number);
                    }
                }
            }
            Block::CodeBlock { .. } | Block::SceneBreak | Block::Image { .. } => {}
        }
    }
}

fn remap_inline_footnotes(
    spans: &mut [InlineSpan],
    local_refs: &[String],
    label_to_number: &HashMap<String, usize>,
) {
    for span in spans {
        if let InlineSpan::FootnoteRef(local_idx) = span
            && let Some(label) = local_refs.get(*local_idx)
            && let Some(&global_num) = label_to_number.get(label)
        {
            *local_idx = global_num;
        }
    }
}

fn parse_markdown_blocks(
    markdown: &str,
    base_dir: &Path,
) -> (Vec<Block>, Vec<(String, Vec<InlineSpan>)>, Vec<String>) {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH;
    let parser = Parser::new_ext(markdown, options);

    let mut root_blocks: Vec<Block> = Vec::new();
    let mut footnote_defs: Vec<(String, Vec<InlineSpan>)> = Vec::new();
    let mut local_refs: Vec<String> = Vec::new();

    enum Container {
        Root,
        BlockQuote(Vec<Block>),
        List {
            ordered_start: Option<u64>,
            items: Vec<Vec<Block>>,
        },
        ListItem(Vec<Block>),
        FootnoteDef {
            label: String,
            spans: Vec<InlineSpan>,
        },
        Table {
            headers: Vec<Vec<InlineSpan>>,
            rows: Vec<Vec<Vec<InlineSpan>>>,
            in_head: bool,
            current_row: Vec<Vec<InlineSpan>>,
        },
    }

    let mut stack: Vec<Container> = vec![Container::Root];
    let mut style = InlineStyle::default();
    let mut active_spans: Option<Vec<InlineSpan>> = None;
    let mut active_heading: Option<u8> = None;
    let mut active_code: Option<(String, String)> = None;
    let mut active_image: Option<(String, String)> = None;
    let mut in_table_cell = false;

    let push_block = |stack: &mut Vec<Container>, root: &mut Vec<Block>, block: Block| {
        match stack.last_mut() {
            Some(Container::BlockQuote(v)) | Some(Container::ListItem(v)) => v.push(block),
            Some(Container::FootnoteDef { spans, .. }) => {
                if let Block::Paragraph(mut p) = block {
                    if !spans.is_empty() {
                        spans.push(InlineSpan::Text {
                            text: " ".into(),
                            style: InlineStyle::default(),
                        });
                    }
                    spans.append(&mut p);
                }
            }
            _ => root.push(block),
        }
    };

    for event in parser {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                active_heading = Some(match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                });
                active_spans = Some(Vec::new());
            }
            Event::End(TagEnd::Heading(_)) => {
                let level = active_heading.take().unwrap_or(1);
                let spans = active_spans.take().unwrap_or_default();
                push_block(&mut stack, &mut root_blocks, Block::Heading { level, spans });
            }
            Event::Start(Tag::Paragraph) => {
                active_spans = Some(Vec::new());
            }
            Event::End(TagEnd::Paragraph) => {
                let spans = active_spans.take().unwrap_or_default();
                if !spans.is_empty() {
                    push_block(&mut stack, &mut root_blocks, Block::Paragraph(spans));
                }
            }
            Event::Start(Tag::BlockQuote(_)) => {
                stack.push(Container::BlockQuote(Vec::new()));
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                if let Some(Container::BlockQuote(blocks)) = stack.pop() {
                    push_block(&mut stack, &mut root_blocks, Block::BlockQuote(blocks));
                }
            }
            Event::Start(Tag::List(start)) => {
                stack.push(Container::List {
                    ordered_start: start,
                    items: Vec::new(),
                });
            }
            Event::End(TagEnd::List(_)) => {
                if let Some(Container::List {
                    ordered_start,
                    items,
                }) = stack.pop()
                {
                    push_block(
                        &mut stack,
                        &mut root_blocks,
                        Block::List {
                            ordered_start,
                            items,
                        },
                    );
                }
            }
            Event::Start(Tag::Item) => {
                stack.push(Container::ListItem(Vec::new()));
            }
            Event::End(TagEnd::Item) => {
                if let Some(spans) = active_spans.take()
                    && !spans.is_empty()
                {
                    push_block(&mut stack, &mut root_blocks, Block::Paragraph(spans));
                }
                if let Some(Container::ListItem(item_blocks)) = stack.pop()
                    && let Some(Container::List { items, .. }) = stack.last_mut()
                {
                    items.push(item_blocks);
                }
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(l) => l.to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                active_code = Some((lang, String::new()));
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((language, code)) = active_code.take() {
                    push_block(
                        &mut stack,
                        &mut root_blocks,
                        Block::CodeBlock { language, code },
                    );
                }
            }
            Event::Start(Tag::FootnoteDefinition(label)) => {
                stack.push(Container::FootnoteDef {
                    label: label.to_string(),
                    spans: Vec::new(),
                });
            }
            Event::End(TagEnd::FootnoteDefinition) => {
                if let Some(Container::FootnoteDef { label, spans }) = stack.pop() {
                    footnote_defs.push((label, spans));
                }
            }
            Event::Start(Tag::Table(_)) => {
                stack.push(Container::Table {
                    headers: Vec::new(),
                    rows: Vec::new(),
                    in_head: false,
                    current_row: Vec::new(),
                });
            }
            Event::End(TagEnd::Table) => {
                if let Some(Container::Table { headers, rows, .. }) = stack.pop() {
                    push_block(&mut stack, &mut root_blocks, Block::Table { headers, rows });
                }
            }
            Event::Start(Tag::TableHead) => {
                if let Some(Container::Table { in_head, .. }) = stack.last_mut() {
                    *in_head = true;
                }
            }
            Event::End(TagEnd::TableHead) => {
                if let Some(Container::Table {
                    headers,
                    in_head,
                    current_row,
                    ..
                }) = stack.last_mut()
                {
                    *headers = std::mem::take(current_row);
                    *in_head = false;
                }
            }
            Event::Start(Tag::TableRow) => {
                if let Some(Container::Table { current_row, .. }) = stack.last_mut() {
                    current_row.clear();
                }
            }
            Event::End(TagEnd::TableRow) => {
                if let Some(Container::Table {
                    rows, current_row, ..
                }) = stack.last_mut()
                {
                    rows.push(std::mem::take(current_row));
                }
            }
            Event::Start(Tag::TableCell) => {
                in_table_cell = true;
                active_spans = Some(Vec::new());
            }
            Event::End(TagEnd::TableCell) => {
                in_table_cell = false;
                let cell = active_spans.take().unwrap_or_default();
                if let Some(Container::Table { current_row, .. }) = stack.last_mut() {
                    current_row.push(cell);
                }
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                active_image = Some((dest_url.to_string(), String::new()));
            }
            Event::End(TagEnd::Image) => {
                if let Some((url, alt)) = active_image.take() {
                    let decoded = percent_encoding::percent_decode_str(&url)
                        .decode_utf8_lossy()
                        .into_owned();
                    let resolved = base_dir.join(&decoded);
                    if resolved.is_file() {
                        push_block(
                            &mut stack,
                            &mut root_blocks,
                            Block::Image {
                                alt,
                                path: resolved,
                            },
                        );
                    } else if !alt.is_empty() {
                        let target = active_spans.get_or_insert_with(Vec::new);
                        target.push(InlineSpan::Text {
                            text: format!("[{alt}]"),
                            style: style.clone(),
                        });
                    }
                }
            }
            Event::Start(Tag::Strong) => style.bold = true,
            Event::End(TagEnd::Strong) => style.bold = false,
            Event::Start(Tag::Emphasis) => style.italic = true,
            Event::End(TagEnd::Emphasis) => style.italic = false,
            Event::Start(Tag::Strikethrough) => style.strike = true,
            Event::End(TagEnd::Strikethrough) => style.strike = false,
            Event::Rule => {
                push_block(&mut stack, &mut root_blocks, Block::SceneBreak);
            }
            Event::Text(text) => {
                if let Some((_, code)) = &mut active_code {
                    code.push_str(&text);
                } else if let Some((_, alt)) = &mut active_image {
                    alt.push_str(&text);
                } else {
                    let target = active_spans.get_or_insert_with(Vec::new);
                    target.push(InlineSpan::Text {
                        text: text.to_string(),
                        style: style.clone(),
                    });
                }
            }
            Event::Code(code) => {
                let mut code_style = style.clone();
                code_style.code = true;
                let target = active_spans.get_or_insert_with(Vec::new);
                target.push(InlineSpan::Text {
                    text: code.to_string(),
                    style: code_style,
                });
            }
            Event::InlineMath(tex) | Event::DisplayMath(tex) => {
                let mut math_style = style.clone();
                math_style.italic = true;
                let target = active_spans.get_or_insert_with(Vec::new);
                target.push(InlineSpan::Text {
                    text: tex.to_string(),
                    style: math_style,
                });
            }
            Event::FootnoteReference(label) => {
                let idx = local_refs.len();
                local_refs.push(label.to_string());
                let target = active_spans.get_or_insert_with(Vec::new);
                target.push(InlineSpan::FootnoteRef(idx));
            }
            Event::SoftBreak => {
                if !in_table_cell {
                    let target = active_spans.get_or_insert_with(Vec::new);
                    target.push(InlineSpan::Text {
                        text: " ".into(),
                        style: style.clone(),
                    });
                }
            }
            Event::HardBreak => {
                let target = active_spans.get_or_insert_with(Vec::new);
                target.push(InlineSpan::LineBreak);
            }
            Event::TaskListMarker(checked) => {
                let target = active_spans.get_or_insert_with(Vec::new);
                target.push(InlineSpan::Text {
                    text: if checked { "☑ " } else { "☐ " }.into(),
                    style: style.clone(),
                });
            }
            _ => {}
        }
    }

    (root_blocks, footnote_defs, local_refs)
}
