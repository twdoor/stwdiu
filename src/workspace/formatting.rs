use std::ops::Range;

use super::Workspace;
use crate::actions::Action;
use gpui::{Context, Window};

struct Edit {
    replace: Range<usize>,
    text: String,
    select: Range<usize>,
}

impl Workspace {
    pub(super) fn format_text(
        &mut self,
        slot: usize,
        action: &Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(input) = self.panes[slot].writing_input().cloned() else {
            return;
        };
        if input.read(cx).edits().1 {
            return;
        }
        self.panes[slot].enter = None;
        self.focus_pane(slot, window, cx);
        input.update(cx, |input, cx| {
            let text = input.text();
            let selection = input.selection();
            let edit = match action {
                Action::Quote => lines(text, selection, "> "),
                Action::Bullets => lines(text, selection, "- "),
                Action::Bold => inline(text, selection, "**"),
                Action::Italic => inline(text, selection, "*"),
                Action::Strike => inline(text, selection, "~~"),
                Action::Highlight => inline(text, selection, "=="),
                Action::Code => inline(text, selection, "`"),
                _ => return,
            };
            input.begin_undo_group(cx);
            if !edit.replace.is_empty() || !edit.text.is_empty() {
                input.select(edit.replace, cx);
                input.insert(&edit.text, window, cx);
            }
            input.select(edit.select, cx);
            input.end_undo_group(cx);
        });
    }
}

// Source ranges include delimiters. Inner ranges hold the editable text.
#[derive(Debug)]
struct Mark {
    outer: Range<usize>,
    inner: Range<usize>,
}

impl Mark {
    fn new(outer: Range<usize>, width: usize) -> Self {
        Self {
            inner: outer.start + width..outer.end - width,
            outer,
        }
    }
}

// A selection can include both sets of delimiters around nested styles,
// or just the visible words. Preserve the style that wasn't toggled.
fn nested_delimiters(left: &str, right: &str) -> bool {
    !left.is_empty()
        && left == right
        && left
            .chars()
            .all(|c| matches!(c, '*' | '_' | '~' | '=' | '`'))
}

#[derive(Default)]
struct Markdown {
    marks: Vec<Mark>,
    blocks: Vec<Range<usize>>,
    literals: Vec<Range<usize>>,
}

impl Markdown {
    fn read(text: &str, marker: &str, selection: &Range<usize>) -> Self {
        use pulldown_cmark::{Event, Options, Parser, Tag};
        let mut result = Self::default();
        let options = Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_MATH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_SUBSCRIPT;
        for (event, span) in Parser::new_ext(text, options).into_offset_iter() {
            if span.start > selection.end {
                break;
            }
            if span.end < selection.start {
                continue;
            }
            let width = match event {
                Event::Start(Tag::CodeBlock(_)) | Event::Rule | Event::DisplayMath(_) => {
                    result.blocks.push(span);
                    continue;
                }
                Event::Code(_) if marker == "`" => {
                    let source = &text[span.clone()];
                    let ticks = source.len() - source.trim_start_matches('`').len();
                    let padded = source[ticks..].starts_with(' ')
                        && source[..source.len() - ticks].ends_with(' ')
                        && !source[ticks..source.len() - ticks].trim().is_empty();
                    ticks + usize::from(padded)
                }
                Event::Code(_) | Event::InlineMath(_) => {
                    result.literals.push(span);
                    continue;
                }
                Event::Start(Tag::Strong) if marker == "**" => 2,
                Event::Start(Tag::Emphasis) if marker == "*" => 1,
                Event::Start(Tag::Strikethrough) if marker == "~~" => 2,
                _ => continue,
            };
            // The outermost instance owns nested occurrences of the same style.
            if span.len() >= 2 * width
                && result
                    .marks
                    .last()
                    .is_none_or(|m| m.outer.end <= span.start)
            {
                result.marks.push(Mark::new(span, width));
            }
        }
        // Highlight is a Stwdiu extension, outside CommonMark's emphasis rules.
        if marker == "==" {
            let start = text[..selection.start].rfind('\n').map_or(0, |i| i + 1);
            let end = text[selection.end..]
                .find('\n')
                .map_or(text.len(), |i| selection.end + i);
            let mut opening = None;
            for (at, _) in text[start..end].match_indices(marker) {
                let at = at + start;
                if text[..at].ends_with(['\\', '='])
                    || text[at + 2..].starts_with('=')
                    || result.literals.iter().any(|r| r.contains(&at))
                {
                    continue;
                }
                if let Some(left) = opening.take()
                    && !text[left..at].contains('\n')
                {
                    result.marks.push(Mark::new(left..at + 2, 2));
                } else {
                    opening = Some(at);
                }
            }
        }
        result
    }
}

impl Edit {
    fn select(select: Range<usize>) -> Self {
        Self {
            replace: 0..0,
            text: String::new(),
            select,
        }
    }
}

fn inline(text: &str, range: Range<usize>, marker: &str) -> Edit {
    let markdown = Markdown::read(text, marker, &range);
    if range.is_empty() {
        let at = range.start;
        let width = marker.len();
        if text[..at].ends_with(marker) && text[at..].starts_with(marker) {
            return Edit {
                replace: at - width..at + width,
                text: String::new(),
                select: at - width..at - width,
            };
        }
        if let Some(mark) = markdown.marks.iter().find(|mark| mark.inner.end == at) {
            return Edit::select(mark.outer.end..mark.outer.end);
        }
        if markdown.blocks.iter().any(|r| r.contains(&at))
            || markdown.literals.iter().any(|r| r.start < at && at < r.end)
        {
            return Edit::select(range);
        }
        return Edit {
            replace: range,
            text: marker.repeat(2),
            select: at + width..at + width,
        };
    }
    // Decide the toggle direction once. A partially bold selection becomes
    // uniformly bold, including when it spans several paragraphs.
    let mut pieces = Vec::new();
    let mut pos = range.start;
    let mut blocks = markdown.blocks.iter().peekable();
    for line in text[range.clone()].split_inclusive('\n') {
        let start = pos;
        pos += line.len();
        while blocks.peek().is_some_and(|r| r.end <= start) {
            blocks.next();
        }
        if blocks.peek().is_some_and(|r| r.start < pos) {
            continue;
        }
        let prefix = if start == 0 || text[..start].ends_with('\n') {
            block_prefix(line)
        } else {
            0
        };
        let body = &line[prefix..];
        let trimmed = body.trim();
        if trimmed.is_empty() {
            continue;
        }
        let left = start + prefix + body.len() - body.trim_start().len();
        let target = left..left + trimmed.len();
        if markdown.literals.iter().any(|r| {
            r.start < target.start && target.start < r.end
                || r.start < target.end && target.end < r.end
        }) {
            continue;
        }
        let first = markdown
            .marks
            .partition_point(|m| m.outer.end <= target.start);
        let last = markdown
            .marks
            .partition_point(|m| m.outer.start < target.end);
        let marks = &markdown.marks[first..last];
        // Leave an emphasis run that extends onto another line intact.
        if marks.iter().any(|m| text[m.outer.clone()].contains('\n')) {
            continue;
        }
        let covered = match marks {
            [mark] if mark.outer.start <= target.start && mark.outer.end >= target.end => true,
            [mark] if target.start < mark.outer.start && target.end > mark.outer.end => {
                nested_delimiters(
                    &text[target.start..mark.outer.start],
                    &text[mark.outer.end..target.end],
                )
            }
            _ => false,
        };
        pieces.push((target, marks, covered));
    }
    if pieces.is_empty() {
        return Edit::select(range);
    }
    let remove = pieces.iter().all(|(_, _, covered)| *covered);
    let mut edits = pieces
        .into_iter()
        .filter(|(_, _, covered)| remove || !covered)
        .map(|(target, marks, _)| span(text, target, marker, marks, remove));
    let first = edits.next().unwrap();
    if !text[range.clone()].contains('\n') {
        return first;
    }
    let begin = range.start.min(first.replace.start);
    let mut cursor = begin;
    let mut result = String::new();
    for edit in std::iter::once(first).chain(edits) {
        result.push_str(&text[cursor..edit.replace.start]);
        result.push_str(&edit.text);
        cursor = edit.replace.end;
    }
    let end = range.end.max(cursor);
    result.push_str(&text[cursor..end]);
    let text = result.replace("\r\n", "\n");
    Edit {
        replace: begin..end,
        select: begin..begin + text.len(),
        text,
    }
}

fn span(text: &str, target: Range<usize>, marker: &str, marks: &[Mark], remove: bool) -> Edit {
    if remove {
        let mark = &marks[0];
        let from = target.start.max(mark.inner.start).min(mark.inner.end);
        let to = target.end.min(mark.inner.end).max(from);
        let open = &text[mark.outer.start..mark.inner.start];
        let close = &text[mark.inner.end..mark.outer.end];
        let mut result = String::new();
        let left = &text[mark.inner.start..from];
        let right = &text[to..mark.inner.end];
        // Removing the outer style in ***both*** must leave the inner pair intact.
        if nested_delimiters(left, right) {
            let start = mark.outer.start + left.len();
            return Edit {
                replace: mark.outer.clone(),
                text: text[mark.inner.clone()].to_owned(),
                select: start..start + to - from,
            };
        }
        if !left.trim().is_empty() {
            result.push_str(open);
            result.push_str(left.trim_end());
            result.push_str(close);
        }
        result.push_str(&left[left.trim_end().len()..]);
        let start = mark.outer.start + result.len();
        result.push_str(&text[from..to]);
        result.push_str(&right[..right.len() - right.trim_start().len()]);
        if !right.trim().is_empty() {
            result.push_str(open);
            result.push_str(right.trim_start());
            result.push_str(close);
        }
        return Edit {
            replace: mark.outer.clone(),
            text: result,
            select: start..start + to - from,
        };
    }
    let start = marks
        .first()
        .map_or(target.start, |m| target.start.min(m.outer.start));
    let end = marks
        .last()
        .map_or(target.end, |m| target.end.max(m.outer.end));
    let mut content = String::new();
    let mut pos = start;
    for mark in marks {
        content.push_str(&text[pos..mark.outer.start]);
        content.push_str(&text[mark.inner.clone()]);
        pos = mark.outer.end;
    }
    content.push_str(&text[pos..end]);
    let (open, close) = if marker == "`" {
        let ticks = content
            .split(|c| c != '`')
            .map(str::len)
            .max()
            .unwrap_or_default()
            + 1;
        let fence = "`".repeat(ticks);
        if content.starts_with('`') || content.ends_with('`') {
            (format!("{fence} "), format!(" {fence}"))
        } else {
            (fence.clone(), fence)
        }
    } else {
        (marker.to_owned(), marker.to_owned())
    };
    let inner = start + open.len();
    Edit {
        replace: start..end,
        text: format!("{open}{content}{close}"),
        select: inner..inner + content.len(),
    }
}

fn block_prefix(line: &str) -> usize {
    let mut body = line.trim_start();
    while let Some((token, rest)) = body.split_once(' ') {
        let heading =
            token.len() <= 6 && token.starts_with('#') && token.trim_matches('#').is_empty();
        let number = token
            .strip_suffix(['.', ')'])
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|n| n.is_ascii_digit()));
        if !heading && !number && !matches!(token, ">" | "-" | "+" | "*") {
            break;
        }
        body = rest.trim_start();
        if matches!(token, "-" | "+" | "*")
            && ["[ ] ", "[x] ", "[X] "]
                .iter()
                .any(|state| body.starts_with(state))
        {
            body = body[4..].trim_start();
        }
    }
    line.len() - body.len()
}

fn lines(text: &str, selection: Range<usize>, prefix: &str) -> Edit {
    let start = text[..selection.start].rfind('\n').map_or(0, |i| i + 1);
    // A selection ending at the start of the next line excludes that line.
    let end = if !selection.is_empty() && text[..selection.end].ends_with('\n') {
        let last = selection.end - 1;
        if last > start && text[..last].ends_with('\r') {
            last - 1
        } else {
            last
        }
    } else {
        selection.end
            + text[selection.end..]
                .find('\n')
                .unwrap_or(text.len() - selection.end)
    };
    let source = &text[start..end];
    let markdown = Markdown::read(text, prefix, &(start..end));
    let mut offset = start;
    let rows = source
        .split('\n')
        .map(|line| {
            let at = offset;
            offset += line.len() + 1;
            let next = markdown.blocks.partition_point(|block| block.end <= at);
            let protected = markdown
                .blocks
                .get(next)
                .is_some_and(|block| block.start < offset);
            (line, protected)
        })
        .collect::<Vec<_>>();
    let existing = |body: &str| {
        body.starts_with(prefix)
            || prefix == "- " && (body.starts_with("* ") || body.starts_with("+ "))
    };
    let strip = rows
        .iter()
        .filter(|(line, protected)| !*protected && !line.trim().is_empty())
        .all(|(line, _)| existing(line.trim_start()))
        && !source.trim().is_empty();
    let mut result = String::new();
    let mut caret = selection.start;
    for (index, (line, protected)) in rows.into_iter().enumerate() {
        if index > 0 {
            result.push('\n');
        }
        if protected {
            result.push_str(line);
            continue;
        }
        let body = line.trim_start_matches([' ', '\t']);
        let indent = line.len() - body.len();
        result.push_str(&line[..indent]);
        if strip && existing(body) {
            result.push_str(&body[prefix.len()..]);
            caret = caret.saturating_sub(prefix.len()).max(start + indent);
        } else {
            if !existing(body) && (!body.is_empty() || source.is_empty()) {
                result.push_str(prefix);
                if caret >= start + indent {
                    caret += prefix.len();
                }
            }
            result.push_str(body);
        }
    }
    if result == source {
        return Edit::select(selection);
    }
    let text = result.replace("\r\n", "\n");
    let select = if selection.is_empty() {
        caret..caret
    } else {
        start..start + text.len()
    };
    Edit {
        replace: start..end,
        text,
        select,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(source: &str, edit: Edit) -> (String, Range<usize>) {
        let mut text = source.to_owned();
        text.replace_range(edit.replace, &edit.text);
        assert!(text.get(edit.select.clone()).is_some());
        (text, edit.select)
    }

    #[test]
    fn inline_marks_preserve_selection_and_toggle_in_both_directions() {
        for marker in ["**", "*", "~~", "==", "`"] {
            let text = "  世界  ";
            let (wrapped, selection) = apply(text, inline(text, 0..text.len(), marker));
            assert_eq!(wrapped, format!("  {marker}世界{marker}  "));
            assert_eq!(&wrapped[selection.clone()], "世界");
            for range in [selection, 2..wrapped.len() - 2] {
                assert_eq!(
                    apply(&wrapped, inline(&wrapped, range, marker)),
                    (text.into(), 2..8)
                );
            }
            let (pair, caret) = apply("", inline("", 0..0, marker));
            assert_eq!(
                apply(&pair, inline(&pair, caret, marker)),
                ("".into(), 0..0)
            );
        }
    }

    #[test]
    fn code_with_literal_backticks_round_trips() {
        let text = "a`b";
        let (wrapped, selection) = apply(text, inline(text, 0..3, "`"));
        assert_eq!(wrapped, "``a`b``");
        assert_eq!(
            apply(&wrapped, inline(&wrapped, selection, "`")),
            (text.into(), 0..3)
        );
        assert_eq!(
            apply(&wrapped, inline(&wrapped, 0..wrapped.len(), "`")),
            (text.into(), 0..3)
        );
    }

    #[test]
    fn formatting_a_draft_keeps_paragraphs_and_markdown_structure() {
        let draft = "# Draft\n\nFirst.\n\n***\n\n> - List\n2. Next\n\n~~~\ncode\n~~~\n";
        let (wrapped, selection) = apply(draft, inline(draft, 0..draft.len(), "**"));
        assert_eq!(
            wrapped,
            "# **Draft**\n\n**First.**\n\n***\n\n> - **List**\n2. **Next**\n\n~~~\ncode\n~~~\n"
        );
        assert_eq!(apply(&wrapped, inline(&wrapped, selection, "**")).0, draft);
        let (heading, selection) = apply(draft, inline(draft, 0..7, "*"));
        assert!(heading.starts_with("# *Draft*\n"));
        assert_eq!(apply(&heading, inline(&heading, selection, "*")).0, draft);
    }

    #[test]
    fn line_actions_preserve_empty_lines_and_exclude_the_next_line() {
        let text = "One\n\nTwo\nThree";
        for prefix in ["> ", "- "] {
            let (wrapped, selection) = apply(text, lines(text, 1..9, prefix));
            assert_eq!(wrapped, format!("{prefix}One\n\n{prefix}Two\nThree"));
            assert_eq!(apply(&wrapped, lines(&wrapped, selection, prefix)).0, text);
            let (wrapped, caret) = apply(text, lines(text, 6..6, prefix));
            assert_eq!(caret, 8..8);
            assert_eq!(
                apply(&wrapped, lines(&wrapped, caret, prefix)),
                (text.into(), 6..6)
            );
        }
    }

    fn toggle(source: &str, selection: &str, marker: &str) -> String {
        let at = source.find(selection).unwrap();
        let edit = inline(source, at..at + selection.len(), marker);
        let mut result = source.to_owned();
        result.replace_range(edit.replace, &edit.text);
        assert!(result.get(edit.select).is_some());
        result
    }

    #[test]
    fn partial_spans_and_nested_styles_preserve_neighbors() {
        assert_eq!(
            toggle("**one two three**", "two", "**"),
            "**one** two **three**"
        );
        assert_eq!(toggle("***both***", "both", "*"), "**both**");
        assert_eq!(toggle("***both***", "both", "**"), "*both*");
        assert_eq!(toggle("***both***", "***both***", "**"), "*both*");
        assert_eq!(toggle("__café__", "café", "**"), "café");
        assert_eq!(
            toggle("the **red** kite", "the **red** kite", "**"),
            "**the red kite**"
        );
        assert_eq!(
            toggle("a **red** kite", "red** kite", "**"),
            "a **red kite**"
        );
    }

    #[test]
    fn mixed_blocks_apply_the_same_style_and_skip_literals() {
        let text = "**one**\n\nTwo\n\n- [x] Done";
        assert_eq!(
            toggle(text, text, "**"),
            "**one**\n\n**Two**\n\n- [x] **Done**"
        );
        let text = "```rs\nlet café = 3;\n```\n\nThen";
        assert_eq!(toggle(text, "café", "**"), text);
        assert_eq!(
            lines(text, 0..text.len(), "- ").text,
            text.replace("Then", "- Then")
        );
        assert_eq!(
            toggle(text, "let café = 3;\n```\n\nThen", "*"),
            "```rs\nlet café = 3;\n```\n\n*Then*"
        );
        assert_eq!(
            toggle("Use `inline` code", "inline", "**"),
            "Use `inline` code"
        );
        let text = "* One\n  - Two\nThree";
        assert_eq!(
            lines(text, 0..text.len(), "- ").text,
            "* One\n  - Two\n- Three"
        );
    }
}
