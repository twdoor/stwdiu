use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListAction {
    /// Insert the continuation prefix at the current cursor (or replace empty selection).
    Continue(String),
    /// Delete the given byte range (e.g. an empty list marker line) to exit the list.
    ClearLine(Range<usize>),
}

/// Computes the list auto-continuation or list-exit action when pressing Enter at `cursor`
/// (with an empty selection) inside `source`.
pub fn list_enter_action(source: &str, cursor: usize) -> Option<ListAction> {
    if cursor > source.len() || !source.is_char_boundary(cursor) {
        return None;
    }
    let line_start = source[..cursor].rfind('\n').map_or(0, |idx| idx + 1);
    let line_end = find_line_end(source, cursor);
    if inside_frontmatter(source, line_start) || inside_fenced_code(source, line_start) {
        return None;
    }
    let newline = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let line = &source[line_start..line_end];
    let after_cursor = &source[cursor..line_end];
    let before_cursor_len = cursor - line_start;
    match evaluate_line(line, before_cursor_len, after_cursor) {
        Some(LineResult::Continue(prefix)) => {
            Some(ListAction::Continue(format!("{newline}{prefix}")))
        }
        Some(LineResult::Empty) => Some(ListAction::ClearLine(line_start..line_end)),
        None => None,
    }
}

/// Handles soft-keyboard / IME Enter commits where `\n` or `\r\n` has already been inserted
/// into `source` across `prev_start..cursor`.
pub fn list_after_newline(source: &str, prev_start: usize, cursor: usize) -> Option<ListAction> {
    if prev_start > cursor || cursor > source.len() {
        return None;
    }
    if !source.is_char_boundary(prev_start) || !source.is_char_boundary(cursor) {
        return None;
    }
    let inserted = &source[prev_start..cursor];
    if inserted != "\n" && inserted != "\r\n" {
        return None;
    }
    let prev_line_start = source[..prev_start].rfind('\n').map_or(0, |idx| idx + 1);
    if inside_frontmatter(source, prev_line_start) || inside_fenced_code(source, prev_line_start) {
        return None;
    }
    let prev_line = &source[prev_line_start..prev_start];
    let next_line_end = find_line_end(source, cursor);
    let after_cursor = &source[cursor..next_line_end];
    match evaluate_line(prev_line, prev_line.len(), after_cursor) {
        Some(LineResult::Continue(prefix)) => Some(ListAction::Continue(prefix)),
        Some(LineResult::Empty) => Some(ListAction::ClearLine(prev_line_start..cursor)),
        None => None,
    }
}

enum LineResult {
    Continue(String),
    Empty,
}

fn find_line_end(source: &str, from: usize) -> usize {
    let rel = source[from..].find('\n').unwrap_or(source.len() - from);
    let end = from + rel;
    if end > from && source.as_bytes()[end - 1] == b'\r' {
        end - 1
    } else {
        end
    }
}

fn evaluate_line(line: &str, cursor_in_line: usize, after_cursor: &str) -> Option<LineResult> {
    let indent_len = leading_indent_len(line);
    let indent = &line[..indent_len];
    let rest = &line[indent_len..];

    // 1. Checkbox list: `(- |* |+ )[( |x|X)]( |$)`
    if let Some((bullet, marker_len)) = parse_checkbox_marker(rest) {
        if cursor_in_line < indent_len + marker_len {
            return None;
        }
        let body_before = &rest[marker_len..cursor_in_line - indent_len];
        if body_before.trim().is_empty() && after_cursor.trim().is_empty() {
            return Some(LineResult::Empty);
        }
        return Some(LineResult::Continue(format!("{indent}{bullet} [ ] ")));
    }

    // 2. Bullet list: `- `, `* `, `+ ` (requires trailing space so `---` / `***` never match)
    if let Some((bullet, marker_len)) = parse_bullet_marker(rest) {
        if cursor_in_line < indent_len + marker_len {
            return None;
        }
        let body_before = &rest[marker_len..cursor_in_line - indent_len];
        if body_before.trim().is_empty() && after_cursor.trim().is_empty() {
            return Some(LineResult::Empty);
        }
        return Some(LineResult::Continue(format!("{indent}{bullet} ")));
    }

    // 3. Ordered list: 1..=9 ASCII digits + `.` or `)` + ` `
    if let Some((num, sep, marker_len)) = parse_ordered_marker(rest) {
        if cursor_in_line < indent_len + marker_len {
            return None;
        }
        let body_before = &rest[marker_len..cursor_in_line - indent_len];
        if body_before.trim().is_empty() && after_cursor.trim().is_empty() {
            return Some(LineResult::Empty);
        }
        let next = num.saturating_add(1);
        return Some(LineResult::Continue(format!("{indent}{next}{sep} ")));
    }

    None
}

fn leading_indent_len(line: &str) -> usize {
    let bytes = line.as_bytes();
    let mut i = 0;
    loop {
        while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'>' {
            i += 1;
            if i < bytes.len() && bytes[i] == b' ' {
                i += 1;
            }
            continue;
        }
        break;
    }
    i
}

fn parse_checkbox_marker(rest: &str) -> Option<(char, usize)> {
    let bytes = rest.as_bytes();
    if bytes.len() < 5 {
        return None;
    }
    let bullet = bytes[0];
    if !matches!(bullet, b'-' | b'*' | b'+') {
        return None;
    }
    if bytes[1] != b' ' || bytes[2] != b'[' {
        return None;
    }
    if !matches!(bytes[3], b' ' | b'x' | b'X') || bytes[4] != b']' {
        return None;
    }
    if bytes.len() == 5 {
        return Some((bullet as char, 5));
    }
    if bytes[5] == b' ' {
        return Some((bullet as char, 6));
    }
    None
}

fn parse_bullet_marker(rest: &str) -> Option<(char, usize)> {
    let bytes = rest.as_bytes();
    if bytes.len() >= 2 && matches!(bytes[0], b'-' | b'*' | b'+') && bytes[1] == b' ' {
        Some((bytes[0] as char, 2))
    } else {
        None
    }
}

fn parse_ordered_marker(rest: &str) -> Option<(u64, char, usize)> {
    let bytes = rest.as_bytes();
    let mut digits = 0usize;
    while digits < bytes.len() && bytes[digits].is_ascii_digit() {
        digits += 1;
        if digits > 9 {
            return None;
        }
    }
    if digits == 0 || bytes.len() < digits + 2 {
        return None;
    }
    let sep = bytes[digits];
    if !matches!(sep, b'.' | b')') || bytes[digits + 1] != b' ' {
        return None;
    }
    let num = rest[..digits].parse::<u64>().ok()?;
    Some((num, sep as char, digits + 2))
}

fn inside_frontmatter(source: &str, line_start: usize) -> bool {
    let mut lines = source.split_inclusive('\n');
    let Some(first) = lines.next() else {
        return false;
    };
    let first_trimmed = first
        .trim_end_matches(['\r', '\n'])
        .trim_end_matches([' ', '\t']);
    let fence = match first_trimmed {
        "---" => "---",
        "+++" => "+++",
        _ => return false,
    };
    let mut offset = first.len();
    if line_start < offset {
        return true;
    }
    for line in lines {
        let end = offset + line.len();
        let trimmed = line
            .trim_end_matches(['\r', '\n'])
            .trim_end_matches([' ', '\t']);
        if trimmed == fence {
            return line_start < end;
        }
        offset = end;
    }
    // Unclosed frontmatter still covers the remaining lines from start.
    true
}

fn inside_fenced_code(source: &str, target_line_start: usize) -> bool {
    let mut fence: Option<(u8, usize)> = None;
    let mut offset = 0usize;
    for line in source.split_inclusive('\n') {
        if offset >= target_line_start {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        update_code_fence(trimmed, &mut fence);
        offset += line.len();
    }
    fence.is_some()
}

fn update_code_fence(trimmed: &str, fence: &mut Option<(u8, usize)>) -> bool {
    let leading_spaces = trimmed.bytes().take_while(|&b| b == b' ').count();
    if leading_spaces > 3 {
        return false;
    }
    let content = &trimmed[leading_spaces..];
    if let Some(&(ch, len)) = fence.as_ref() {
        let run = content.bytes().take_while(|&b| b == ch).count();
        if run >= len && content[run..].trim().is_empty() {
            *fence = None;
            return true;
        }
    } else if let Some(&ch) = content
        .as_bytes()
        .first()
        .filter(|&&b| b == b'`' || b == b'~')
    {
        let run = content.bytes().take_while(|&b| b == ch).count();
        if run >= 3 && (ch == b'~' || !content[run..].contains('`')) {
            *fence = Some((ch, run));
            return true;
        }
    }
    false
}

/// A task list item with byte positions in the original UTF-8 source.
pub struct CheckboxItem<'a> {
    pub checked: bool,
    pub text: &'a str,
    pub text_start: usize,
    marker: usize,
}

/// Read bulleted task items outside fenced code, preserving source positions.
pub fn checkboxes(source: &str) -> impl Iterator<Item = CheckboxItem<'_>> {
    let mut fence = None;
    let mut offset = 0;
    source.split_inclusive('\n').filter_map(move |chunk| {
        let start = offset;
        offset += chunk.len();
        let line = chunk.trim_end_matches(['\r', '\n']);
        if update_code_fence(line, &mut fence) || fence.is_some() {
            return None;
        }
        let rest = line.trim_start_matches([' ', '\t']);
        let (_, prefix) = parse_checkbox_marker(rest)?;
        let bullet = start + line.len() - rest.len();
        Some(CheckboxItem {
            checked: rest.as_bytes()[3] != b' ',
            marker: bullet + 3,
            text_start: bullet + prefix,
            text: &rest[prefix..],
        })
    })
}

pub fn toggle_checkbox(source: &mut String, index: usize) -> bool {
    let Some(item) = checkboxes(source).nth(index) else {
        return false;
    };
    source.replace_range(
        item.marker..item.marker + 1,
        if item.checked { " " } else { "x" },
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_skips_code_and_preserves_utf8_and_crlf() {
        let mut text = "é\r\n~~~\r\n- [ ] skip\r\n~~~\r\n  * [X] 東京\r\n".to_owned();
        assert!(toggle_checkbox(&mut text, 0));
        assert!(text.ends_with("  * [ ] 東京\r\n"));
        assert!(!toggle_checkbox(&mut text, 1));
    }

    #[test]
    fn ordered_lists_increment_and_preserve_indent() {
        assert_eq!(
            list_enter_action("1. first", 8),
            Some(ListAction::Continue("\n2. ".into()))
        );
        assert_eq!(
            list_enter_action("9. ninth", 8),
            Some(ListAction::Continue("\n10. ".into()))
        );
        assert_eq!(
            list_enter_action("1) paren", 8),
            Some(ListAction::Continue("\n2) ".into()))
        );
        assert_eq!(
            list_enter_action("  2. nested", 11),
            Some(ListAction::Continue("\n  3. ".into()))
        );
        assert_eq!(
            list_enter_action("1. first\r\n2. second", 19),
            Some(ListAction::Continue("\r\n3. ".into()))
        );
    }

    #[test]
    fn bullet_and_blockquote_lists_continue() {
        assert_eq!(
            list_enter_action("- item", 6),
            Some(ListAction::Continue("\n- ".into()))
        );
        assert_eq!(
            list_enter_action("* star", 6),
            Some(ListAction::Continue("\n* ".into()))
        );
        assert_eq!(
            list_enter_action("+ plus", 6),
            Some(ListAction::Continue("\n+ ".into()))
        );
        assert_eq!(
            list_enter_action("> - quoted", 10),
            Some(ListAction::Continue("\n> - ".into()))
        );
    }

    #[test]
    fn checkbox_lists_always_continue_unchecked() {
        assert_eq!(
            list_enter_action("- [ ] todo", 10),
            Some(ListAction::Continue("\n- [ ] ".into()))
        );
        assert_eq!(
            list_enter_action("- [x] done", 10),
            Some(ListAction::Continue("\n- [ ] ".into()))
        );
        assert_eq!(
            list_enter_action("* [X] Done", 10),
            Some(ListAction::Continue("\n* [ ] ".into()))
        );
        assert_eq!(
            list_enter_action("  + [x] nested", 14),
            Some(ListAction::Continue("\n  + [ ] ".into()))
        );
    }

    #[test]
    fn empty_markers_clear_line_to_exit_list() {
        assert_eq!(
            list_enter_action("- ", 2),
            Some(ListAction::ClearLine(0..2))
        );
        assert_eq!(
            list_enter_action("  1. ", 5),
            Some(ListAction::ClearLine(0..5))
        );
        assert_eq!(
            list_enter_action("- [ ] ", 6),
            Some(ListAction::ClearLine(0..6))
        );
        assert_eq!(
            list_enter_action("- [x]", 5),
            Some(ListAction::ClearLine(0..5))
        );
        assert_eq!(
            list_enter_action("intro\n- [ ] ", 12),
            Some(ListAction::ClearLine(6..12))
        );
    }

    #[test]
    fn mid_line_split_continues_list() {
        assert_eq!(
            list_enter_action("- foobar", 5),
            Some(ListAction::Continue("\n- ".into()))
        );
        assert_eq!(
            list_enter_action("1. foobar", 6),
            Some(ListAction::Continue("\n2. ".into()))
        );
        assert_eq!(
            list_enter_action("- [x] foobar", 9),
            Some(ListAction::Continue("\n- [ ] ".into()))
        );
        // Cursor before the marker finishes does nothing.
        assert_eq!(list_enter_action("- item", 1), None);
        assert_eq!(list_enter_action("- [ ] item", 3), None);
    }

    #[test]
    fn guards_skip_frontmatter_code_fences_and_rules() {
        assert_eq!(list_enter_action("---\n- a\n---\n- b", 7), None);
        assert_eq!(
            list_enter_action("---\n- a\n---\n- b", 15),
            Some(ListAction::Continue("\n- ".into()))
        );
        assert_eq!(list_enter_action("+++\n- a\n+++\n- b", 7), None);
        assert_eq!(
            list_enter_action("+++\n- a\n+++\n- b", 15),
            Some(ListAction::Continue("\n- ".into()))
        );
        assert_eq!(list_enter_action("```\n- code\n```", 10), None);
        assert_eq!(list_enter_action("~~~\n1. code\n~~~", 11), None);
        assert_eq!(
            list_enter_action("```\n- code\n```\n- after", 22),
            Some(ListAction::Continue("\n- ".into()))
        );
        assert_eq!(list_enter_action("---", 3), None);
        assert_eq!(list_enter_action("***", 3), None);
        assert_eq!(list_enter_action("-no-space", 9), None);
    }

    #[test]
    fn after_newline_matches_enter_semantics() {
        assert_eq!(
            list_after_newline("1. item\n", 7, 8),
            Some(ListAction::Continue("2. ".into()))
        );
        assert_eq!(
            list_after_newline("- [x] done\r\n", 10, 12),
            Some(ListAction::Continue("- [ ] ".into()))
        );
        assert_eq!(
            list_after_newline("intro\n- \n", 8, 9),
            Some(ListAction::ClearLine(6..9))
        );
        // Mid-line split with trailing text does not clear the marker.
        assert_eq!(
            list_after_newline("- \nbar", 2, 3),
            Some(ListAction::Continue("- ".into()))
        );
        // Ignored inside code fences and frontmatter.
        assert_eq!(list_after_newline("```\n- a\n", 7, 8), None);
        assert_eq!(list_after_newline("---\n- a\n", 7, 8), None);
    }
}
