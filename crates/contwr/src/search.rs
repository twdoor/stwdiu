use std::cmp::Reverse;

use gpui::{FocusHandle, ScrollHandle};

use crate::primitives::fuzzy;

/// Command panels and searchable pickers share keyboard navigation and scrolling.
pub struct SearchPanel {
    pub focus: FocusHandle,
    pub selected: usize,
    pub has_selection: bool,
    pub scroll: ScrollHandle,
}

impl SearchPanel {
    pub fn new(focus: FocusHandle) -> Self {
        Self {
            focus,
            selected: 0,
            has_selection: false,
            scroll: ScrollHandle::new(),
        }
    }

    pub fn reset(&mut self) {
        self.selected = 0;
        self.scroll.set_offset(Default::default());
    }

    pub fn step(&mut self, count: usize, up: bool) {
        if count > 0 {
            let at = self.selected.min(count - 1);
            let step = if up { count - 1 } else { 1 };
            self.selected = (at + step) % count;
            self.scroll.scroll_to_item(self.selected);
        }
    }
}

/// Ranks a match of `text` against an already trimmed and lowercased `query`.
pub fn match_rank(text: &str, query: &str) -> Option<(u8, Reverse<i32>)> {
    if query.is_empty() {
        return Some((0, Reverse(0)));
    }
    let folded = text.to_lowercase();
    if folded == query {
        Some((0, Reverse(0)))
    } else if folded.starts_with(query) {
        Some((1, Reverse(0)))
    } else if folded.contains(query) {
        Some((2, Reverse(0)))
    } else {
        fuzzy(query, text).map(|fit| (3, Reverse(fit.score)))
    }
}
