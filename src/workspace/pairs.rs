use std::ops::Range;

use stwdiu_ui::controls::TextInput;
use gpui::{App, Entity, Keystroke, Window};

#[derive(Default)]
pub(super) struct Pairs {
    pending: Vec<Pair>,
    previous: String,
    edits: u64,
    last_smart_edit: u64,
}

#[derive(Clone, Copy)]
struct Pair {
    open: usize,
    close: usize,
    opener: char,
    closer: char,
    typed_closer: char,
    multiline: bool,
}

impl Pairs {
    pub(super) fn changed(&mut self, field: &TextInput) {
        if self.pending.is_empty() {
            return;
        }
        let (edits, composing) = field.edits();
        let before = self.previous.as_bytes();
        let after = field.text().as_bytes();
        if self.edits == edits && before == after {
            return;
        }
        if composing || edits != self.edits + 1 {
            *self = Self::default();
            return;
        }

        // The selection and resulting caret disambiguate edits next to identical
        // delimiters, such as inserting a bracket inside an existing pair.
        let previous_selection = field.edited_from();
        let caret = field.cursor();
        let start = before
            .iter()
            .zip(after)
            .take(previous_selection.start.min(caret))
            .take_while(|(left, right)| left == right)
            .count();
        let tail = before[start..]
            .iter()
            .rev()
            .zip(after[start..].iter().rev())
            .take(
                before
                    .len()
                    .saturating_sub(previous_selection.end)
                    .min(after.len() - caret),
            )
            .take_while(|(left, right)| left == right)
            .count();
        let replaced = start..before.len() - tail;
        let inserted = after.len() - tail - start;
        self.shift(replaced, inserted);
        self.remember(field);
    }

    pub(super) fn ignore_edit(&mut self, field: &TextInput) {
        self.last_smart_edit = field.edits().0;
    }

    /// Applies smart typography to short insertions committed outside `key()`
    /// (for example, Android software keyboard / IME single-char or word commits).
    pub(super) fn after_change(
        &mut self,
        input: &Entity<TextInput>,
        smart_typography: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        let field = input.read(cx);
        let (edits, composing) = field.edits();
        if edits <= self.last_smart_edit {
            return;
        }
        self.last_smart_edit = edits;
        if !smart_typography || composing || !field.selection().is_empty() {
            return;
        }
        let at = field.cursor();
        let prev = field.edited_from();
        if at <= prev.start || at - prev.start > 64 {
            return;
        }
        let source = field.text();
        let Some(inserted) = source.get(prev.start..at) else {
            return;
        };
        if !inserted.contains(['-', '.', '"', '\'']) {
            return;
        }
        // Single-character IME commit (standard soft-keyboard typing).
        if at == prev.start + 1 {
            let before_at = at - 1;
            if escaped(source, before_at) || in_literal_context(source, before_at) {
                return;
            }
            let ch = inserted.chars().next().unwrap();
            let replacement: Option<(Range<usize>, &str)> = match ch {
                '-' if should_em_dash(source, before_at) => Some((before_at - 1..at, "—")),
                '.' if source[..before_at].ends_with("..") => Some((before_at - 2..at, "…")),
                '"' => Some((
                    before_at..at,
                    if is_opening_quote(source, before_at) {
                        "\u{201c}"
                    } else {
                        "\u{201d}"
                    },
                )),
                '\'' => Some((
                    before_at..at,
                    if is_opening_quote(source, before_at) {
                        "\u{2018}"
                    } else {
                        "\u{2019}"
                    },
                )),
                _ => None,
            };
            if let Some((range, text)) = replacement {
                let end = range.start + text.len();
                self.replace(input, range, text, end..end, window, cx);
            }
            return;
        }

        // Multi-character IME word commit (e.g. Android Gboard swipe-typing `don't`).
        let converted = convert_smart_slice(source, prev.start, at);
        if converted != inserted {
            let end = prev.start + converted.len();
            self.replace(input, prev.start..at, &converted, end..end, window, cx);
        }
    }

    pub(super) fn key(
        &mut self,
        key: &Keystroke,
        input: &Entity<TextInput>,
        auto_pairs: bool,
        smart_typography: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        if !auto_pairs && !smart_typography {
            return false;
        }
        let field = input.read(cx);
        if field.edits().1
            || key.modifiers.control
            || key.modifiers.platform
            || key.modifiers.function
        {
            return false;
        }
        self.changed(field);
        let selection = field.selection();
        let source = field.text();
        let at = selection.start;

        if auto_pairs
            && key.key == "enter"
            && !key.modifiers.modified()
            && self.pending.iter().any(|pair| {
                pair.multiline
                    && pair.open < at
                    && selection.end <= pair.close
                    && source[pair.open..at].contains('\n')
            })
        {
            self.replace(input, selection, "\n", at + 1..at + 1, window, cx);
            return true;
        }

        let pending = selection
            .is_empty()
            .then(|| self.pending.iter().position(|pair| pair.close == at))
            .flatten();
        let typed = single_char(key.key_char.as_deref());

        if auto_pairs && let Some(index) = pending {
            let pair = self.pending[index];
            let open_len = pair.opener.len_utf8();
            let close_len = pair.closer.len_utf8();
            if !key.modifiers.modified() {
                if key.key == "backspace" && pair.open + open_len == at {
                    self.replace(
                        input,
                        pair.open..at + close_len,
                        "",
                        pair.open..pair.open,
                        window,
                        cx,
                    );
                    return true;
                }
                if key.key == "enter"
                    && let Some((indent, count)) = line_pair(source, pair)
                {
                    if matches!(pair.opener, '*' | '_') {
                        self.replace(input, at..at + count, "", at..at, window, cx);
                        return false;
                    }
                    let line = format!("\n{indent}");
                    let body = at + line.len();
                    self.pending[index].multiline = true;
                    self.replace(input, at..at, &line.repeat(2), body..body, window, cx);
                    return true;
                }
            }
            if typed == Some(' ')
                && pair.opener == '*'
                && pair.open + open_len == at
                && source[..pair.open]
                    .rsplit('\n')
                    .next()
                    .unwrap()
                    .trim_matches([' ', '\t', '>'])
                    .is_empty()
            {
                self.replace(input, at..at + close_len, " ", at + 1..at + 1, window, cx);
                return true;
            }
            if typed.is_some_and(|ch| ch == pair.closer || ch == pair.typed_closer)
                && !escaped(source, at)
                && !(pair.open + open_len == at && repeatable(pair.opener))
            {
                self.pending.remove(index);
                self.remember(field);
                let next = at + close_len;
                input.update(cx, |input, cx| input.select(next..next, cx));
                return true;
            }
        }

        let Some(typed_char) = typed else {
            return false;
        };

        // Smart typography conversions (outside code/math/links/comments and when not escaped).
        if smart_typography && !escaped(source, at) && !in_literal_context(source, at) {
            if typed_char == '-' && selection.is_empty() && should_em_dash(source, at) {
                let start = at - 1;
                let end = start + '—'.len_utf8();
                self.replace(input, start..at, "—", end..end, window, cx);
                return true;
            }
            if typed_char == '.' && selection.is_empty() && source[..at].ends_with("..") {
                let start = at - 2;
                let end = start + '…'.len_utf8();
                self.replace(input, start..at, "…", end..end, window, cx);
                return true;
            }
            if matches!(typed_char, '"' | '\'') {
                let (open_q, close_q) = if typed_char == '"' {
                    ('\u{201c}', '\u{201d}')
                } else {
                    ('\u{2018}', '\u{2019}')
                };
                if auto_pairs
                    && (!selection.is_empty()
                        || (can_open(source, at, typed_char, pending.is_some())
                            && is_opening_quote(source, at)))
                {
                    self.insert_pair(input, selection, open_q, close_q, typed_char, window, cx);
                    return true;
                }
                let ch = if selection.is_empty() && is_opening_quote(source, at) {
                    open_q
                } else {
                    close_q
                };
                let mut buf = [0u8; 4];
                let s = ch.encode_utf8(&mut buf);
                let end = at + s.len();
                self.replace(input, selection, s, end..end, window, cx);
                return true;
            }
        }

        if !auto_pairs {
            return false;
        }

        let closer = match typed_char {
            '(' => ')',
            '[' => ']',
            '{' => '}',
            '\'' | '"' | '`' | '$' | '*' | '_' | '~' => typed_char,
            _ => return false,
        };
        if escaped(source, at)
            || (selection.is_empty() && !can_open(source, at, typed_char, pending.is_some()))
        {
            return false;
        }

        self.insert_pair(input, selection, typed_char, closer, closer, window, cx);
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_pair(
        &mut self,
        input: &Entity<TextInput>,
        selection: Range<usize>,
        opener: char,
        closer: char,
        typed_closer: char,
        window: &mut Window,
        cx: &mut App,
    ) {
        let at = selection.start;
        let open_len = opener.len_utf8();
        let selected = input.read(cx).text()[selection.clone()].to_owned();
        let close = selection.end + open_len;
        if selected.contains("\r\n") {
            // TextInput normalizes inserted line endings. Insert just the delimiters
            // around existing CRLF text so the selected content stays intact.
            let end = selection.end;
            self.replace(input, end..end, &closer.to_string(), end..end, window, cx);
            self.replace(
                input,
                at..at,
                &opener.to_string(),
                at + open_len..close,
                window,
                cx,
            );
        } else {
            let replacement = format!("{opener}{selected}{closer}");
            self.replace(
                input,
                selection,
                &replacement,
                at + open_len..close,
                window,
                cx,
            );
        }
        self.pending.push(Pair {
            open: at,
            close,
            opener,
            closer,
            typed_closer,
            multiline: false,
        });
        self.remember(input.read(cx));
    }

    fn replace(
        &mut self,
        input: &Entity<TextInput>,
        replaced: Range<usize>,
        text: &str,
        selection: Range<usize>,
        window: &mut Window,
        cx: &mut App,
    ) {
        input.update(cx, |input, cx| {
            input.select(replaced.clone(), cx);
            input.insert(text, window, cx);
            input.select(selection, cx);
        });
        self.shift(replaced, text.len());
        let field = input.read(cx);
        self.last_smart_edit = field.edits().0;
        self.remember(field);
    }

    fn shift(&mut self, replaced: Range<usize>, inserted: usize) {
        let moved = |at| {
            if replaced.contains(&at) {
                None
            } else if at >= replaced.end {
                Some(at - replaced.len() + inserted)
            } else {
                Some(at)
            }
        };
        self.pending.retain_mut(|pair| {
            let (Some(open), Some(close)) = (moved(pair.open), moved(pair.close)) else {
                return false;
            };
            pair.open = open;
            pair.close = close;
            true
        });
    }

    fn remember(&mut self, field: &TextInput) {
        let source = field.text();
        self.pending.retain(|pair| {
            source.get(pair.open..).is_some_and(|s| s.starts_with(pair.opener))
                && source
                    .get(pair.close..)
                    .is_some_and(|s| s.starts_with(pair.closer))
        });
        self.previous.clear();
        if !self.pending.is_empty() {
            self.previous.push_str(source);
            self.edits = field.edits().0;
        }
    }
}

fn single_char(text: Option<&str>) -> Option<char> {
    let mut chars = text?.chars();
    let ch = chars.next()?;
    chars.next().is_none().then_some(ch)
}

fn escaped(source: &str, at: usize) -> bool {
    source[..at]
        .bytes()
        .rev()
        .take_while(|byte| *byte == b'\\')
        .count()
        % 2
        != 0
}

fn repeatable(opener: char) -> bool {
    matches!(opener, '`' | '$' | '*' | '_' | '~')
}

fn can_open(source: &str, at: usize, opener: char, inside_pair: bool) -> bool {
    let before = source[..at].chars().next_back();
    let after = source[at..].chars().next();
    (inside_pair || after.is_none_or(|ch| ch.is_whitespace() || ")]}>,.:;!?".contains(ch)))
        && (!matches!(opener, '\'' | '"' | '_') || !before.is_some_and(char::is_alphanumeric))
}

fn is_opening_quote(source: &str, at: usize) -> bool {
    match source[..at].chars().next_back() {
        None => true,
        Some(ch) => {
            ch.is_whitespace()
                || matches!(
                    ch,
                    '(' | '[' | '{' | '<' | '-' | '—' | '–' | '/' | '*' | '_' | '~' | '>'
                        | '\u{201c}'
                        | '\u{2018}'
                )
        }
    }
}

fn convert_smart_slice(source: &str, start: usize, end: usize) -> String {
    let slice = &source[start..end];
    let mut out = String::with_capacity(slice.len());
    let mut prev_char = source[..start].chars().next_back();
    let mut offset = start;
    let mut chars = slice.char_indices().peekable();
    while let Some((rel, ch)) = chars.next() {
        let abs = start + rel;
        // Recompute literal/escape state against the original source so inline code,
        // math, links, comments, and backslash escapes inside the slice stay untouched.
        if escaped(source, abs) || in_literal_context(source, abs) {
            out.push(ch);
            prev_char = Some(ch);
            offset = abs + ch.len_utf8();
            continue;
        }
        if ch == '.'
            && source[abs..end].starts_with("...")
        {
            out.push('…');
            prev_char = Some('…');
            let _ = chars.next();
            let _ = chars.next();
            offset = abs + 3;
            continue;
        }
        if ch == '-'
            && source[abs..end].starts_with("--")
            && should_em_dash(source, abs + 1)
        {
            out.push('—');
            prev_char = Some('—');
            let _ = chars.next();
            offset = abs + 2;
            continue;
        }
        let opening = prev_char.is_none_or(|p| {
            p.is_whitespace()
                || matches!(
                    p,
                    '(' | '[' | '{' | '<' | '-' | '—' | '–' | '/' | '*' | '_' | '~' | '>'
                        | '\u{201c}'
                        | '\u{2018}'
                )
        });
        let mapped = match ch {
            '"' => {
                if opening {
                    '\u{201c}'
                } else {
                    '\u{201d}'
                }
            }
            '\'' => {
                if opening {
                    '\u{2018}'
                } else {
                    '\u{2019}'
                }
            }
            other => other,
        };
        out.push(mapped);
        prev_char = Some(mapped);
        offset = abs + ch.len_utf8();
    }
    let _ = offset;
    out
}

fn should_em_dash(source: &str, at: usize) -> bool {
    let before = &source[..at];
    if !before.ends_with('-') {
        return false;
    }
    // Keep HTML comments (`<!--`) intact.
    if before.ends_with("<!-") {
        return false;
    }
    // Keep horizontal rules / YAML frontmatter (`---`) and list items at line start intact.
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let line_prefix = &before[line_start..];
    if line_prefix
        .trim_matches(|ch: char| ch.is_whitespace() || ch == '-' || ch == '>')
        .is_empty()
    {
        return false;
    }
    true
}

/// Returns true when the caret sits inside a fenced code block, YAML frontmatter,
/// inline code span, LaTeX math span, HTML comment, or link destination where smart
/// punctuation should never alter ASCII syntax.
pub(super) fn in_literal_context(source: &str, at: usize) -> bool {
    let prefix = &source[..at];

    // Check YAML frontmatter (`---` at byte 0 through closing `---`).
    if let Some(rest) = source.strip_prefix("---\n").or_else(|| source.strip_prefix("---\r\n")) {
        let header_len = source.len() - rest.len();
        let mut cursor = header_len;
        let mut closed = false;
        for line in rest.split('\n') {
            let trimmed = line.trim_end_matches('\r');
            let line_end = cursor + line.len();
            if trimmed == "---" || trimmed == "..." {
                if at <= line_end {
                    return true;
                }
                closed = true;
                break;
            }
            cursor = line_end + 1;
        }
        if !closed && at >= header_len {
            return true;
        }
        if at < header_len {
            return true;
        }
    }

    // Check fenced code blocks (``` or ~~~), display math blocks ($$), and multiline HTML comments.
    let mut fence: Option<char> = None;
    let mut in_display_math = false;
    let mut in_comment = false;
    for line in prefix.split('\n') {
        let clean = line.trim_end_matches('\r');
        let trimmed = clean.trim_start();
        if in_comment {
            if let Some(close) = clean.find("-->") {
                in_comment = false;
                let after = &clean[close + 3..];
                if let Some(open) = after.rfind("<!--")
                    && !after[open + 4..].contains("-->")
                {
                    in_comment = true;
                }
            }
            continue;
        }
        if let Some(marker) = fence {
            if trimmed.starts_with(&marker.to_string().repeat(3)) {
                fence = None;
            }
        } else if trimmed.starts_with("```") {
            fence = Some('`');
        } else if trimmed.starts_with("~~~") {
            fence = Some('~');
        } else if trimmed == "$$" || (trimmed.starts_with("$$") && !trimmed[2..].contains("$$")) {
            in_display_math = !in_display_math;
        } else if let Some(open) = clean.rfind("<!--")
            && !clean[open + 4..].contains("-->")
        {
            in_comment = true;
        }
    }
    if fence.is_some() || in_display_math || in_comment {
        return true;
    }

    // Current-line checks: inline code, inline math, wiki/markdown links, HTML comments.
    let line_start = prefix.rfind('\n').map_or(0, |i| i + 1);
    let line = prefix[line_start..].trim_end_matches('\r');

    if count_unescaped(line, '`') % 2 == 1 {
        return true;
    }
    if count_unescaped(line, '$') % 2 == 1 {
        return true;
    }
    if let Some(open) = line.rfind("[[")
        && !line[open + 2..].contains("]]")
    {
        return true;
    }
    if let Some(open) = line.rfind("](")
        && !line[open + 2..].contains(')')
    {
        return true;
    }
    if let Some(open) = line.rfind("<!--")
        && !line[open + 4..].contains("-->")
    {
        return true;
    }

    false
}

fn count_unescaped(text: &str, needle: char) -> usize {
    let mut count = 0;
    let mut escaped = false;
    for ch in text.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == needle {
            count += 1;
        }
    }
    count
}

fn line_pair(source: &str, pair: Pair) -> Option<(&str, usize)> {
    let marker = pair.opener;
    let minimum = match marker {
        '$' => 2,
        '`' | '~' | '*' | '_' => 3,
        _ => return None,
    };
    let line_start = source[..pair.close].rfind('\n').map_or(0, |at| at + 1);
    let line = &source[line_start..pair.close];
    let opening = line.trim_start_matches([' ', '\t']);
    let indent = &line[..line.len() - opening.len()];
    let count = opening.chars().take_while(|&ch| ch == pair.opener).count();
    let info = &opening[count * pair.opener.len_utf8()..];
    let tail = source[pair.close..].split(['\r', '\n']).next()?;
    let closing = tail.chars().take_while(|&ch| ch == pair.closer).count();
    (count >= minimum
        && pair.open < line_start + indent.len() + count * pair.opener.len_utf8()
        && (matches!(marker, '`' | '~') || info.trim().is_empty())
        && (marker != '`' || !info.contains('`'))
        && count == closing
        && tail[closing * pair.closer.len_utf8()..].trim().is_empty())
    .then_some((indent, count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_context_protects_code_math_links_and_comments() {
        let code = "Before `inline code ";
        assert!(in_literal_context(code, code.len()));
        let after_code = "Before `inline` prose ";
        assert!(!in_literal_context(after_code, after_code.len()));

        let fenced = "```rust\nlet x = ";
        assert!(in_literal_context(fenced, fenced.len()));
        let after_fenced = "```rust\nlet x = 1;\n```\nProse ";
        assert!(!in_literal_context(after_fenced, after_fenced.len()));

        let math = "Energy $E = ";
        assert!(in_literal_context(math, math.len()));
        let link = "See [[Wiki ";
        assert!(in_literal_context(link, link.len()));
        let md_link = "See [text](https://example.com/";
        assert!(in_literal_context(md_link, md_link.len()));
        let comment = "<!-- twome: ";
        assert!(in_literal_context(comment, comment.len()));
    }

    #[test]
    fn em_dash_skips_horizontal_rules_and_html_comments() {
        assert!(!should_em_dash("-", 1));
        assert!(!should_em_dash("--", 2));
        assert!(!should_em_dash("  -", 3));
        assert!(!should_em_dash("<!-", 3));
        assert!(should_em_dash("word-", 5));
        assert!(should_em_dash("word -", 6));
    }

    #[test]
    fn opening_vs_closing_quote_detection() {
        assert!(is_opening_quote("", 0));
        assert!(is_opening_quote("He said ", 8));
        assert!(is_opening_quote("(", 1));
        assert!(is_opening_quote("wait—", "wait—".len()));
        assert!(!is_opening_quote("don", 3));
        assert!(!is_opening_quote("Hello", 5));
        assert!(!is_opening_quote("Hello.", 6));
    }
}
