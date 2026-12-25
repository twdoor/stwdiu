use std::ops::Range;








use gpui::App;

use super::{mdast, tex};
use crate::{controls::Highlight, markdown::render::HEAVY, theme::ActiveTheme};

/// `text` as a syntax tree.
pub(crate) fn tree(text: &str) -> mdast::Node {
    parsed(text, false)
}

fn parsed(text: &str, frontmatter: bool) -> mdast::Node {
    tex::parse(text, frontmatter)
}

/// An inline formula's TeX: inside `$` runs or `\(` pairs.
pub(crate) fn math_inside(source: &str, whole: Range<usize>) -> Range<usize> {
    match source[whole.clone()].starts_with('$') {
        true => crate::markdown::tree::inside(source, whole, '$'),
        false => whole.start + 2..whole.end - 2,
    }
}

/// A whole file as a syntax tree: front matter too.
pub fn file_tree(text: &str) -> mdast::Node {
    parsed(text, true)
}

/// The bytes of the source a parsed node spans.
pub(crate) fn span(node: &mdast::Node) -> Range<usize> {
    node.position().clone()
}

/// How a stretch of markdown prints while it is edited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    Strong,
    Emphasis,
    Strike,
    Code,
    Link,
    Heading(u8),
    Quote,
    /// The characters that write the marks: asterisks, backticks, brackets, hashes.
    Syntax,
}

/// The run of `ch` that starts `text`, in bytes.
fn leading(text: &str, ch: char) -> usize {
    text.chars()
        .take_while(|found| *found == ch)
        .map(char::len_utf8)
        .sum()
}

/// Bytes at each end of `span` that write `mark`.
pub(crate) fn edge(span: &str, mark: Mark) -> usize {
    let first = span.chars().next().expect("a styled span has its marker");
    let run = leading(span, first).min(span.len() / 2);
    match mark {
        Mark::Emphasis => run.min(first.len_utf8()),
        _ => run,
    }
}

/// Every node under `node`, itself first, in source order.
pub(crate) fn walk<'a>(node: &'a mdast::Node, out: &mut Vec<&'a mdast::Node>) {
    out.push(node);
    for child in node.children().into_iter().flatten() {
        walk(child, out);
    }
}

/// The marks over `text`, with the syntax writing each.
pub(crate) fn marks(text: &str) -> Vec<(Range<usize>, Mark)> {
    let root = file_tree(text);
    let mut nodes = Vec::new();
    walk(&root, &mut nodes);
    let mut out = Vec::new();
    for node in nodes {
        let range = span(node);
        let written = &text[range.clone()];
        let styled = match node {
            mdast::Node::Strong(_) => Some(Mark::Strong),
            mdast::Node::Emphasis(_) => Some(Mark::Emphasis),
            mdast::Node::Delete(_) => Some(Mark::Strike),
            mdast::Node::InlineCode(_) => Some(Mark::Code),
            _ => None,
        };
        if let Some(mark) = styled {
            let edge = edge(written, mark);
            out.push((range.clone(), mark));
            out.push((range.start..range.start + edge, Mark::Syntax));
            out.push((range.end - edge..range.end, Mark::Syntax));
            continue;
        }
        match node {
            mdast::Node::Link(mdast::Link { children, .. })
            | mdast::Node::LinkReference(mdast::LinkReference { children, .. }) => {
                out.push((range.clone(), Mark::Link));
                if let (Some(first), Some(last)) = (children.first(), children.last()) {
                    let inner = span(first).start..span(last).end;
                    out.push((range.start..inner.start, Mark::Syntax));
                    out.push((inner.end..range.end, Mark::Syntax));
                }
            }
            mdast::Node::Heading(heading) => {
                let hashes = leading(written, '#');
                out.push((range.clone(), Mark::Heading(heading.depth)));
                if hashes > 0 {
                    let spaced = hashes + leading(&written[hashes..], ' ');
                    out.push((range.start..range.start + spaced, Mark::Syntax));
                }
            }
            mdast::Node::Blockquote(_) => {
                out.push((range.clone(), Mark::Quote));
                let mut at = range.start;
                for line in written.split_inclusive('\n') {
                    let marker = line.len() - line.trim_start_matches(['>', ' ']).len();
                    out.push((at..at + marker, Mark::Syntax));
                    at += line.len();
                }
            }
            _ => {}
        }
    }
    out.retain(|(range, _)| !range.is_empty());
    out
}

/// Markdown styled as typed; its syntax recedes.
pub fn markdown_highlights(text: &str, cx: &App) -> Vec<(Range<usize>, Highlight)> {
    let colors = &cx.theme().colors;
    let marks = marks(text);
    // A sixth-level heading reads muted, as drawn.
    let muted: Vec<Range<usize>> = marks
        .iter()
        .filter(|(_, mark)| *mark == Mark::Heading(6))
        .map(|(range, _)| range.clone())
        .collect();
    marks
        .into_iter()
        .map(|(range, mark)| {
            let within =
                |outer: &Range<usize>| outer.start <= range.start && range.end <= outer.end;
            let plain = Highlight::new(match muted.iter().any(within) {
                true => colors.fg_muted,
                false => colors.fg,
            });
            let range = match mark {
                Mark::Strike => {
                    let span = &text[range.clone()];
                    let edge = span.len() - span.trim_start_matches('~').len();
                    range.start + edge..range.end - edge
                }
                _ => range,
            };
            let highlight = match mark {
                Mark::Strong | Mark::Heading(_) => Highlight {
                    weight: Some(HEAVY),
                    ..plain
                },
                Mark::Emphasis => Highlight {
                    italic: true,
                    ..plain
                },
                Mark::Strike => Highlight {
                    strike: true,
                    ..Highlight::new(colors.fg_muted)
                },
                Mark::Code => Highlight {
                    background: Some(colors.sunken),
                    ..Highlight::new(colors.fg)
                },
                Mark::Link => Highlight::new(colors.link),
                Mark::Quote => Highlight::new(colors.fg_muted),
                Mark::Syntax => Highlight::new(colors.fg_subtle),
            };
            (range, highlight)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<(&str, Mark)> {
        marks(text)
            .into_iter()
            .map(|(range, mark)| (&text[range], mark))
            .collect()
    }

    #[test]
    fn styles_carry_their_markers_as_syntax() {
        use Mark::*;
        assert_eq!(
            found("a **bold** and *it* ~~no~~"),
            [
                ("**bold**", Strong),
                ("**", Syntax),
                ("**", Syntax),
                ("*it*", Emphasis),
                ("*", Syntax),
                ("*", Syntax),
                ("~~no~~", Strike),
                ("~~", Syntax),
                ("~~", Syntax),
            ]
        );
    }

    #[test]
    fn code_links_and_headings_mark_their_syntax() {
        use Mark::*;
        assert_eq!(found("`x`"), [("`x`", Code), ("`", Syntax), ("`", Syntax)]);
        assert_eq!(
            found("see [the docs](https://ely.dev)"),
            [
                ("[the docs](https://ely.dev)", Link),
                ("[", Syntax),
                ("](https://ely.dev)", Syntax)
            ]
        );
        assert_eq!(found("## Lift"), [("## Lift", Heading(2)), ("## ", Syntax)]);
    }

    #[test]
    fn reference_links_mark_their_syntax() {
        use Mark::*;
        let defined = "\n\n[site]: https://ely.dev\n";
        for (link, open, close) in [
            ("[the site][site]", "[", "][site]"),
            ("[site][]", "[", "][]"),
            ("[site]", "[", "]"),
        ] {
            let text = format!("{link}{defined}");
            assert_eq!(
                found(&text),
                [(link, Link), (open, Syntax), (close, Syntax)],
                "{link}"
            );
        }
    }
}
