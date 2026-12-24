use std::{ops::Range, rc::Rc};

use gpui::{
    App, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, FontStyle, FontWeight,
    HighlightStyle, Hsla, IntoElement, Pixels, Point, Render, SharedString, StrikethroughStyle,
    Subscription, Window, div, prelude::*, px,
};
use gpui_base::input::{
    Input, InputBaseState, InputEditsEvent, InputEditorStyle, InputEvent as BaseInputEvent,
    InputHitArea, InputMode, InputState, TextDecoration, Textarea, TextareaMode, TextareaState,
};

pub use gpui_base::input::{Copy, Cut, Paste, Redo, Undo};

use crate::theme::ActiveTheme;

/// Events emitted by [`TextInput`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputEvent {
    Changed,
    Submit,
    Focus,
    Blur,
}

/// A syntax highlight span returned by a custom highlighter callback.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Highlight {
    pub color: Hsla,
    pub background: Option<Hsla>,
    pub weight: Option<FontWeight>,
    pub italic: bool,
    pub strike: bool,
}

impl Highlight {
    pub fn new(color: Hsla) -> Self {
        Self {
            color,
            background: None,
            weight: None,
            italic: false,
            strike: false,
        }
    }

    fn to_gpui(self) -> HighlightStyle {
        HighlightStyle {
            color: Some(self.color),
            background_color: self.background,
            font_weight: self.weight,
            font_style: self.italic.then_some(FontStyle::Italic),
            strikethrough: self.strike.then(|| StrikethroughStyle {
                thickness: px(1.0),
                color: Some(self.color),
            }),
            ..Default::default()
        }
    }
}

type Highlighter = Rc<dyn Fn(&str, &App) -> Vec<(Range<usize>, Highlight)>>;

enum PendingOp {
    SetText {
        text: SharedString,
        selection: Option<Range<usize>>,
    },
    Insert {
        range: Range<usize>,
        text: String,
    },
}

enum Inner {
    Single(Entity<InputState>),
    Multi(Entity<TextareaState>),
}

impl Inner {
    fn selected_range(&self, cx: &App) -> Range<usize> {
        match self {
            Self::Single(s) => s.read(cx).selected_range(),
            Self::Multi(s) => s.read(cx).selected_range(),
        }
    }

    fn cursor(&self, cx: &App) -> usize {
        match self {
            Self::Single(s) => s.read(cx).cursor(),
            Self::Multi(s) => s.read(cx).cursor(),
        }
    }

    fn is_composing(&self, cx: &App) -> bool {
        match self {
            Self::Single(s) => s.read(cx).is_composing(),
            Self::Multi(s) => s.read(cx).is_composing(),
        }
    }

    fn text_string(&self, cx: &App) -> String {
        match self {
            Self::Single(s) => s.read(cx).text().to_string(),
            Self::Multi(s) => s.read(cx).text().to_string(),
        }
    }

    fn set_selections(&self, range: Range<usize>, cx: &mut App) {
        match self {
            Self::Single(s) => s.update(cx, |state, cx| {
                state.set_selections(vec![(range, false)], cx);
            }),
            Self::Multi(s) => s.update(cx, |state, cx| {
                state.set_selections(vec![(range, false)], cx);
            }),
        }
    }

    fn set_value(&self, text: SharedString, window: &mut Window, cx: &mut App) {
        match self {
            Self::Single(s) => s.update(cx, |state, cx| state.set_value(text, window, cx)),
            Self::Multi(s) => s.update(cx, |state, cx| state.set_value(text, window, cx)),
        }
    }

    fn replace(&self, text: SharedString, window: &mut Window, cx: &mut App) {
        match self {
            Self::Single(s) => s.update(cx, |state, cx| state.replace(text, window, cx)),
            Self::Multi(s) => s.update(cx, |state, cx| state.replace(text, window, cx)),
        }
    }

    fn set_placeholder(&self, text: SharedString, window: &mut Window, cx: &mut App) {
        match self {
            Self::Single(s) => s.update(cx, |state, cx| state.set_placeholder(text, window, cx)),
            Self::Multi(s) => s.update(cx, |state, cx| state.set_placeholder(text, window, cx)),
        }
    }

    fn set_accessibility_label(&self, label: SharedString, cx: &mut App) {
        let _ = label;
        let _ = cx;
    }

    fn set_editor_style(&self, style: InputEditorStyle, cx: &mut App) {
        match self {
            Self::Single(s) => s.update(cx, |state, _| state.set_editor_style(style)),
            Self::Multi(s) => s.update(cx, |state, _| state.set_editor_style(style)),
        }
    }

    fn caret_bounds(&self, cx: &App) -> Option<Bounds<Pixels>> {
        match self {
            Self::Single(s) => s
                .read(cx)
                .prepaint_caret_geometry()
                .map(|g| g.cursor_bounds()),
            Self::Multi(s) => s
                .read(cx)
                .prepaint_caret_geometry()
                .map(|g| g.cursor_bounds()),
        }
    }

    fn bounds_for(&self, offset: usize, cx: &App) -> Option<Bounds<Pixels>> {
        match self {
            Self::Single(s) => s.read(cx).range_to_bounds(&(offset..offset)),
            Self::Multi(s) => s.read(cx).range_to_bounds(&(offset..offset)),
        }
    }

    fn bounds(&self, cx: &App) -> Option<Bounds<Pixels>> {
        let bounds = match self {
            Self::Single(s) => s.read(cx).input_bounds(),
            Self::Multi(s) => s.read(cx).input_bounds(),
        };
        (bounds.size.width > Pixels::ZERO || bounds.size.height > Pixels::ZERO).then_some(bounds)
    }

    fn bounds_for_range(&self, text: &str, range: Range<usize>, cx: &App) -> Vec<Bounds<Pixels>> {
        let len = text.len();
        let start = text.floor_char_boundary(range.start.min(len));
        let end = text.floor_char_boundary(range.end.min(len));
        if start >= end {
            return Vec::new();
        }
        let offset_bounds = |offset: usize| match self {
            Self::Single(s) => s.read(cx).range_to_bounds(&(offset..offset)),
            Self::Multi(s) => s.read(cx).range_to_bounds(&(offset..offset)),
        };
        let Some(mut start_b) = offset_bounds(start) else {
            return Vec::new();
        };
        let Some(end_b) = offset_bounds(end) else {
            return vec![start_b];
        };
        if (start_b.top() - end_b.top()).abs() <= px(1.0) {
            let left = start_b.left().min(end_b.left());
            let right = start_b.right().max(end_b.right());
            return vec![Bounds::new(
                gpui::point(left, start_b.top()),
                gpui::size((right - left).max(px(0.0)), start_b.size.height),
            )];
        }
        let mut out = Vec::new();
        let input_right = self.bounds(cx).map(|ib| ib.right());
        let mut line_start = start;
        while line_start < end {
            if (end_b.top() - start_b.top()).abs() <= px(1.0) {
                let left = start_b.left().min(end_b.left());
                let right = start_b.right().max(end_b.right());
                out.push(Bounds::new(
                    gpui::point(left, start_b.top()),
                    gpui::size((right - left).max(px(0.0)), start_b.size.height),
                ));
                break;
            }
            let mut lo = line_start;
            let mut hi = end;
            while lo < hi {
                let mut mid = text.floor_char_boundary(lo + (hi - lo) / 2);
                if mid <= lo {
                    mid = text.ceil_char_boundary(lo + 1);
                }
                if mid >= hi {
                    break;
                }
                match offset_bounds(mid) {
                    Some(mid_b) if mid_b.top() > start_b.top() + px(1.0) => hi = mid,
                    Some(_) => lo = mid,
                    None => break,
                }
            }
            let line_end_b = offset_bounds(lo).unwrap_or(start_b);
            let right = if text[lo..hi].starts_with(['\n', '\r']) {
                line_end_b.left()
            } else {
                input_right.unwrap_or(line_end_b.left()).max(line_end_b.left())
            };
            out.push(Bounds::new(
                gpui::point(start_b.left(), start_b.top()),
                gpui::size((right - start_b.left()).max(px(0.0)), start_b.size.height),
            ));
            if hi <= line_start || hi >= end {
                break;
            }
            let Some(next_b) = offset_bounds(hi) else {
                break;
            };
            line_start = hi;
            start_b = next_b;
        }
        out
    }

    fn offset_for_point(&self, pos: Point<Pixels>, cx: &App) -> usize {
        let hit = match self {
            Self::Single(s) => s.read(cx).hit_test(pos),
            Self::Multi(s) => s.read(cx).hit_test(pos),
        };
        match hit.map(|h| h.area) {
            Some(InputHitArea::Text { offset, .. }) => offset,
            _ => 0,
        }
    }

    fn apply_decorations(&self, decorations: Vec<TextDecoration>, cx: &mut App) {
        if let Self::Multi(s) = self {
            s.update(cx, |state, cx| state.set_decorations(decorations, cx));
        }
    }

    fn set_disabled(&self, disabled: bool, cx: &mut App) {
        match self {
            Self::Single(s) => s.update(cx, |state, cx| state.set_disabled(disabled, cx)),
            Self::Multi(s) => s.update(cx, |state, cx| state.set_disabled(disabled, cx)),
        }
    }

    fn begin_undo_group(&self, cx: &mut App) {
        match self {
            Self::Single(s) => s.update(cx, |state, _| state.begin_undo_group()),
            Self::Multi(s) => s.update(cx, |state, _| state.begin_undo_group()),
        }
    }

    fn end_undo_group(&self, cx: &mut App) {
        match self {
            Self::Single(s) => s.update(cx, |state, _| state.end_undo_group()),
            Self::Multi(s) => s.update(cx, |state, _| state.end_undo_group()),
        }
    }
}

/// Stwdiu text input wrapper backed by `gpui_base::input` (`InputState` / `TextareaState`).
///
/// Mirrors the minimal ergonomic API used across Stwdiu (`text()`, `selection()`, `cursor()`,
/// `edits()`, `edited_from()`, `caret_bounds()`, `bounds_for()`, `offset_for_point()`) while
/// delegating rope storage, undo/redo, IME, clipboard, selection, touch handles, and AccessKit
/// semantics to `gpui-base`.
pub struct TextInput {
    inner: Inner,
    focus: FocusHandle,
    cached_text: String,
    last_emitted_text: String,
    cached_selection: Range<usize>,
    cached_cursor: usize,
    cached_composing: bool,
    edited_from: Range<usize>,
    edits: u64,
    highlighter: Option<Highlighter>,
    label: Option<SharedString>,
    placeholder: SharedString,
    disabled: bool,
    pending_ops: Vec<PendingOp>,
    suppress_edits: usize,
    suppress_change: usize,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<InputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TextInput {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = cx.new(|cx| InputState::new(window, cx));
        let focus = state.read(cx).focus_handle(cx);
        let mut this = Self {
            inner: Inner::Single(state),
            focus,
            cached_text: String::new(),
            last_emitted_text: String::new(),
            cached_selection: 0..0,
            cached_cursor: 0,
            cached_composing: false,
            edited_from: 0..0,
            edits: 0,
            highlighter: None,
            label: None,
            placeholder: SharedString::default(),
            disabled: false,
            pending_ops: Vec::new(),
            suppress_edits: 0,
            suppress_change: 0,
            _subscriptions: Vec::new(),
        };
        this.attach_subscriptions(window, cx);
        this
    }

    pub fn multi_line(
        mut self,
        min_rows: usize,
        max_rows: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = self.placeholder.clone();
        let text = self.cached_text.clone();
        let disabled = self.disabled;
        let state = cx.new(|cx| {
            let mut s = TextareaState::new(window, cx)
                .auto_grow(min_rows, max_rows)
                .soft_wrap(true)
                .placeholder(placeholder);
            if !text.is_empty() {
                s.set_value(text, window, cx);
            }
            if disabled {
                s.set_disabled(true, cx);
            }
            s
        });
        self.focus = state.read(cx).focus_handle(cx);
        self.inner = Inner::Multi(state);
        self._subscriptions.clear();
        self.attach_subscriptions(window, cx);
        self.rehighlight(cx);
        self
    }

    fn attach_subscriptions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.inner {
            Inner::Single(state) => {
                let s1 = cx.subscribe_in(state, window, |this, state, event, window, cx| {
                    this.handle_base_event::<InputMode>(state, event, window, cx)
                });
                let s2 = cx.subscribe(state, |this, state, event, cx| {
                    this.handle_edits_event::<InputMode>(state, event, cx)
                });
                let s3 = cx.observe(state, |this, state, cx| {
                    this.sync_state_snapshot::<InputMode>(state, cx)
                });
                self._subscriptions.extend([s1, s2, s3]);
            }
            Inner::Multi(state) => {
                let s1 = cx.subscribe_in(state, window, |this, state, event, window, cx| {
                    this.handle_base_event::<TextareaMode>(state, event, window, cx)
                });
                let s2 = cx.subscribe(state, |this, state, event, cx| {
                    this.handle_edits_event::<TextareaMode>(state, event, cx)
                });
                let s3 = cx.observe(state, |this, state, cx| {
                    this.sync_state_snapshot::<TextareaMode>(state, cx)
                });
                self._subscriptions.extend([s1, s2, s3]);
            }
        }
    }

    fn sync_state_snapshot<M: gpui_base::input::InputModeKind>(
        &mut self,
        _state: Entity<InputBaseState<M>>,
        cx: &mut Context<Self>,
    ) {
        let selection = self.inner.selected_range(cx);
        let cursor = self.inner.cursor(cx);
        let composing = self.inner.is_composing(cx);
        if self.cached_selection != selection
            || self.cached_cursor != cursor
            || self.cached_composing != composing
        {
            self.cached_selection = selection;
            self.cached_cursor = cursor;
            self.cached_composing = composing;
            cx.notify();
        }
    }

    fn handle_edits_event<M: gpui_base::input::InputModeKind>(
        &mut self,
        _state: Entity<InputBaseState<M>>,
        event: &InputEditsEvent,
        cx: &mut Context<Self>,
    ) {
        if self.suppress_edits > 0 {
            self.suppress_edits -= 1;
            return;
        }
        let next = self.inner.text_string(cx);
        if next == self.cached_text && !self.inner.is_composing(cx) && !self.cached_composing {
            return;
        }
        if let Some((edit, _)) = event.edits().first() {
            self.edited_from = edit.start_byte..edit.old_end_byte;
        }
        self.edits = self.edits.saturating_add(1);
        self.cached_text = next;
        self.cached_selection = self.inner.selected_range(cx);
        self.cached_cursor = self.inner.cursor(cx);
        self.cached_composing = self.inner.is_composing(cx);
        cx.notify();
    }

    fn handle_base_event<M: gpui_base::input::InputModeKind>(
        &mut self,
        _state: &Entity<InputBaseState<M>>,
        event: &BaseInputEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cached_selection = self.inner.selected_range(cx);
        self.cached_cursor = self.inner.cursor(cx);
        self.cached_composing = self.inner.is_composing(cx);
        match event {
            BaseInputEvent::Change => {
                if self.suppress_change > 0 {
                    self.suppress_change -= 1;
                    return;
                }
                let next = self.inner.text_string(cx);
                if next == self.last_emitted_text {
                    return;
                }
                self.last_emitted_text = next.clone();
                self.cached_text = next;
                self.rehighlight(cx);
                cx.emit(InputEvent::Changed);
                cx.notify();
            }
            BaseInputEvent::PressEnter { .. } => {
                if matches!(self.inner, Inner::Single(_)) {
                    cx.emit(InputEvent::Submit);
                }
            }
            BaseInputEvent::Focus => {
                cx.emit(InputEvent::Focus);
                cx.notify();
            }
            BaseInputEvent::Blur => {
                cx.emit(InputEvent::Blur);
                cx.notify();
            }
        }
    }

    pub fn placeholder(
        mut self,
        placeholder: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = placeholder.into();
        self.placeholder = placeholder.clone();
        self.inner.set_placeholder(placeholder, window, cx);
        self
    }

    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placeholder = placeholder.into();
        self.placeholder = placeholder.clone();
        self.inner.set_placeholder(placeholder, window, cx);
    }

    pub fn label(mut self, label: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        let label = label.into();
        self.inner.set_accessibility_label(label.clone(), cx);
        self.label = Some(label);
        self
    }

    pub fn disabled(mut self, disabled: bool, cx: &mut Context<Self>) -> Self {
        self.disabled = disabled;
        self.inner.set_disabled(disabled, cx);
        self
    }

    pub fn highlighter(
        mut self,
        highlighter: impl Fn(&str, &App) -> Vec<(Range<usize>, Highlight)> + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        self.highlighter = Some(Rc::new(highlighter));
        self.rehighlight(cx);
        self
    }

    fn rehighlight(&self, cx: &mut App) {
        let Some(highlighter) = &self.highlighter else {
            return;
        };
        let decorations: Vec<TextDecoration> = highlighter(&self.cached_text, cx)
            .into_iter()
            .filter(|(range, _)| {
                range.start < range.end && range.end <= self.cached_text.len()
            })
            .map(|(range, style)| TextDecoration::new(range, style.to_gpui()))
            .collect();
        self.inner.apply_decorations(decorations, cx);
    }

    pub fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn text(&self) -> &str {
        &self.cached_text
    }

    pub fn is_empty(&self) -> bool {
        self.cached_text.is_empty()
    }

    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    pub fn is_multi_line(&self) -> bool {
        matches!(self.inner, Inner::Multi(_))
    }

    pub fn selection(&self) -> Range<usize> {
        self.cached_selection.clone()
    }

    pub fn cursor(&self) -> usize {
        self.cached_cursor
    }

    pub fn edits(&self) -> (u64, bool) {
        (self.edits, self.cached_composing)
    }

    pub fn edited_from(&self) -> Range<usize> {
        self.edited_from.clone()
    }

    pub fn set_text(
        &mut self,
        text: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pending_ops.clear();
        let text = text.into();
        let len = text.len();
        self.cached_text = text.to_string();
        self.last_emitted_text = self.cached_text.clone();
        self.edited_from = 0..0;
        self.inner.set_value(text, window, cx);
        self.inner.set_selections(len..len, cx);
        self.cached_selection = self.inner.selected_range(cx);
        self.cached_cursor = self.inner.cursor(cx);
        self.cached_composing = self.inner.is_composing(cx);
        self.rehighlight(cx);
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    /// Queues a full text replacement to be applied on the next render when no `&mut Window`
    /// is available, while immediately updating cached text, selection, and highlights.
    pub fn set_text_deferred(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text = text.into();
        let len = text.len();
        self.pending_ops.clear();
        self.pending_ops.push(PendingOp::SetText {
            text: text.clone(),
            selection: None,
        });
        self.cached_text = text.to_string();
        self.last_emitted_text = self.cached_text.clone();
        self.cached_selection = len..len;
        self.cached_cursor = len;
        self.edited_from = 0..0;
        self.rehighlight(cx);
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    pub fn insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.flush_pending(window, cx);
        let prev = self.cached_selection.clone();
        self.edited_from = prev;
        self.edits = self.edits.saturating_add(1);
        let text: SharedString = text.to_owned().into();
        self.suppress_edits = self.suppress_edits.saturating_add(1);
        self.suppress_change = self.suppress_change.saturating_add(1);
        self.inner.replace(text, window, cx);
        self.cached_text = self.inner.text_string(cx);
        self.last_emitted_text = self.cached_text.clone();
        self.cached_selection = self.inner.selected_range(cx);
        self.cached_cursor = self.inner.cursor(cx);
        self.cached_composing = self.inner.is_composing(cx);
        self.rehighlight(cx);
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    /// Queues an insertion over the current selection to be applied on the next render when
    /// no `&mut Window` is available, while immediately updating cached state and highlights.
    pub fn insert_deferred(&mut self, text: &str, cx: &mut Context<Self>) {
        let len = self.cached_text.len();
        let start = self
            .cached_text
            .floor_char_boundary(self.cached_selection.start.min(len));
        let end = self
            .cached_text
            .floor_char_boundary(self.cached_selection.end.min(len));
        let prev = start.min(end)..start.max(end);
        self.pending_ops.push(PendingOp::Insert {
            range: prev.clone(),
            text: text.to_owned(),
        });
        self.edited_from = prev.clone();
        self.edits = self.edits.saturating_add(1);
        self.cached_text.replace_range(prev.clone(), text);
        self.last_emitted_text = self.cached_text.clone();
        let caret = prev.start + text.len();
        self.cached_selection = caret..caret;
        self.cached_cursor = caret;
        self.rehighlight(cx);
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    fn flush_pending(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending_ops.is_empty() {
            return;
        }
        let ops = std::mem::take(&mut self.pending_ops);
        for op in ops {
            match op {
                PendingOp::SetText { text, selection } => {
                    let len = text.len();
                    let target = selection.unwrap_or(len..len);
                    self.inner.set_value(text, window, cx);
                    self.inner.set_selections(target, cx);
                }
                PendingOp::Insert { range, text } => {
                    self.inner.set_selections(range, cx);
                    self.suppress_edits = self.suppress_edits.saturating_add(1);
                    self.suppress_change = self.suppress_change.saturating_add(1);
                    self.inner.replace(text.into(), window, cx);
                }
            }
        }
        self.cached_text = self.inner.text_string(cx);
        self.last_emitted_text = self.cached_text.clone();
        self.cached_selection = self.inner.selected_range(cx);
        self.cached_cursor = self.inner.cursor(cx);
        self.cached_composing = self.inner.is_composing(cx);
        self.rehighlight(cx);
    }

    pub fn select(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        let len = self.cached_text.len();
        let start = self.cached_text.floor_char_boundary(range.start.min(len));
        let end = self.cached_text.floor_char_boundary(range.end.min(len));
        let clamped = start.min(end)..start.max(end);
        self.cached_selection = clamped.clone();
        self.cached_cursor = clamped.end;
        if let Some(PendingOp::SetText { selection, .. }) = self.pending_ops.last_mut() {
            *selection = Some(clamped);
        } else if self.pending_ops.is_empty() {
            self.inner.set_selections(clamped, cx);
        }
        cx.notify();
    }

    pub fn begin_undo_group(&mut self, cx: &mut Context<Self>) {
        self.inner.begin_undo_group(cx);
    }

    pub fn end_undo_group(&mut self, cx: &mut Context<Self>) {
        self.inner.end_undo_group(cx);
    }

    pub fn caret_bounds(&self, cx: &App) -> Option<Bounds<Pixels>> {
        self.inner.caret_bounds(cx)
    }

    pub fn bounds(&self, cx: &App) -> Option<Bounds<Pixels>> {
        self.inner.bounds(cx)
    }

    pub fn bounds_for(&self, offset: usize, cx: &App) -> Option<Bounds<Pixels>> {
        self.inner.bounds_for(offset, cx)
    }

    pub fn bounds_for_range(&self, range: Range<usize>, cx: &App) -> Vec<Bounds<Pixels>> {
        self.inner.bounds_for_range(&self.cached_text, range, cx)
    }

    pub fn offset_for_point(&self, pos: Point<Pixels>, cx: &App) -> usize {
        self.inner.offset_for_point(pos, cx)
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.flush_pending(window, cx);
        let theme = cx.theme();
        let colors = &theme.colors;
        let style = InputEditorStyle {
            foreground: colors.fg,
            muted_foreground: colors.fg_muted,
            background: gpui::transparent_black(),
            border: gpui::transparent_black(),
            selection: colors.text_selection,
            caret: colors.focus,
            diagnostics: Default::default(),
            highlight_styles: std::sync::Arc::new(NoStyles),
            editor_invisible: None,
            editor_active_line: None,
            editor_gutter_background: None,
            fold_icon_renderer: None,
        };
        self.inner.set_editor_style(style, cx);

        let body = match &self.inner {
            Inner::Single(state) => Input::new(state).into_any_element(),
            Inner::Multi(state) => Textarea::new(state).into_any_element(),
        };
        let container = div().w_full().min_w_0().child(body);
        if let Some(label) = &self.label {
            return div()
                .id(("text-input", cx.entity_id()))
                .w_full()
                .min_w_0()
                .aria_label(label.clone())
                .child(container)
                .into_any_element();
        }
        container.into_any_element()
    }
}

struct NoStyles;

impl gpui_base::input::HighlightStyleResolver for NoStyles {
    fn style(&self, _: &str) -> Option<HighlightStyle> {
        None
    }
}

