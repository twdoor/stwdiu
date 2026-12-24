use std::ops::Range;

use crate::markdown::mdast::Node;

use super::span;

/// How a piece's source turns into its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Escapes {
    Plain,
    /// Backslash escapes and references, as Markdown reads them.
    Markdown,
    /// References, as HTML reads them.
    Html,
    /// Escaped pipes, as a table cell's code reads them.
    Pipes,
}

/// A leaf's written span and how it reads.
pub(super) fn written(node: &Node, source: &str) -> Option<(Range<usize>, Escapes)> {
    let whole = match node {
        Node::Text(_)
        | Node::Break(_)
        | Node::Html(_)
        | Node::FootnoteReference(_)
        | Node::Image(_)
        | Node::ImageReference(_)
        | Node::InlineCode(_)
        | Node::InlineMath(_) => span(node),
        _ => return None,
    };
    Some(match node {
        Node::Text(_) => (whole, Escapes::Markdown),
        Node::InlineCode(_) => (inside(source, whole, '`'), Escapes::Plain),
        Node::InlineMath(_) => (crate::markdown::math_inside(source, whole), Escapes::Plain),
        _ => (whole, Escapes::Plain),
    })
}

/// A code span's text, one end space cut each side.
pub(crate) fn inside(source: &str, whole: Range<usize>, mark: char) -> Range<usize> {
    let written = &source[whole.clone()];
    let open = written.len() - written.trim_start_matches(mark).len();
    let close = written.len() - written.trim_end_matches(mark).len();
    let text = &written[open..written.len().saturating_sub(close).max(open)];
    let blank = |ch: char| matches!(ch, ' ' | '\n' | '\r');
    let cut = text.starts_with(blank) && text.ends_with(blank) && !text.chars().all(blank);
    let width = |crlf: bool| if crlf { 2 } else { 1 };
    let (head, tail) = match cut {
        true => (
            width(text.starts_with("\r\n")),
            width(text.ends_with("\r\n")),
        ),
        false => (0, 0),
    };
    whole.start + open + head..whole.start + open + text.len() - tail
}

/// Where a block's text lines start: past a fence line.
pub(super) fn body(source: &str, node: &Node) -> usize {
    let whole = span(node);
    let written = &source[whole.clone()];
    let fenced = matches!(node, Node::Yaml(_) | Node::Toml(_))
        || ["```", "~~~"]
            .iter()
            .any(|fence| written.starts_with(fence));
    match fenced {
        true => lines(written)
            .nth(1)
            .map_or(whole.end, |line| whole.start + line.start),
        false => whole.start,
    }
}

/// `text`'s lines without their endings, split as CommonMark splits.
fn lines(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut next = Some(0);
    std::iter::from_fn(move || {
        let start = next?;
        let rest = &text[start..];
        let Some(end) = rest.find(['\n', '\r']) else {
            next = None;
            return Some(start..text.len());
        };
        let width = if rest[end..].starts_with("\r\n") {
            2
        } else {
            1
        };
        next = Some(start + end + width);
        Some(start..start + end)
    })
}

/// Each drawn line set against the written line it ends.
pub(super) struct LineMap(Vec<Line>);

struct Line {
    drawn: Range<usize>,
    /// Where its written line starts, and its shared end.
    written: usize,
    common: usize,
    kept: usize,
    /// The char before the shared end, as a cut tab.
    before: usize,
}

impl LineMap {
    pub(super) fn new(source: &str, from: usize, drawn: &str) -> Option<Self> {
        let written = source.get(from..)?;
        let lines = lines(drawn).zip(lines(written)).map(|(line, place)| {
            let (shown, text) = (&drawn[line.clone()], &written[place.clone()]);
            let kept: usize = match text.ends_with(shown) {
                true => shown.len(),
                false => (shown.chars().rev())
                    .zip(text.chars().rev())
                    .take_while(|(a, b)| a == b)
                    .map(|(a, _)| a.len_utf8())
                    .sum(),
            };
            let common = text.len() - kept;
            let before =
                (text[..common].chars().next_back()).map_or(0, |ch| common - ch.len_utf8());
            Line {
                drawn: line,
                written: from + place.start,
                common,
                kept,
                before,
            }
        });
        Some(Self(lines.collect()))
    }

    /// Source byte under drawn byte `at`.
    pub(super) fn at(&self, at: usize) -> Option<usize> {
        let line = self
            .0
            .get(self.0.partition_point(|line| line.drawn.end < at))?;
        let column = at.saturating_sub(line.drawn.start);
        let shared = line.drawn.len() - line.kept;
        Some(
            line.written
                + match column.checked_sub(shared) {
                    Some(into) => line.common + into,
                    None => line.before,
                },
        )
    }
}
