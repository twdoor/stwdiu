use std::{collections::BTreeSet, ops::Range, path::Path, rc::Rc};

use contwr::controls::Highlight;
use contwr::theme::ActiveTheme;
use contwr::markdown::{MarkdownBlock, MarkdownReader, Style, alert, is_toc, markdown_tree, mdast};
use gpui::{App, FontWeight};
use pulldown_cmark::{Event, Options, Parser};

use crate::vault::{Vault, markdown, reference_label_span, written_links};

pub(super) struct Document {
    pub(super) markdown: Rc<str>,
    pub(super) source_offset: Rc<dyn Fn(usize) -> usize>,
    pub(super) blocks: Vec<Block>,
}

pub(super) struct Block {
    pub(super) span: Range<usize>,
    pub(super) heading: Option<u8>,
    pub(super) anchors: Vec<String>,
    pub(super) tasks: Vec<usize>,
    /// Where the first rendered formula or diagram starts in the transformed Markdown.
    pub(super) rendered_source: Option<usize>,
    pub(super) nodes: Vec<MarkdownBlock>,
}

impl Document {
    #[allow(dead_code)]
    pub(super) fn read(vault: &Vault, path: &Path, source: &str) -> Self {
        Self::read_with_blocks(vault, path, source, &BTreeSet::new())
    }

    pub(super) fn read_with_blocks(
        vault: &Vault,
        path: &Path,
        source: &str,
        plugin_blocks: &BTreeSet<String>,
    ) -> Self {
        let (markdown, vault_offset) = vault.reading_markdown_with_offsets(path, source);
        let mut syntax = super::markdown_syntax::Syntax::read(&markdown);
        let headings: Vec<_> = std::mem::take(&mut syntax.headings)
            .into_iter()
            .map(|(at, id)| (vault_offset(at), id))
            .collect();
        let (markdown, syntax_offset) = syntax.finish();
        let source_offset = move |at| vault_offset(syntax_offset(at));
        let ast = markdown_tree(&markdown);
        let reader = MarkdownReader::joined(&markdown, &ast);
        let task_offsets: Vec<_> = if ["[ ]", "[\t]", "[x]", "[X]"]
            .iter()
            .any(|marker| markdown.contains(marker))
        {
            Parser::new_ext(
                &markdown,
                Options::ENABLE_TASKLISTS
                    | Options::ENABLE_TABLES
                    | Options::ENABLE_FOOTNOTES
                    | Options::ENABLE_MATH,
            )
            .into_offset_iter()
            .filter_map(|(event, range)| {
                matches!(event, Event::TaskListMarker(_)).then(|| source_offset(range.start + 1))
            })
            .collect()
        } else {
            Vec::new()
        };
        let blocks = ast
            .children()
            .into_iter()
            .flatten()
            .map(|node| {
                let position = node.position();
                let start = source_offset(position.start);
                let end = source_offset(position.end);
                let line_start = source[..start].rfind('\n').map_or(0, |before| before + 1);
                let start = if horizontal_space(&source[line_start..start]) {
                    line_start
                } else {
                    start
                };
                let trailing = source[end..]
                    .bytes()
                    .take_while(|byte| matches!(byte, b' ' | b'\t'))
                    .count();
                let mut nodes = Vec::new();
                if let mdast::Node::Blockquote(quote) = node
                    && let Some((kind, parts)) = alert(quote)
                {
                    let mut body = Vec::new();
                    for part in &parts {
                        reader.block(part, &mut body);
                    }
                    nodes.push(MarkdownBlock::Alert { kind, body });
                } else if is_toc(node, &markdown) {
                    nodes.push(MarkdownBlock::Toc(reader.headings.clone()));
                } else {
                    reader.block(node, &mut nodes);
                }
                let heading = match node {
                    mdast::Node::Heading(heading) => Some(heading.depth),
                    _ => None,
                };
                let first = headings.partition_point(|(at, _)| *at < start);
                let anchors = headings[first..]
                    .iter()
                    .take_while(|(at, _)| *at < end)
                    .map(|(_, id)| id.clone())
                    .collect();
                let first_task = task_offsets.partition_point(|at| *at < start);
                let tasks = task_offsets[first_task..]
                    .iter()
                    .copied()
                    .take_while(|at| *at < end)
                    .collect();
                Block {
                    span: start..end + trailing,
                    heading,
                    anchors,
                    tasks,
                    rendered_source: rendered_source(node, plugin_blocks),
                    nodes,
                }
            })
            .collect();

        Self {
            markdown,
            source_offset: Rc::new(source_offset),
            blocks,
        }
    }

    pub(super) fn active_block(&self, cursor: usize) -> Option<usize> {
        let index = self
            .blocks
            .partition_point(|block| block.span.start <= cursor)
            .checked_sub(1)?;
        (cursor <= self.blocks[index].span.end).then_some(index)
    }
}

impl Block {
    pub(super) fn shows_literal(&self, source: &str) -> bool {
        let raw = &source[self.span.clone()];
        match self.nodes.as_slice() {
            [MarkdownBlock::Paragraph(inline)] => {
                // A soft line ending has the same layout as a space in Markdown.
                // Keep that layout while editing plain prose, including automatic references.
                raw != inline.text && raw.replace("\r\n", " ").replace('\n', " ") != inline.text
            }
            _ => true,
        }
    }
}

fn rendered_source(node: &mdast::Node, plugin_blocks: &BTreeSet<String>) -> Option<usize> {
    match node {
        mdast::Node::InlineMath(_) | mdast::Node::Math(_) => Some(node.position().start),
        mdast::Node::Code(code)
            if code.lang.as_deref().is_some_and(|lang| {
                let lower = lang.trim().to_ascii_lowercase();
                matches!(lower.as_str(), "math" | "mermaid")
                    || crate::gdd::is_native_embed_lang(&lower)
                    || plugin_blocks.contains(&lower)
            }) =>
        {
            Some(code.position.start)
        }
        _ => node
            .children()?
            .iter()
            .find_map(|child| rendered_source(child, plugin_blocks)),
    }
}

fn horizontal_space(line: &str) -> bool {
    line.bytes().all(|byte| matches!(byte, b' ' | b'\t'))
}

/// Source lines between blocks. A line ending the previous block is not an
/// empty paragraph. At EOF the caret can also occupy the final, unfinished line.
pub(super) fn blank_lines(
    source: &str,
    from: usize,
    to: usize,
    previous: bool,
    trailing: bool,
) -> Vec<Range<usize>> {
    let mut lines = Vec::new();
    let mut start = from;
    if previous {
        let Some(newline) = source[from..to].find('\n') else {
            return lines;
        };
        start += newline + 1;
    }
    for line in source[start..to].split_inclusive('\n') {
        let raw = line.trim_end_matches(['\r', '\n']);
        if (line.ends_with('\n') || trailing) && horizontal_space(raw) {
            lines.push(start..start + raw.len());
        }
        start += line.len();
    }
    if trailing && (source.is_empty() || source.ends_with('\n')) {
        lines.push(to..to);
    }
    lines
}

pub(super) fn source_highlights(text: &str, cx: &App) -> Vec<(Range<usize>, Style)> {
    let mut styles: Vec<_> = contwr::markdown::markdown_highlights(text, cx)
        .into_iter()
        .flat_map(|(range, highlight)| {
            [
                highlight
                    .weight
                    .filter(|weight| *weight == FontWeight::BOLD)
                    .map(|_| Style::Strong),
                highlight.italic.then_some(Style::Emphasis),
                highlight.strike.then_some(Style::Strike),
            ]
            .into_iter()
            .flatten()
            .map(move |style| (range.clone(), style))
        })
        .collect();
    for (event, span) in markdown(text) {
        if matches!(event, Event::Start(pulldown_cmark::Tag::Strong)) && span.len() > 4 {
            styles.push((span.start + 2..span.end - 2, Style::Strong));
        }
    }
    styles
}

pub(super) fn raw_markdown_highlights(text: &str, cx: &App) -> Vec<(Range<usize>, Highlight)> {
    let mut highlights = contwr::markdown::markdown_highlights(text, cx);
    let link_color = Highlight::new(cx.theme().colors.link);
    highlights.extend(
        written_links(text)
            .into_iter()
            .filter(|link| link.wiki)
            .map(|link| (reference_label_span(text, link.span), link_color)),
    );
    highlights
}

#[cfg(test)]
pub(super) fn scene_breaks(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    markdown(text).filter_map(|(event, span)| {
        matches!(event, Event::Rule).then(|| {
            let end = span.start + text[span.clone()].trim_end_matches(['\r', '\n']).len();
            span.start..end
        })
    })
}

#[test]
fn extended_markdown_retains_rendered_styles_and_source_positions() {
    let root = tempfile::tempdir().unwrap();
    let vault = Vault::open(root.path()).unwrap();
    let source = "### A *heading* {#custom-id}\n\n\
                  term **with style**\n: a definition\n\n\
                  H~2~O and X^12^ with ==**important** words==. :joy: [^note]\n\n\
                  [^note]: A footnote.\n\n\
                  [Jump](#custom-id)\n\n\
                  `==literal== H~2~O X^2^` and \\==escaped==\n\n\
                  ```\n==code== H~2~O X^2^\n```";
    let doc = Document::read(&vault, Path::new("Page.md"), source);
    let mut blocks = doc.blocks.iter().flat_map(|block| &block.nodes);
    let Some(MarkdownBlock::Heading(3, title)) = blocks.next() else {
        panic!("expected heading");
    };
    assert_eq!(title.text.trim_end(), "A heading");
    assert_eq!(doc.blocks[0].anchors, ["custom-id"]);
    assert!(source[doc.blocks[0].span.clone()].ends_with("{#custom-id}"));
    let Some(MarkdownBlock::Paragraph(term)) = blocks.next() else {
        panic!("expected definition term");
    };
    assert_eq!(term.text, "term with style");
    assert!(term.styles.contains(&(0..term.text.len(), Style::Strong)));
    let Some(MarkdownBlock::Quote(definition)) = blocks.next() else {
        panic!("expected definition");
    };
    assert!(
        matches!(&definition[0], MarkdownBlock::Paragraph(body) if body.text == "a definition")
    );
    let Some(MarkdownBlock::Paragraph(paragraph)) = blocks.next() else {
        panic!("expected formatted paragraph");
    };
    assert_eq!(paragraph.text, "H₂O and X¹² with important words. 😂 ¹");
    assert!(paragraph.styles.iter().any(|(range, style)| {
        *style == Style::Mark && &paragraph.text[range.clone()] == "important words"
    }));
    let important = paragraph.text.find("important").unwrap();
    let offset = super::references::source_offset(paragraph, &doc.markdown, important).unwrap();
    assert_eq!(
        (doc.source_offset)(offset),
        source.find("important").unwrap()
    );
    assert!(matches!(blocks.next(), Some(MarkdownBlock::Footnote { label, .. }) if label == "1"));
    assert!(matches!(blocks.next(), Some(MarkdownBlock::Paragraph(link))
        if link.links == [(0..4, "#custom-id".to_owned())]));
    assert!(
        matches!(blocks.next(), Some(MarkdownBlock::Paragraph(literal))
        if literal.text == "==literal== H~2~O X^2^ and ==escaped==")
    );
    assert!(
        matches!(blocks.next(), Some(MarkdownBlock::Code { text, .. })
        if text.trim_end() == "==code== H~2~O X^2^")
    );
}

#[test]
fn tex_and_mermaid_keep_their_source_in_a_vault_with_wiki_links() {
    let root = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(root.path()).unwrap();
    let oak = vault.create(crate::vault::Kind::Wiki, "Oak").unwrap();
    let source = r"Oak and $\text{Oak}$. Also \(\text{Oak}\).

$$
\text{Oak and [[Oak]]} == x
$$

\[
\text{Oak}^2
\]

```mermaid
flowchart LR
    A[Oak] --> B
```";
    let path = Path::new("Page.md");
    let mentions = vault.mentions(path, source);
    assert_eq!(mentions.len(), 1);
    assert_eq!(mentions[0].target, oak);
    assert_eq!(mentions[0].span, 0..3);
    assert!(written_links(source).is_empty());

    let doc = Document::read(&vault, path, source);
    let [inline, display, bracket, mermaid] = doc.blocks.as_slice() else {
        panic!("expected four Markdown blocks");
    };
    let [MarkdownBlock::Paragraph(paragraph)] = inline.nodes.as_slice() else {
        panic!("expected inline formulas");
    };
    assert_eq!(
        paragraph
            .styles
            .iter()
            .filter(|(_, style)| *style == Style::Math)
            .map(|(range, _)| &paragraph.text[range.clone()])
            .collect::<Vec<_>>(),
        [r"\text{Oak}", r"\text{Oak}"],
    );
    assert!(
        matches!(display.nodes.as_slice(), [MarkdownBlock::Math(tex)]
        if tex == r"\text{Oak and [[Oak]]} == x")
    );
    assert!(
        matches!(bracket.nodes.as_slice(), [MarkdownBlock::Math(tex)]
        if tex == r"\text{Oak}^2")
    );
    assert!(
        matches!(mermaid.nodes.as_slice(), [MarkdownBlock::Code { language, text, .. }]
        if language.as_deref() == Some("mermaid") && text.contains("A[Oak] --> B"))
    );
    for (block, written) in [
        (inline, "$"),
        (display, "$$"),
        (bracket, r"\["),
        (mermaid, "```"),
    ] {
        assert_eq!(
            (doc.source_offset)(block.rendered_source.unwrap()),
            source.find(written).unwrap(),
        );
    }
}
