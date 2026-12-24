use stwdiu_ui::theme::corner_radius;
use stwdiu_ui::overlays::Tooltip;
use std::{collections::HashSet, rc::Rc};

use stwdiu_ui::controls::{InputEvent, TextInput};
use stwdiu_ui::icons::{Icon, IconName};
use stwdiu_ui::theme::{ActiveTheme, Elevation, HUE_NAMES, IconSize, Palette};
use gpui::{
    AnyElement, App, Bounds, CursorStyle, DispatchPhase, ElementId, Entity, FocusHandle, Hsla,
    IntoElement, KeyDownEvent, KeyUpEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, PathBuilder, Pixels, Point, RenderOnce, ScrollDelta, SharedString,
    Styled, Subscription, TouchDragEvent, TouchPhase, Window, canvas, div, fill, point, prelude::*,
    px, size,
};

use super::{
    plugin_links::{LinkMode, PluginLinks},
};
use crate::{
    plugins::ui::{WhiteboardBoardSpec, WhiteboardLinkSpec, WhiteboardShapeSpec},
};

const MIN_ZOOM: f32 = 0.15;
const MAX_ZOOM: f32 = 4.0;
const MAX_HISTORY: usize = 64;
const SNAP_PX: f32 = 6.0;
const HIT_PX: f32 = 7.0;
const MIN_SHAPE: f32 = 12.0;

type OnBoardChange = Rc<dyn Fn(WhiteboardBoardSpec, &mut Window, &mut App)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tool {
    Select,
    Hand,
    Note,
    Rect,
    Diamond,
    Ellipse,
    Arrow,
    Line,
    Draw,
    Text,
    Eraser,
}

impl Tool {
    fn id(self) -> &'static str {
        match self {
            Self::Select => "select",
            Self::Hand => "hand",
            Self::Note => "note",
            Self::Rect => "rect",
            Self::Diamond => "diamond",
            Self::Ellipse => "ellipse",
            Self::Arrow => "arrow",
            Self::Line => "line",
            Self::Draw => "draw",
            Self::Text => "text",
            Self::Eraser => "eraser",
        }
    }

    fn tip(self) -> &'static str {
        match self {
            Self::Select => "Select (V)",
            Self::Hand => "Pan (H · hold Space)",
            Self::Note => "Sticky note (N)",
            Self::Rect => "Rectangle (R)",
            Self::Diamond => "Diamond (D)",
            Self::Ellipse => "Ellipse (O)",
            Self::Arrow => "Arrow / Connect shapes (A)",
            Self::Line => "Line (L)",
            Self::Draw => "Draw freehand (P)",
            Self::Text => "Text (T)",
            Self::Eraser => "Eraser (E)",
        }
    }

    fn is_drawing(self) -> bool {
        matches!(
            self,
            Self::Note
                | Self::Rect
                | Self::Diamond
                | Self::Ellipse
                | Self::Arrow
                | Self::Line
                | Self::Draw
                | Self::Text
        )
    }

    fn auto_returns(self) -> bool {
        matches!(
            self,
            Self::Note
                | Self::Rect
                | Self::Diamond
                | Self::Ellipse
                | Self::Arrow
                | Self::Line
                | Self::Text
        )
    }

    fn shows_stroke_width(self) -> bool {
        matches!(
            self,
            Self::Rect | Self::Diamond | Self::Ellipse | Self::Arrow | Self::Line | Self::Draw
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct RectF {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl RectF {
    fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    fn from_points(a: (f32, f32), b: (f32, f32)) -> Self {
        Self {
            x: a.0.min(b.0),
            y: a.1.min(b.1),
            w: (b.0 - a.0).abs(),
            h: (b.1 - a.1).abs(),
        }
    }

    fn right(&self) -> f32 {
        self.x + self.w
    }

    fn bottom(&self) -> f32 {
        self.y + self.h
    }

    fn center(&self) -> (f32, f32) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }

    fn pad(&self, by: f32) -> Self {
        Self {
            x: self.x - by,
            y: self.y - by,
            w: self.w + by * 2.0,
            h: self.h + by * 2.0,
        }
    }

    fn contains(&self, p: (f32, f32)) -> bool {
        p.0 >= self.x && p.0 <= self.right() && p.1 >= self.y && p.1 <= self.bottom()
    }

    fn intersects(&self, other: &Self) -> bool {
        self.x <= other.right()
            && self.right() >= other.x
            && self.y <= other.bottom()
            && self.bottom() >= other.y
    }

    fn union(&self, other: &Self) -> Self {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let r = self.right().max(other.right());
        let b = self.bottom().max(other.bottom());
        Self::new(x, y, r - x, b - y)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Viewport {
    x: f32,
    y: f32,
    zoom: f32,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            zoom: 1.0,
        }
    }
}

impl Viewport {
    fn to_view(&self, p: (f32, f32)) -> (f32, f32) {
        ((p.0 - self.x) * self.zoom, (p.1 - self.y) * self.zoom)
    }

    fn to_canvas(&self, p: (f32, f32)) -> (f32, f32) {
        (p.0 / self.zoom + self.x, p.1 / self.zoom + self.y)
    }

    fn rect_to_view(&self, r: &RectF) -> RectF {
        let (x, y) = self.to_view((r.x, r.y));
        RectF::new(x, y, r.w * self.zoom, r.h * self.zoom)
    }

    fn panned(&self, delta_view: (f32, f32)) -> Self {
        Self {
            x: self.x - delta_view.0 / self.zoom,
            y: self.y - delta_view.1 / self.zoom,
            zoom: self.zoom,
        }
    }

    fn zoomed_about(&self, factor: f32, view_pt: (f32, f32)) -> Self {
        let next = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let canvas_pt = self.to_canvas(view_pt);
        Self {
            x: canvas_pt.0 - view_pt.0 / next,
            y: canvas_pt.1 - view_pt.1 / next,
            zoom: next,
        }
    }

    fn fitting(content: RectF, view_size: (f32, f32), pad: f32) -> Self {
        let avail_w = (view_size.0 - pad * 2.0).max(80.0);
        let avail_h = (view_size.1 - pad * 2.0).max(80.0);
        let w = content.w.max(40.0);
        let h = content.h.max(40.0);
        let zoom = (avail_w / w).min(avail_h / h).clamp(MIN_ZOOM, 1.0);
        let (cx, cy) = content.center();
        Self {
            x: cx - view_size.0 / (2.0 * zoom),
            y: cy - view_size.1 / (2.0 * zoom),
            zoom,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Handle {
    Nw,
    N,
    Ne,
    E,
    Se,
    S,
    Sw,
    W,
}

impl Handle {
    const ALL: [Self; 8] = [
        Self::Nw,
        Self::N,
        Self::Ne,
        Self::E,
        Self::Se,
        Self::S,
        Self::Sw,
        Self::W,
    ];

    fn anchor(self) -> (f32, f32) {
        match self {
            Self::Nw => (0.0, 0.0),
            Self::N => (0.5, 0.0),
            Self::Ne => (1.0, 0.0),
            Self::E => (1.0, 0.5),
            Self::Se => (1.0, 1.0),
            Self::S => (0.5, 1.0),
            Self::Sw => (0.0, 1.0),
            Self::W => (0.0, 0.5),
        }
    }

    fn cursor(self) -> CursorStyle {
        match self {
            Self::Nw | Self::Se => CursorStyle::ResizeUpLeftDownRight,
            Self::Ne | Self::Sw => CursorStyle::ResizeUpRightDownLeft,
            Self::N | Self::S => CursorStyle::ResizeUpDown,
            Self::E | Self::W => CursorStyle::ResizeLeftRight,
        }
    }

    fn resize(self, orig: RectF, dx: f32, dy: f32, lock_aspect: bool) -> RectF {
        let (sx, sy) = self.anchor();
        let mut left = orig.x;
        let mut top = orig.y;
        let mut right = orig.right();
        let mut bottom = orig.bottom();
        if sx == 0.0 {
            left = (left + dx).min(right - MIN_SHAPE);
        } else if sx == 1.0 {
            right = (right + dx).max(left + MIN_SHAPE);
        }
        if sy == 0.0 {
            top = (top + dy).min(bottom - MIN_SHAPE);
        } else if sy == 1.0 {
            bottom = (bottom + dy).max(top + MIN_SHAPE);
        }
        let mut next = RectF::new(left, top, right - left, bottom - top);
        if lock_aspect && sx != 0.5 && sy != 0.5 {
            let ratio = orig.w / orig.h.max(MIN_SHAPE);
            let h = (next.w / ratio).max(MIN_SHAPE);
            if sy == 0.0 {
                next.y = next.bottom() - h;
            }
            next.h = h;
        }
        next
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Endpoint {
    Start,
    End,
}

#[derive(Clone, Debug)]
enum Guide {
    Vertical(f32),
    Horizontal(f32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum EditTarget {
    Shape(String),
    Link(String),
}

struct InlineEdit {
    target: EditTarget,
    input: Entity<TextInput>,
    multiline: bool,
    discard_if_empty: bool,
    pre_create: Option<WhiteboardBoardSpec>,
    _subs: Vec<Subscription>,
}

#[derive(Clone, Debug, Default)]
enum Gesture {
    #[default]
    Idle,
    Panning {
        button: MouseButton,
        start_screen: Point<Pixels>,
        start_view: Viewport,
    },
    Marquee {
        from: (f32, f32),
        to: (f32, f32),
        base: Vec<String>,
    },
    Moving {
        from: (f32, f32),
        to: (f32, f32),
        snapshots: Vec<(String, f32, f32)>,
        alt: bool,
        moved: bool,
    },
    Resizing {
        key: String,
        handle: Handle,
        orig: RectF,
        from: (f32, f32),
        to: (f32, f32),
        shift: bool,
    },
    ReEndpoint {
        key: String,
        end: Endpoint,
        orig_start: (f32, f32),
        orig_end: (f32, f32),
        to: (f32, f32),
        shift: bool,
    },
    DrawingShape {
        tool: Tool,
        from: (f32, f32),
        to: (f32, f32),
        shift: bool,
    },
    DrawingArrow {
        from_shape: Option<String>,
        from: (f32, f32),
        to: (f32, f32),
        hover_shape: Option<String>,
        shift: bool,
    },
    DrawingStroke {
        points: Vec<(f32, f32)>,
    },
    Erasing {
        last: (f32, f32),
        shapes: HashSet<String>,
        links: HashSet<String>,
    },
}

struct BoardTouch {
    edit_on_tap: Option<EditTarget>,
}

struct WhiteboardSession {
    doc_key: gpui::ElementId,
    links: PluginLinks,
    focus: FocusHandle,
    board: WhiteboardBoardSpec,
    shapes_rc: Rc<Vec<WhiteboardShapeSpec>>,
    links_rc: Rc<Vec<WhiteboardLinkSpec>>,
    last_prop: WhiteboardBoardSpec,
    undo: Vec<WhiteboardBoardSpec>,
    redo: Vec<WhiteboardBoardSpec>,
    clipboard: (Vec<WhiteboardShapeSpec>, Vec<WhiteboardLinkSpec>),
    tool: Tool,
    locked: bool,
    hue: usize,
    stroke_width: f32,
    view: Viewport,
    fitted_once: bool,
    bounds: Bounds<Pixels>,
    selected_shapes: Vec<String>,
    selected_link: Option<String>,
    gesture: Gesture,
    hover_cursor: CursorStyle,
    space_pan: bool,
    touch: Option<BoardTouch>,
    editing: Option<InlineEdit>,
    counter: usize,
}

impl WhiteboardSession {
    fn new(
        doc_key: gpui::ElementId,
        board: WhiteboardBoardSpec,
        links: PluginLinks,
        cx: &mut gpui::Context<Self>,
    ) -> Self {
        let shapes_rc = Rc::new(board.shapes.clone());
        let links_rc = Rc::new(board.links.clone());
        Self {
            doc_key,
            links,
            focus: cx.focus_handle().tab_stop(true),
            last_prop: board.clone(),
            board,
            shapes_rc,
            links_rc,
            undo: Vec::new(),
            redo: Vec::new(),
            clipboard: (Vec::new(), Vec::new()),
            tool: Tool::Select,
            locked: false,
            hue: 0,
            stroke_width: 2.5,
            view: Viewport::default(),
            fitted_once: false,
            bounds: Bounds::default(),
            selected_shapes: Vec::new(),
            selected_link: None,
            gesture: Gesture::Idle,
            hover_cursor: CursorStyle::Arrow,
            space_pan: false,
            touch: None,
            editing: None,
            counter: 0,
        }
    }

    fn refresh_cache(&mut self) {
        self.shapes_rc = Rc::new(self.board.shapes.clone());
        self.links_rc = Rc::new(self.board.links.clone());
    }

    fn sync_external(&mut self, doc_key: &gpui::ElementId, incoming: &WhiteboardBoardSpec) {
        if self.doc_key != *doc_key {
            self.doc_key = doc_key.clone();
            self.board = incoming.clone();
            self.refresh_cache();
            self.last_prop = incoming.clone();
            self.undo.clear();
            self.redo.clear();
            self.selected_shapes.clear();
            self.selected_link = None;
            self.gesture = Gesture::Idle;
            self.editing = None;
            self.fitted_once = false;
            self.view = Viewport::default();
            return;
        }
        if *incoming != self.last_prop {
            self.last_prop = incoming.clone();
            if *incoming != self.board {
                self.board = incoming.clone();
                self.refresh_cache();
                self.selected_shapes
                    .retain(|k| self.board.shapes.iter().any(|s| s.key == *k));
                if let Some(link) = &self.selected_link
                    && !self.board.links.iter().any(|l| l.key == *link)
                {
                    self.selected_link = None;
                }
                if let Some(edit) = &self.editing {
                    let exists = match &edit.target {
                        EditTarget::Shape(k) => self.board.shapes.iter().any(|s| s.key == *k),
                        EditTarget::Link(k) => self.board.links.iter().any(|l| l.key == *k),
                    };
                    if !exists {
                        self.editing = None;
                    }
                }
                let stale_gesture = match &self.gesture {
                    Gesture::Moving { snapshots, .. } => snapshots
                        .iter()
                        .any(|(k, _, _)| !self.board.shapes.iter().any(|cur| cur.key == *k)),
                    Gesture::Resizing { key, .. } => {
                        !self.board.shapes.iter().any(|cur| cur.key == *key)
                    }
                    Gesture::ReEndpoint { key, .. } => {
                        !self.board.links.iter().any(|cur| cur.key == *key)
                    }
                    _ => false,
                };
                if stale_gesture {
                    self.gesture = Gesture::Idle;
                }
            }
        }
    }

    fn fresh_key(&mut self, prefix: &str) -> String {
        loop {
            self.counter += 1;
            let key = format!("{prefix}-{}", self.counter);
            if !self.board.shapes.iter().any(|s| s.key == key)
                && !self.board.links.iter().any(|l| l.key == key)
            {
                return key;
            }
        }
    }

    fn push_undo(&mut self, previous: WhiteboardBoardSpec) {
        if self.undo.last() == Some(&previous) {
            return;
        }
        self.undo.push(previous);
        if self.undo.len() > MAX_HISTORY {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn emit_change(
        &mut self,
        previous: WhiteboardBoardSpec,
        on_change: &Option<OnBoardChange>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.board == previous {
            return;
        }
        self.push_undo(previous);
        self.refresh_cache();
        self.last_prop = self.board.clone();
        let snapshot = self.board.clone();
        if let Some(cb) = on_change.clone() {
            window.defer(cx, move |window, cx| cb(snapshot, window, cx));
        }
        cx.notify();
    }

    fn undo(
        &mut self,
        on_change: &Option<OnBoardChange>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(prev) = self.undo.pop() else {
            return;
        };
        let current = std::mem::replace(&mut self.board, prev);
        self.redo.push(current);
        self.refresh_cache();
        self.selected_shapes
            .retain(|k| self.board.shapes.iter().any(|s| s.key == *k));
        if let Some(link) = &self.selected_link
            && !self.board.links.iter().any(|l| l.key == *link)
        {
            self.selected_link = None;
        }
        self.last_prop = self.board.clone();
        let snapshot = self.board.clone();
        if let Some(cb) = on_change.clone() {
            window.defer(cx, move |window, cx| cb(snapshot, window, cx));
        }
        cx.notify();
    }

    fn redo(
        &mut self,
        on_change: &Option<OnBoardChange>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(next) = self.redo.pop() else {
            return;
        };
        let current = std::mem::replace(&mut self.board, next);
        self.undo.push(current);
        self.refresh_cache();
        self.selected_shapes
            .retain(|k| self.board.shapes.iter().any(|s| s.key == *k));
        if let Some(link) = &self.selected_link
            && !self.board.links.iter().any(|l| l.key == *link)
        {
            self.selected_link = None;
        }
        self.last_prop = self.board.clone();
        let snapshot = self.board.clone();
        if let Some(cb) = on_change.clone() {
            window.defer(cx, move |window, cx| cb(snapshot, window, cx));
        }
        cx.notify();
    }

    fn to_canvas(&self, pos: Point<Pixels>) -> (f32, f32) {
        let local = pos - self.bounds.origin;
        self.view
            .to_canvas((f32::from(local.x), f32::from(local.y)))
    }

    fn fit_all(&mut self) {
        let view_size = (
            f32::from(self.bounds.size.width),
            f32::from(self.bounds.size.height),
        );
        if view_size.0 < 20.0 || view_size.1 < 20.0 {
            return;
        }
        if let Some(whole) = content_bounds(&self.board.shapes) {
            self.view = Viewport::fitting(whole, view_size, 72.0);
        } else {
            self.view = Viewport::default();
        }
    }

    fn maybe_initial_fit(&mut self) {
        if self.fitted_once {
            return;
        }
        let w = f32::from(self.bounds.size.width);
        let h = f32::from(self.bounds.size.height);
        if w < 40.0 || h < 40.0 {
            return;
        }
        self.fitted_once = true;
        if let Some(whole) = content_bounds(&self.board.shapes) {
            let visible = RectF::new(16.0, 68.0, (w - 32.0).max(40.0), (h - 116.0).max(40.0));
            let in_v = self.view.rect_to_view(&whole);
            let outside = in_v.x < visible.x
                || in_v.y < visible.y
                || in_v.right() > visible.right()
                || in_v.bottom() > visible.bottom();
            if outside {
                self.view = Viewport::fitting(whole, (w, h), 72.0);
            }
        }
    }

    // The IME can cover the lower half of a phone. Shift the whole canvas
    // while typing, leaving the user's pan and zoom unchanged after editing.
    fn editing_view(&self) -> Viewport {
        let Some(edit) = &self.editing else {
            return self.view;
        };
        let shape = |key: &str| self.board.shapes.iter().find(|s| s.key == key);
        let target = match &edit.target {
            EditTarget::Shape(key) => shape(key).map(|s| {
                let r = self.view.rect_to_view(&shape_rect(s));
                if edit.multiline {
                    r
                } else {
                    RectF::new(r.x, r.center().1 - 14., r.w, 28.)
                }
            }),
            EditTarget::Link(key) => {
                self.board
                    .links
                    .iter()
                    .find(|l| l.key == *key)
                    .and_then(|l| {
                        let path = route_link(
                            &shape_rect(shape(&l.from)?),
                            &shape_rect(shape(&l.to)?),
                            l.elbow,
                        );
                        let (x, y) = self.view.to_view(polyline_midpoint(&path));
                        Some(RectF::new(x - 60., y - 14., 120., 28.))
                    })
            }
        };
        let Some(r) = target else {
            return self.view;
        };
        let shift = |start: f32, span: f32, available: Pixels| {
            let last = (f32::from(available) - span - 12.).max(12.);
            start.clamp(12., last) - start
        };
        self.view.panned((
            shift(r.x, r.w, self.bounds.size.width),
            shift(r.y, r.h, self.bounds.size.height),
        ))
    }

    fn begin_edit(
        &mut self,
        target: EditTarget,
        discard_if_empty: bool,
        pre_create: Option<WhiteboardBoardSpec>,
        on_change: Option<OnBoardChange>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let (initial, multiline, placeholder) = match &target {
            EditTarget::Shape(key) => {
                let Some(shape) = self.board.shapes.iter().find(|s| s.key == *key) else {
                    return;
                };
                match shape.kind.as_str() {
                    "note" => (
                        shape.text.clone().unwrap_or_default(),
                        true,
                        "Write a note…",
                    ),
                    "text" => (shape.text.clone().unwrap_or_default(), true, "Text"),
                    _ => (shape.label.clone().unwrap_or_default(), false, "Label"),
                }
            }
            EditTarget::Link(key) => {
                let Some(link) = self.board.links.iter().find(|l| l.key == *key) else {
                    return;
                };
                (link.label.clone().unwrap_or_default(), false, "Link label")
            }
        };
        let input = self
            .links
            .input(&initial, placeholder, multiline, window, cx);
        let cb_sub = on_change.clone();
        let sub = cx.subscribe_in(
            &input,
            window,
            move |session, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Submit | InputEvent::Blur) {
                    session.commit_edit(&cb_sub, window, cx);
                    if matches!(event, InputEvent::Submit) {
                        window.focus(&session.focus, cx);
                    }
                }
            },
        );
        let focus = input.read(cx).focus().clone();
        self.editing = Some(InlineEdit {
            target,
            input,
            multiline,
            discard_if_empty,
            pre_create,
            _subs: vec![sub],
        });
        window.focus(&focus, cx);
        cx.notify();
    }

    fn commit_edit(
        &mut self,
        on_change: &Option<OnBoardChange>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(edit) = self.editing.take() else {
            return;
        };
        let text = edit.input.read(cx).text().to_owned();
        let trimmed = text.trim();
        let previous = self.board.clone();
        match edit.target {
            EditTarget::Shape(key) => {
                if edit.discard_if_empty && trimmed.is_empty() {
                    if let Some(pre) = edit.pre_create {
                        self.board = pre;
                        self.selected_shapes.retain(|k| *k != key);
                        self.refresh_cache();
                        cx.notify();
                        return;
                    }
                    self.board.shapes.retain(|s| s.key != key);
                    self.selected_shapes.retain(|k| *k != key);
                    self.emit_change(previous, on_change, window, cx);
                    return;
                }
                if let Some(shape) = self.board.shapes.iter_mut().find(|s| s.key == key) {
                    match shape.kind.as_str() {
                        "note" => shape.text = Some(text),
                        "text" => {
                            let lines = text.lines().count().max(1) as f32;
                            let max_chars =
                                text.lines().map(|l| l.chars().count()).max().unwrap_or(4) as f32;
                            shape.w = shape.w.max((max_chars * 8.5 + 16.0).clamp(80.0, 480.0));
                            shape.h = shape.h.max(lines * 22.0 + 12.0);
                            shape.text = Some(text);
                        }
                        _ => {
                            shape.label = (!trimmed.is_empty()).then(|| trimmed.to_owned());
                        }
                    }
                }
            }
            EditTarget::Link(key) => {
                if let Some(link) = self.board.links.iter_mut().find(|l| l.key == key) {
                    link.label = (!trimmed.is_empty()).then(|| trimmed.to_owned());
                }
            }
        }
        let undo_base = edit.pre_create.unwrap_or(previous);
        self.emit_change(undo_base, on_change, window, cx);
    }

    fn delete_selection(
        &mut self,
        on_change: &Option<OnBoardChange>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.selected_shapes.is_empty() && self.selected_link.is_none() {
            return;
        }
        let previous = self.board.clone();
        if !self.selected_shapes.is_empty() {
            let gone: HashSet<&str> = self.selected_shapes.iter().map(String::as_str).collect();
            self.board.shapes.retain(|s| !gone.contains(s.key.as_str()));
            self.board
                .links
                .retain(|l| !gone.contains(l.from.as_str()) && !gone.contains(l.to.as_str()));
            self.selected_shapes.clear();
        }
        if let Some(link_key) = self.selected_link.take() {
            self.board.links.retain(|l| l.key != link_key);
        }
        self.emit_change(previous, on_change, window, cx);
    }

    fn duplicate_selection(
        &mut self,
        on_change: &Option<OnBoardChange>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.selected_shapes.is_empty() {
            return;
        }
        let selected: HashSet<&str> = self.selected_shapes.iter().map(String::as_str).collect();
        let shapes: Vec<_> = self
            .board
            .shapes
            .iter()
            .filter(|s| selected.contains(s.key.as_str()))
            .cloned()
            .collect();
        let links: Vec<_> = self
            .board
            .links
            .iter()
            .filter(|l| selected.contains(l.from.as_str()) && selected.contains(l.to.as_str()))
            .cloned()
            .collect();
        self.paste_items(&shapes, &links, 24.0, on_change, window, cx);
    }

    fn copy_selection(&mut self) {
        if self.selected_shapes.is_empty() {
            return;
        }
        let selected: HashSet<&str> = self.selected_shapes.iter().map(String::as_str).collect();
        let shapes = self
            .board
            .shapes
            .iter()
            .filter(|s| selected.contains(s.key.as_str()))
            .cloned()
            .collect();
        let links = self
            .board
            .links
            .iter()
            .filter(|l| selected.contains(l.from.as_str()) && selected.contains(l.to.as_str()))
            .cloned()
            .collect();
        self.clipboard = (shapes, links);
    }

    fn paste_items(
        &mut self,
        shapes: &[WhiteboardShapeSpec],
        links: &[WhiteboardLinkSpec],
        offset: f32,
        on_change: &Option<OnBoardChange>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if shapes.is_empty() {
            return;
        }
        let previous = self.board.clone();
        let mut map = std::collections::HashMap::new();
        let mut new_selection = Vec::with_capacity(shapes.len());
        for shape in shapes {
            let key = self.fresh_key("s");
            map.insert(shape.key.clone(), key.clone());
            let mut copy = shape.clone();
            copy.key = key.clone();
            copy.x += offset;
            copy.y += offset;
            self.board.shapes.push(copy);
            new_selection.push(key);
        }
        for link in links {
            if let (Some(from), Some(to)) = (map.get(&link.from), map.get(&link.to)) {
                let mut copy = link.clone();
                copy.key = self.fresh_key("l");
                copy.from = from.clone();
                copy.to = to.clone();
                self.board.links.push(copy);
            }
        }
        self.selected_shapes = new_selection;
        self.selected_link = None;
        self.emit_change(previous, on_change, window, cx);
    }

    fn reorder_selection(
        &mut self,
        to_front: bool,
        on_change: &Option<OnBoardChange>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.selected_shapes.is_empty() {
            return;
        }
        let previous = self.board.clone();
        let selected: HashSet<String> = self.selected_shapes.iter().cloned().collect();
        let mut rest = Vec::with_capacity(self.board.shapes.len());
        let mut picked = Vec::with_capacity(selected.len());
        for shape in self.board.shapes.drain(..) {
            if selected.contains(&shape.key) {
                picked.push(shape);
            } else {
                rest.push(shape);
            }
        }
        if to_front {
            rest.extend(picked);
            self.board.shapes = rest;
        } else {
            picked.extend(rest);
            self.board.shapes = picked;
        }
        self.emit_change(previous, on_change, window, cx);
    }

    fn set_hue(
        &mut self,
        hue: usize,
        on_change: &Option<OnBoardChange>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        self.hue = hue % 8;
        if !self.selected_shapes.is_empty() {
            let previous = self.board.clone();
            let selected: HashSet<&str> = self.selected_shapes.iter().map(String::as_str).collect();
            for shape in &mut self.board.shapes {
                if selected.contains(shape.key.as_str()) {
                    shape.hue = self.hue;
                }
            }
            self.emit_change(previous, on_change, window, cx);
        } else {
            cx.notify();
        }
    }

    fn set_stroke_width(
        &mut self,
        width: f32,
        on_change: &Option<OnBoardChange>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        self.stroke_width = width;
        if !self.selected_shapes.is_empty() {
            let previous = self.board.clone();
            let selected: HashSet<&str> = self.selected_shapes.iter().map(String::as_str).collect();
            for shape in &mut self.board.shapes {
                if selected.contains(shape.key.as_str()) {
                    shape.width = Some(width);
                }
            }
            self.emit_change(previous, on_change, window, cx);
        } else {
            cx.notify();
        }
    }

    fn toggle_link_elbow(
        &mut self,
        on_change: &Option<OnBoardChange>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(link_key) = self.selected_link.clone() else {
            return;
        };
        let previous = self.board.clone();
        if let Some(link) = self.board.links.iter_mut().find(|l| l.key == link_key) {
            link.elbow = !link.elbow;
        }
        self.emit_change(previous, on_change, window, cx);
    }

    fn nudge(
        &mut self,
        dx: f32,
        dy: f32,
        on_change: &Option<OnBoardChange>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.selected_shapes.is_empty() {
            return;
        }
        let previous = self.board.clone();
        let selected: HashSet<&str> = self.selected_shapes.iter().map(String::as_str).collect();
        for shape in &mut self.board.shapes {
            if selected.contains(shape.key.as_str()) && !shape.locked {
                shape.x += dx;
                shape.y += dy;
            }
        }
        self.emit_change(previous, on_change, window, cx);
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        on_change: &Option<OnBoardChange>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.editing.is_some() {
            return;
        }
        let k = event.keystroke.key.as_str();
        let m = event.keystroke.modifiers;
        let cmd = m.secondary(cx);
        if cmd && !m.alt {
            match k {
                "z" if m.shift => self.redo(on_change, window, cx),
                "z" => self.undo(on_change, window, cx),
                "y" if !m.shift => self.redo(on_change, window, cx),
                "d" if !m.shift => self.duplicate_selection(on_change, window, cx),
                "c" if !m.shift => self.copy_selection(),
                "v" if !m.shift => {
                    let (shapes, links) = self.clipboard.clone();
                    self.paste_items(&shapes, &links, 24.0, on_change, window, cx);
                }
                "a" if !m.shift => {
                    self.selected_shapes = self
                        .board
                        .shapes
                        .iter()
                        .filter(|s| !s.hidden && !s.locked)
                        .map(|s| s.key.clone())
                        .collect();
                    self.selected_link = None;
                    cx.notify();
                }
                "=" | "+" => {
                    let center = (
                        f32::from(self.bounds.size.width) * 0.5,
                        f32::from(self.bounds.size.height) * 0.5,
                    );
                    self.view = self.view.zoomed_about(1.25, center);
                    cx.notify();
                }
                "-" => {
                    let center = (
                        f32::from(self.bounds.size.width) * 0.5,
                        f32::from(self.bounds.size.height) * 0.5,
                    );
                    self.view = self.view.zoomed_about(0.8, center);
                    cx.notify();
                }
                "0" => {
                    let center = (
                        f32::from(self.bounds.size.width) * 0.5,
                        f32::from(self.bounds.size.height) * 0.5,
                    );
                    self.view = self.view.zoomed_about(1.0 / self.view.zoom, center);
                    cx.notify();
                }
                _ => return,
            }
            cx.stop_propagation();
            return;
        }
        if m.control || m.platform || m.alt {
            return;
        }
        match k {
            "space" => {
                if !self.space_pan {
                    self.space_pan = true;
                    cx.notify();
                }
            }
            "escape" => {
                if !matches!(self.gesture, Gesture::Idle) {
                    self.gesture = Gesture::Idle;
                } else if !self.selected_shapes.is_empty() || self.selected_link.is_some() {
                    self.selected_shapes.clear();
                    self.selected_link = None;
                } else if self.tool != Tool::Select {
                    self.tool = Tool::Select;
                } else {
                    return;
                }
                cx.notify();
            }
            "backspace" | "delete"
                if !self.selected_shapes.is_empty() || self.selected_link.is_some() =>
            {
                self.delete_selection(on_change, window, cx);
            }
            "enter" if self.selected_shapes.len() == 1 => {
                let key = self.selected_shapes[0].clone();
                self.begin_edit(EditTarget::Shape(key), false, None, on_change.clone(), window, cx);
            }
            "enter" if self.selected_link.is_some() => {
                let key = self.selected_link.clone().unwrap();
                self.begin_edit(EditTarget::Link(key), false, None, on_change.clone(), window, cx);
            }
            "up" | "down" | "left" | "right" if !self.selected_shapes.is_empty() => {
                let step = if m.shift { 10.0 } else { 1.0 };
                let (dx, dy) = match k {
                    "up" => (0.0, -step),
                    "down" => (0.0, step),
                    "left" => (-step, 0.0),
                    _ => (step, 0.0),
                };
                self.nudge(dx, dy, on_change, window, cx);
            }
            "!" | "1" if m.shift => {
                self.fit_all();
                cx.notify();
            }
            "v" | "1" if !m.shift => {
                self.tool = Tool::Select;
                cx.notify();
            }
            "h" | "2" if !m.shift => {
                self.tool = Tool::Hand;
                cx.notify();
            }
            "n" | "3" if !m.shift => {
                self.tool = Tool::Note;
                cx.notify();
            }
            "r" | "4" if !m.shift => {
                self.tool = Tool::Rect;
                cx.notify();
            }
            "d" | "5" if !m.shift => {
                self.tool = Tool::Diamond;
                cx.notify();
            }
            "o" | "6" if !m.shift => {
                self.tool = Tool::Ellipse;
                cx.notify();
            }
            "a" | "7" if !m.shift => {
                self.tool = Tool::Arrow;
                cx.notify();
            }
            "l" | "8" if !m.shift => {
                self.tool = Tool::Line;
                cx.notify();
            }
            "p" | "9" if !m.shift => {
                self.tool = Tool::Draw;
                cx.notify();
            }
            "t" | "0" if !m.shift => {
                self.tool = Tool::Text;
                cx.notify();
            }
            "e" if !m.shift => {
                self.tool = Tool::Eraser;
                cx.notify();
            }
            "q" if !m.shift => {
                self.locked = !self.locked;
                cx.notify();
            }
            "]" => self.reorder_selection(true, on_change, window, cx),
            "[" => self.reorder_selection(false, on_change, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn handle_key_up(&mut self, event: &KeyUpEvent, cx: &mut gpui::Context<Self>) {
        if event.keystroke.key == "space" && self.space_pan {
            self.space_pan = false;
            cx.notify();
        }
    }

    // A stroke, handle or shape owns the contact until release. On empty
    // space leave Select to the platform's tap and inertial pan recognizers.
    fn handle_touch(
        &mut self,
        ev: &TouchDragEvent,
        on_change: &Option<OnBoardChange>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let position = ev.position;
        let button = MouseButton::Left;
        if ev.phase == TouchPhase::Started {
            let at = self.to_canvas(position);
            let reach = HIT_PX / self.view.zoom;
            let local = position - self.bounds.origin;
            let cursor = self.cursor_at(at, (local.x.into(), local.y.into()), reach);
            if cursor == CursorStyle::Arrow || self.editing.is_some() || self.touch.is_some() {
                return;
            }
            // Tapping an already selected object edits it. Wait until release
            // so that dragging the selection never opens a keyboard.
            let edit_on_tap = if cursor == CursorStyle::PointingHand {
                if let Some(ix) = hit_shape(&self.board.shapes, at, reach) {
                    let shape = &self.board.shapes[ix];
                    (shape.kind != "path"
                        && self.selected_shapes.len() == 1
                        && self.selected_shapes[0] == shape.key)
                        .then(|| EditTarget::Shape(shape.key.clone()))
                } else {
                    hit_link(&self.board.shapes, &self.board.links, at, reach)
                        .filter(|key| self.selected_link.as_ref() == Some(key))
                        .map(EditTarget::Link)
                }
            } else {
                None
            };
            self.touch = Some(BoardTouch { edit_on_tap });
            self.handle_mouse_down(
                &MouseDownEvent {
                    position,
                    button,
                    click_count: 1,
                    modifiers: Default::default(),
                    first_mouse: false,
                },
                on_change,
                window,
                cx,
            );
        } else if let Some(touch) = self.touch.as_mut() {
            let delta = position - ev.start_position;
            if delta.x.abs().max(delta.y.abs()) > px(5.) {
                touch.edit_on_tap = None;
            }
            match ev.phase {
                TouchPhase::Cancelled => {
                    self.touch = None;
                    if let Gesture::Panning { start_view, .. } = self.gesture {
                        self.view = start_view;
                    }
                    self.gesture = Gesture::Idle;
                    cx.notify();
                }
                TouchPhase::Moved | TouchPhase::Ended => {
                    if touch.edit_on_tap.is_none() {
                        self.handle_mouse_move(
                            &MouseMoveEvent {
                                position,
                                pressed_button: Some(button),
                                ..Default::default()
                            },
                            cx,
                        );
                    }
                    if ev.phase == TouchPhase::Ended {
                        let touch = self.touch.take().unwrap();
                        self.handle_mouse_up(
                            &MouseUpEvent {
                                position,
                                button,
                                click_count: 1,
                                modifiers: Default::default(),
                            },
                            on_change,
                            window,
                            cx,
                        );
                        if let Some(target) = touch.edit_on_tap {
                            self.begin_edit(target, false, None, on_change.clone(), window, cx);
                        }
                    }
                }
                TouchPhase::Started => unreachable!(),
            }
        } else {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn handle_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        on_change: &Option<OnBoardChange>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.editing.is_some() {
            self.commit_edit(on_change, window, cx);
            window.focus(&self.focus, cx);
            cx.stop_propagation();
            return;
        }
        window.focus(&self.focus, cx);
        cx.stop_propagation();

        if event.button == MouseButton::Middle
            || (event.button == MouseButton::Left && (self.space_pan || self.tool == Tool::Hand))
        {
            self.gesture = Gesture::Panning {
                button: event.button,
                start_screen: event.position,
                start_view: self.view,
            };
            cx.notify();
            return;
        }
        if event.button != MouseButton::Left {
            return;
        }

        let at = self.to_canvas(event.position);
        let reach = HIT_PX / self.view.zoom;
        let view_pt = {
            let local = event.position - self.bounds.origin;
            (f32::from(local.x), f32::from(local.y))
        };

        match self.tool {
            Tool::Select => {
                // 1. Check active handles on single selected shape first.
                if self.selected_shapes.len() == 1
                    && let Some(shape) = self
                        .board
                        .shapes
                        .iter()
                        .find(|s| s.key == self.selected_shapes[0])
                        .cloned()
                {
                    if is_linear(&shape.kind) {
                        let (s, e) = line_endpoints(&shape);
                        let sv = self.view.to_view(s);
                        let ev = self.view.to_view(e);
                        if dist(view_pt, sv) <= 10.0 {
                            self.gesture = Gesture::ReEndpoint {
                                key: shape.key,
                                end: Endpoint::Start,
                                orig_start: s,
                                orig_end: e,
                                to: s,
                                shift: event.modifiers.shift,
                            };
                            cx.notify();
                            return;
                        }
                        if dist(view_pt, ev) <= 10.0 {
                            self.gesture = Gesture::ReEndpoint {
                                key: shape.key,
                                end: Endpoint::End,
                                orig_start: s,
                                orig_end: e,
                                to: e,
                                shift: event.modifiers.shift,
                            };
                            cx.notify();
                            return;
                        }
                    } else if let Some(handle) =
                        hit_handle(&self.view.rect_to_view(&shape_rect(&shape)), view_pt)
                    {
                        let orig = shape_rect(&shape);
                        self.gesture = Gesture::Resizing {
                            key: shape.key,
                            handle,
                            orig,
                            from: at,
                            to: at,
                            shift: event.modifiers.shift,
                        };
                        cx.notify();
                        return;
                    }
                }

                // 2. Check shapes (topmost first).
                if let Some(ix) = hit_shape(&self.board.shapes, at, reach) {
                    let key = self.board.shapes[ix].key.clone();
                    if event.click_count >= 2
                        && !event.modifiers.shift
                        && self.board.shapes[ix].kind != "path"
                    {
                        self.selected_shapes = vec![key.clone()];
                        self.selected_link = None;
                        window.prevent_default();
                        self.begin_edit(
                            EditTarget::Shape(key),
                            false,
                            None,
                            on_change.clone(),
                            window,
                            cx,
                        );
                        return;
                    }
                    self.selected_link = None;
                    let already = self.selected_shapes.contains(&key);
                    if event.modifiers.shift {
                        if already {
                            self.selected_shapes.retain(|k| *k != key);
                            cx.notify();
                            return;
                        }
                        self.selected_shapes.push(key);
                    } else if !already {
                        self.selected_shapes = vec![key];
                    }
                    let snapshots = self
                        .board
                        .shapes
                        .iter()
                        .filter(|s| self.selected_shapes.contains(&s.key))
                        .map(|s| (s.key.clone(), s.x, s.y))
                        .collect();
                    self.gesture = Gesture::Moving {
                        from: at,
                        to: at,
                        snapshots,
                        alt: event.modifiers.alt,
                        moved: false,
                    };
                    cx.notify();
                    return;
                }

                // 3. Check links.
                if let Some(link_key) = hit_link(&self.board.shapes, &self.board.links, at, reach) {
                    self.selected_shapes.clear();
                    self.selected_link = Some(link_key.clone());
                    if event.click_count >= 2 {
                        window.prevent_default();
                        self.begin_edit(
                            EditTarget::Link(link_key),
                            false,
                            None,
                            on_change.clone(),
                            window,
                            cx,
                        );
                        return;
                    }
                    cx.notify();
                    return;
                }

                // 4. Empty canvas: double-click starts inline text; drag starts marquee.
                if event.click_count >= 2 && !event.modifiers.shift {
                    self.create_text_and_edit(at, on_change, window, cx);
                    return;
                }
                let base = if event.modifiers.shift {
                    self.selected_shapes.clone()
                } else {
                    self.selected_shapes.clear();
                    self.selected_link = None;
                    Vec::new()
                };
                self.gesture = Gesture::Marquee {
                    from: at,
                    to: at,
                    base,
                };
                cx.notify();
            }
            Tool::Text => {
                self.create_text_and_edit(at, on_change, window, cx);
            }
            Tool::Note | Tool::Rect | Tool::Diamond | Tool::Ellipse | Tool::Line => {
                self.selected_shapes.clear();
                self.selected_link = None;
                self.gesture = Gesture::DrawingShape {
                    tool: self.tool,
                    from: at,
                    to: at,
                    shift: event.modifiers.shift,
                };
                cx.notify();
            }
            Tool::Arrow => {
                self.selected_shapes.clear();
                self.selected_link = None;
                let from_shape = hit_connectable(&self.board.shapes, at, reach)
                    .map(|i| self.board.shapes[i].key.clone());
                self.gesture = Gesture::DrawingArrow {
                    from_shape,
                    from: at,
                    to: at,
                    hover_shape: None,
                    shift: event.modifiers.shift,
                };
                cx.notify();
            }
            Tool::Draw => {
                self.selected_shapes.clear();
                self.selected_link = None;
                self.gesture = Gesture::DrawingStroke { points: vec![at] };
                cx.notify();
            }
            Tool::Eraser => {
                self.selected_shapes.clear();
                self.selected_link = None;
                let mut shapes = HashSet::new();
                let mut links = HashSet::new();
                mark_erase(&self.board, at, reach, &mut shapes, &mut links);
                self.gesture = Gesture::Erasing {
                    last: at,
                    shapes,
                    links,
                };
                cx.notify();
            }
            Tool::Hand => {}
        }
    }

    fn create_text_and_edit(
        &mut self,
        at: (f32, f32),
        on_change: &Option<OnBoardChange>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let key = self.fresh_key("t");
        let previous = self.board.clone();
        self.board.shapes.push(WhiteboardShapeSpec {
            key: key.clone(),
            name: "Text".into(),
            kind: "text".into(),
            text: Some(String::new()),
            x: at.0,
            y: at.1 - 12.0,
            w: 180.0,
            h: 34.0,
            hue: self.hue,
            ..Default::default()
        });
        self.selected_shapes = vec![key.clone()];
        self.selected_link = None;
        if !self.locked {
            self.tool = Tool::Select;
        }
        self.refresh_cache();
        self.begin_edit(
            EditTarget::Shape(key),
            true,
            Some(previous),
            on_change.clone(),
            window,
            cx,
        );
    }

    fn handle_mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut gpui::Context<Self>) {
        if matches!(self.gesture, Gesture::Idle) {
            let local = event.position - self.bounds.origin;
            let view_pt = (f32::from(local.x), f32::from(local.y));
            let at = self.view.to_canvas(view_pt);
            let reach = HIT_PX / self.view.zoom;
            let cursor = self.cursor_at(at, view_pt, reach);
            if cursor != self.hover_cursor {
                self.hover_cursor = cursor;
                cx.notify();
            }
            return;
        }

        let at = self.to_canvas(event.position);
        let reach = HIT_PX / self.view.zoom;
        match &mut self.gesture {
            Gesture::Panning {
                start_screen,
                start_view,
                ..
            } => {
                let delta = event.position - *start_screen;
                self.view = start_view.panned((f32::from(delta.x), f32::from(delta.y)));
            }
            Gesture::Marquee { from, to, base } => {
                *to = at;
                let box_rect = RectF::from_points(*from, *to);
                let mut next = base.clone();
                for shape in &self.board.shapes {
                    if !shape.hidden
                        && !shape.locked
                        && shape_rect(shape).intersects(&box_rect)
                        && !next.contains(&shape.key)
                    {
                        next.push(shape.key.clone());
                    }
                }
                self.selected_shapes = next;
            }
            Gesture::Moving {
                from,
                to,
                alt,
                moved,
                ..
            } => {
                *to = at;
                *alt = event.modifiers.alt;
                if dist(*from, *to) * self.view.zoom > 2.0 {
                    *moved = true;
                }
            }
            Gesture::Resizing { to, shift, .. } => {
                *to = at;
                *shift = event.modifiers.shift;
            }
            Gesture::ReEndpoint { to, shift, .. } => {
                *to = at;
                *shift = event.modifiers.shift;
            }
            Gesture::DrawingShape { to, shift, .. } => {
                *to = at;
                *shift = event.modifiers.shift;
            }
            Gesture::DrawingArrow {
                from_shape,
                to,
                hover_shape,
                shift,
                ..
            } => {
                *to = at;
                *shift = event.modifiers.shift;
                *hover_shape = from_shape.as_ref().and_then(|src| {
                    hit_connectable(&self.board.shapes, at, reach)
                        .map(|i| self.board.shapes[i].key.clone())
                        .filter(|k| k != src)
                });
            }
            Gesture::DrawingStroke { points } => {
                let min_step = 2.0 / self.view.zoom;
                if points.last().is_none_or(|last| dist(*last, at) >= min_step) {
                    points.push(at);
                }
            }
            Gesture::Erasing {
                last,
                shapes,
                links,
            } => {
                mark_erase_sweep(&self.board, *last, at, reach, shapes, links);
                *last = at;
            }
            Gesture::Idle => {}
        }
        cx.notify();
    }

    fn handle_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        on_change: &Option<OnBoardChange>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let matches_btn = match &self.gesture {
            Gesture::Idle => false,
            Gesture::Panning { button, .. } => *button == event.button,
            _ => event.button == MouseButton::Left,
        };
        if !matches_btn {
            return;
        }
        let gesture = std::mem::take(&mut self.gesture);
        let reach = SNAP_PX / self.view.zoom;

        match gesture {
            Gesture::Idle | Gesture::Panning { .. } | Gesture::Marquee { .. } => {
                cx.notify();
            }
            Gesture::Moving {
                from,
                to,
                snapshots,
                alt,
                moved,
            } => {
                if !moved {
                    cx.notify();
                    return;
                }
                let previous = self.board.clone();
                let (dx, dy, _) = self.move_delta(&snapshots, from, to, alt, reach);
                if dx != 0.0 || dy != 0.0 {
                    for (key, ox, oy) in snapshots {
                        if let Some(shape) = self.board.shapes.iter_mut().find(|s| s.key == key)
                            && !shape.locked
                        {
                            shape.x = ox + dx;
                            shape.y = oy + dy;
                        }
                    }
                    self.emit_change(previous, on_change, window, cx);
                } else {
                    cx.notify();
                }
            }
            Gesture::Resizing {
                key,
                handle,
                orig,
                from,
                to,
                shift,
            } => {
                let next = handle.resize(orig, to.0 - from.0, to.1 - from.1, shift);
                if next != orig {
                    let previous = self.board.clone();
                    if let Some(shape) = self.board.shapes.iter_mut().find(|s| s.key == key) {
                        let old_w = shape.w.max(1.0);
                        let old_h = shape.h.max(1.0);
                        if shape.kind == "path" {
                            let sx = next.w / old_w;
                            let sy = next.h / old_h;
                            for p in &mut shape.points {
                                p.0 *= sx;
                                p.1 *= sy;
                            }
                        }
                        shape.x = next.x;
                        shape.y = next.y;
                        shape.w = next.w;
                        shape.h = next.h;
                    }
                    self.emit_change(previous, on_change, window, cx);
                } else {
                    cx.notify();
                }
            }
            Gesture::ReEndpoint {
                key,
                end,
                orig_start,
                orig_end,
                to,
                shift,
            } => {
                let (start, finish) = match end {
                    Endpoint::Start => {
                        let s = if shift { snap_45(orig_end, to) } else { to };
                        (s, orig_end)
                    }
                    Endpoint::End => {
                        let e = if shift { snap_45(orig_start, to) } else { to };
                        (orig_start, e)
                    }
                };
                if dist(start, finish) >= 4.0 {
                    let previous = self.board.clone();
                    if let Some(shape) = self.board.shapes.iter_mut().find(|s| s.key == key) {
                        set_line_endpoints(shape, start, finish);
                    }
                    self.emit_change(previous, on_change, window, cx);
                } else {
                    cx.notify();
                }
            }
            Gesture::DrawingShape {
                tool,
                from,
                to,
                shift,
            } => {
                let previous = self.board.clone();
                let drag_dist = dist(from, to) * self.view.zoom;
                let mut open_editor = None;
                let key = self.fresh_key("s");
                match tool {
                    Tool::Note => {
                        let rect = if drag_dist < 8.0 {
                            RectF::new(from.0 - 100.0, from.1 - 70.0, 200.0, 140.0)
                        } else {
                            let r = RectF::from_points(from, to);
                            RectF::new(r.x, r.y, r.w.max(120.0), r.h.max(80.0))
                        };
                        self.board.shapes.push(WhiteboardShapeSpec {
                            key: key.clone(),
                            name: "Note".into(),
                            kind: "note".into(),
                            text: Some(String::new()),
                            x: rect.x,
                            y: rect.y,
                            w: rect.w,
                            h: rect.h,
                            hue: self.hue,
                            ..Default::default()
                        });
                        open_editor = Some(key.clone());
                    }
                    Tool::Rect | Tool::Diamond | Tool::Ellipse => {
                        let to = if shift {
                            constrain_square(from, to)
                        } else {
                            to
                        };
                        let rect = if drag_dist < 6.0 {
                            RectF::new(from.0 - 70.0, from.1 - 45.0, 140.0, 90.0)
                        } else {
                            RectF::from_points(from, to)
                        };
                        if rect.w < 4.0 && rect.h < 4.0 {
                            cx.notify();
                            return;
                        }
                        let (kind, name) = match tool {
                            Tool::Diamond => ("diamond", "Diamond"),
                            Tool::Ellipse => ("ellipse", "Ellipse"),
                            _ => ("rect", "Rectangle"),
                        };
                        self.board.shapes.push(WhiteboardShapeSpec {
                            key: key.clone(),
                            name: name.into(),
                            kind: kind.into(),
                            x: rect.x,
                            y: rect.y,
                            w: rect.w.max(MIN_SHAPE),
                            h: rect.h.max(MIN_SHAPE),
                            hue: self.hue,
                            width: Some(self.stroke_width),
                            ..Default::default()
                        });
                    }
                    Tool::Line => {
                        let end = if shift { snap_45(from, to) } else { to };
                        if dist(from, end) < 4.0 {
                            cx.notify();
                            return;
                        }
                        let mut shape = WhiteboardShapeSpec {
                            key: key.clone(),
                            name: "Line".into(),
                            kind: "line".into(),
                            hue: self.hue,
                            width: Some(self.stroke_width),
                            ..Default::default()
                        };
                        set_line_endpoints(&mut shape, from, end);
                        self.board.shapes.push(shape);
                    }
                    _ => return,
                }
                self.selected_shapes = vec![key];
                self.selected_link = None;
                if !self.locked && tool.auto_returns() {
                    self.tool = Tool::Select;
                }
                if let Some(edit_key) = open_editor {
                    self.refresh_cache();
                    self.begin_edit(
                        EditTarget::Shape(edit_key),
                        false,
                        Some(previous),
                        on_change.clone(),
                        window,
                        cx,
                    );
                } else {
                    self.emit_change(previous, on_change, window, cx);
                }
            }
            Gesture::DrawingArrow {
                from_shape,
                from,
                to,
                hover_shape,
                shift,
            } => {
                let previous = self.board.clone();
                if let (Some(src), Some(dst)) = (from_shape, hover_shape)
                    && src != dst
                {
                    let key = self.fresh_key("l");
                    self.board.links.push(WhiteboardLinkSpec {
                        key: key.clone(),
                        from: src,
                        to: dst,
                        label: None,
                        elbow: false,
                    });
                    self.selected_shapes.clear();
                    self.selected_link = Some(key);
                } else {
                    let end = if shift { snap_45(from, to) } else { to };
                    if dist(from, end) < 4.0 {
                        cx.notify();
                        return;
                    }
                    let key = self.fresh_key("a");
                    let mut shape = WhiteboardShapeSpec {
                        key: key.clone(),
                        name: "Arrow".into(),
                        kind: "arrow".into(),
                        hue: self.hue,
                        width: Some(self.stroke_width),
                        ..Default::default()
                    };
                    set_line_endpoints(&mut shape, from, end);
                    self.board.shapes.push(shape);
                    self.selected_shapes = vec![key];
                    self.selected_link = None;
                }
                if !self.locked {
                    self.tool = Tool::Select;
                }
                self.emit_change(previous, on_change, window, cx);
            }
            Gesture::DrawingStroke { points } => {
                if points.len() < 2 {
                    cx.notify();
                    return;
                }
                let simplified = simplify_path(&points, 1.5 / self.view.zoom);
                if simplified.len() < 2 {
                    cx.notify();
                    return;
                }
                let previous = self.board.clone();
                let bounds = simplified
                    .iter()
                    .map(|p| RectF::new(p.0, p.1, 0.0, 0.0))
                    .reduce(|a, b| a.union(&b))
                    .unwrap();
                let rel: Vec<(f32, f32)> = simplified
                    .into_iter()
                    .map(|p| (p.0 - bounds.x, p.1 - bounds.y))
                    .collect();
                let key = self.fresh_key("p");
                self.board.shapes.push(WhiteboardShapeSpec {
                    key,
                    name: "Stroke".into(),
                    kind: "path".into(),
                    points: rel,
                    width: Some(self.stroke_width),
                    x: bounds.x,
                    y: bounds.y,
                    w: bounds.w.max(1.0),
                    h: bounds.h.max(1.0),
                    hue: self.hue,
                    ..Default::default()
                });
                self.emit_change(previous, on_change, window, cx);
            }
            Gesture::Erasing { shapes, links, .. } => {
                if shapes.is_empty() && links.is_empty() {
                    cx.notify();
                    return;
                }
                let previous = self.board.clone();
                self.board.shapes.retain(|s| !shapes.contains(&s.key));
                self.board.links.retain(|l| {
                    !links.contains(&l.key) && !shapes.contains(&l.from) && !shapes.contains(&l.to)
                });
                self.selected_shapes.retain(|k| !shapes.contains(k));
                if let Some(sel) = &self.selected_link
                    && !self.board.links.iter().any(|l| l.key == *sel)
                {
                    self.selected_link = None;
                }
                self.emit_change(previous, on_change, window, cx);
            }
        }
    }

    fn move_delta(
        &self,
        snapshots: &[(String, f32, f32)],
        from: (f32, f32),
        to: (f32, f32),
        alt: bool,
        reach: f32,
    ) -> (f32, f32, Vec<Guide>) {
        let raw = (to.0 - from.0, to.1 - from.1);
        if alt {
            return (raw.0, raw.1, Vec::new());
        }
        let moving_keys: HashSet<&str> = snapshots.iter().map(|(k, _, _)| k.as_str()).collect();
        let whole = snapshots
            .iter()
            .filter_map(|(k, ox, oy)| {
                self.board
                    .shapes
                    .iter()
                    .find(|s| s.key == *k)
                    .map(|s| RectF::new(ox + raw.0, oy + raw.1, s.w, s.h))
            })
            .reduce(|a, b| a.union(&b));
        let Some(whole) = whole else {
            return (raw.0, raw.1, Vec::new());
        };
        let others: Vec<RectF> = self
            .board
            .shapes
            .iter()
            .filter(|s| !s.hidden && !moving_keys.contains(s.key.as_str()))
            .map(shape_rect)
            .collect();
        let (nudge, guides) = snap_rect(&whole, &others, reach);
        (raw.0 + nudge.0, raw.1 + nudge.1, guides)
    }

    fn effective_board(&self) -> (Rc<Vec<WhiteboardShapeSpec>>, Vec<Guide>) {
        match &self.gesture {
            Gesture::Moving {
                from,
                to,
                snapshots,
                alt,
                moved,
            } if *moved => {
                let mut shapes = self.board.shapes.clone();
                let (dx, dy, guides) =
                    self.move_delta(snapshots, *from, *to, *alt, SNAP_PX / self.view.zoom);
                for (key, ox, oy) in snapshots {
                    if let Some(shape) = shapes.iter_mut().find(|s| s.key == *key)
                        && !shape.locked
                    {
                        shape.x = ox + dx;
                        shape.y = oy + dy;
                    }
                }
                (Rc::new(shapes), guides)
            }
            Gesture::Resizing {
                key,
                handle,
                orig,
                from,
                to,
                shift,
            } => {
                let mut shapes = self.board.shapes.clone();
                let next = handle.resize(*orig, to.0 - from.0, to.1 - from.1, *shift);
                if let Some(shape) = shapes.iter_mut().find(|s| s.key == *key) {
                    if shape.kind == "path" {
                        let sx = next.w / orig.w.max(1.0);
                        let sy = next.h / orig.h.max(1.0);
                        for p in &mut shape.points {
                            p.0 *= sx;
                            p.1 *= sy;
                        }
                    }
                    shape.x = next.x;
                    shape.y = next.y;
                    shape.w = next.w;
                    shape.h = next.h;
                }
                (Rc::new(shapes), Vec::new())
            }
            Gesture::ReEndpoint {
                key,
                end,
                orig_start,
                orig_end,
                to,
                shift,
            } => {
                let mut shapes = self.board.shapes.clone();
                let (start, finish) = match end {
                    Endpoint::Start => {
                        let s = if *shift { snap_45(*orig_end, *to) } else { *to };
                        (s, *orig_end)
                    }
                    Endpoint::End => {
                        let e = if *shift {
                            snap_45(*orig_start, *to)
                        } else {
                            *to
                        };
                        (*orig_start, e)
                    }
                };
                if let Some(shape) = shapes.iter_mut().find(|s| s.key == *key) {
                    set_line_endpoints(shape, start, finish);
                }
                (Rc::new(shapes), Vec::new())
            }
            _ => (Rc::clone(&self.shapes_rc), Vec::new()),
        }
    }

    fn cursor_at(&self, at: (f32, f32), view_pt: (f32, f32), reach: f32) -> CursorStyle {
        if self.space_pan || self.tool == Tool::Hand {
            return CursorStyle::OpenHand;
        }
        match self.tool {
            Tool::Select => {
                if self.selected_shapes.len() == 1
                    && let Some(shape) = self
                        .board
                        .shapes
                        .iter()
                        .find(|s| s.key == self.selected_shapes[0])
                {
                    if is_linear(&shape.kind) {
                        let (s, e) = line_endpoints(shape);
                        if dist(view_pt, self.view.to_view(s)) <= 10.0
                            || dist(view_pt, self.view.to_view(e)) <= 10.0
                        {
                            return CursorStyle::Crosshair;
                        }
                    } else if let Some(handle) =
                        hit_handle(&self.view.rect_to_view(&shape_rect(shape)), view_pt)
                    {
                        return handle.cursor();
                    }
                }
                if hit_shape(&self.board.shapes, at, reach).is_some()
                    || hit_link(&self.board.shapes, &self.board.links, at, reach).is_some()
                {
                    CursorStyle::PointingHand
                } else {
                    CursorStyle::Arrow
                }
            }
            Tool::Text => CursorStyle::IBeam,
            _ => CursorStyle::Crosshair,
        }
    }
}

#[derive(IntoElement)]
pub(super) struct WhiteboardView {
    links: PluginLinks,
    id: ElementId,
    board: WhiteboardBoardSpec,
    on_change: Option<OnBoardChange>,
}

impl WhiteboardView {
    pub(super) fn new(
        id: impl Into<ElementId>,
        board: WhiteboardBoardSpec,
        links: PluginLinks,
    ) -> Self {
        Self {
            id: id.into(),
            links,
            board,
            on_change: None,
        }
    }

    pub(super) fn on_change(
        mut self,
        handler: impl Fn(WhiteboardBoardSpec, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for WhiteboardView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let on_change = self.on_change;
        let initial_board = self.board;
        let session = window.use_keyed_state(id.clone(), cx, |_, cx| {
            WhiteboardSession::new(id.clone(), initial_board.clone(), self.links.clone(), cx)
        });
        session.update(cx, |s, _| {
            s.sync_external(&id, &initial_board);
            s.maybe_initial_fit();
        });

        let (
            focus,
            view,
            bounds,
            tool,
            locked,
            active_hue,
            active_width,
            selected_shapes,
            selected_link,
            can_undo,
            can_redo,
            gesture,
            space_pan,
            hover_cursor,
            effective_shapes,
            guides,
            links,
            editing_meta,
        ) = {
            let s = session.read(cx);
            let (eff, guides) = s.effective_board();
            let editing_meta = s
                .editing
                .as_ref()
                .map(|e| (e.target.clone(), e.input.clone(), e.multiline));
            let sel_hue = s
                .selected_shapes
                .first()
                .and_then(|k| s.board.shapes.iter().find(|sh| sh.key == *k))
                .map(|sh| sh.hue)
                .unwrap_or(s.hue);
            let sel_width = s
                .selected_shapes
                .first()
                .and_then(|k| s.board.shapes.iter().find(|sh| sh.key == *k))
                .and_then(|sh| sh.width)
                .unwrap_or(s.stroke_width);
            (
                s.focus.clone(),
                s.editing_view(),
                s.bounds,
                s.tool,
                s.locked,
                sel_hue,
                sel_width,
                s.selected_shapes.clone(),
                s.selected_link.clone(),
                !s.undo.is_empty(),
                !s.redo.is_empty(),
                s.gesture.clone(),
                s.space_pan,
                s.hover_cursor,
                eff,
                guides,
                Rc::clone(&s.links_rc),
                editing_meta,
            )
        };

        let theme = cx.theme();
        let colors = theme.colors.clone();
        let border_radius = corner_radius(cx);
        let shadow = theme.elevation(Elevation::Floating);
        let compact_bar =
            f32::from(bounds.size.width) > 0.0 && f32::from(bounds.size.width) < 640.0;

        let cursor = match &gesture {
            Gesture::Panning { .. } => CursorStyle::ClosedHand,
            Gesture::Moving { .. } => CursorStyle::ClosedHand,
            Gesture::Resizing { handle, .. } => handle.cursor(),
            _ if space_pan || tool == Tool::Hand => CursorStyle::OpenHand,
            _ => hover_cursor,
        };

        // Determine erased previews for live eraser feedback.
        let (erasing_shapes, erasing_links) = match &gesture {
            Gesture::Erasing { shapes, links, .. } => (shapes.clone(), links.clone()),
            _ => (HashSet::new(), HashSet::new()),
        };

        // Paint layer: grid, shapes, links, drawing previews, selection chrome, snap guides.
        let paint_shapes = Rc::clone(&effective_shapes);
        let paint_links = Rc::clone(&links);
        let paint_sel_shapes = selected_shapes.clone();
        let paint_sel_link = selected_link.clone();
        let paint_gesture = gesture.clone();
        let paint_colors = colors.clone();
        let paint_erasing_shapes = erasing_shapes.clone();
        let paint_erasing_links = erasing_links.clone();
        let paint_guides = guides;
        let paint_width = active_width;
        let paint_hue = active_hue;
        let editing_target = editing_meta.as_ref().map(|(t, _, _)| t.clone());

        let measure_session = session.clone();
        let move_session = session.clone();
        let up_session = session.clone();
        let up_change = on_change.clone();

        let touch_session = session.clone();
        let touch_change = on_change.clone();
        let painted = canvas(
            move |new_bounds, window, cx| {
                if measure_session.read(cx).bounds != new_bounds {
                    measure_session.update(cx, |s, cx| {
                        s.bounds = new_bounds;
                        s.maybe_initial_fit();
                        cx.notify();
                    });
                    window.request_animation_frame();
                }
                window.insert_hitbox(new_bounds, gpui::HitboxBehavior::Normal)
            },
            move |canvas_bounds, hitbox, window, _| {
                window.on_mouse_event(move |ev: &TouchDragEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    if ev.phase == TouchPhase::Started {
                        if window.default_prevented() || !hitbox.is_hovered_at(ev.position, window)
                        {
                            return;
                        }
                    } else if touch_session.read(cx).touch.is_none() {
                        return;
                    }
                    touch_session.update(cx, |s, cx| s.handle_touch(ev, &touch_change, window, cx));
                });
                // A tap can deliver down and up in the same frame.
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                    let s = move_session.read(cx);
                    if phase == DispatchPhase::Capture
                        && s.touch.is_none()
                        && !matches!(s.gesture, Gesture::Idle)
                    {
                        move_session.update(cx, |s, cx| s.handle_mouse_move(ev, cx));
                        cx.stop_propagation();
                    }
                });
                window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, cx| {
                    let s = up_session.read(cx);
                    if phase == DispatchPhase::Capture
                        && s.touch.is_none()
                        && !matches!(s.gesture, Gesture::Idle)
                    {
                        up_session
                            .update(cx, |s, cx| s.handle_mouse_up(ev, &up_change, window, cx));
                    }
                });

                let origin = canvas_bounds.origin;
                let vw = f32::from(canvas_bounds.size.width);
                let vh = f32::from(canvas_bounds.size.height);

                // 1. Subtle adaptive dot grid.
                if vw > 0.0 && vh > 0.0 && view.zoom > 0.0 {
                    let grid_step = grid_spacing(view.zoom, vw, vh);
                    let (left, top) = view.to_canvas((0.0, 0.0));
                    let (right, bottom) = view.to_canvas((vw, vh));
                    let dot_color = paint_colors.border_strong.opacity(0.45);
                    let dot_sz = px(2.0);
                    let xs = grid_marks(left, right, grid_step);
                    let ys = grid_marks(top, bottom, grid_step);
                    for &gx in &xs {
                        for &gy in &ys {
                            let (vx, vy) = view.to_view((gx, gy));
                            window.paint_quad(fill(
                                Bounds::new(at(origin, (vx - 1.0, vy - 1.0)), size(dot_sz, dot_sz)),
                                dot_color,
                            ));
                        }
                    }
                }

                let visible = (vw > 0.0 && vh > 0.0).then(|| RectF::new(0.0, 0.0, vw, vh).pad(80.0));

                // 2. Shapes.
                for shape in paint_shapes.iter().filter(|s| !s.hidden) {
                    if visible.is_some_and(|vis| !vis.intersects(&view.rect_to_view(&shape_bounds(shape)))) {
                        continue;
                    }
                    let faded = paint_erasing_shapes.contains(&shape.key);
                    paint_shape(shape, &view, origin, &paint_colors, faded, window);
                }

                // 3. Links.
                for link in paint_links.iter() {
                    let (Some(from), Some(to)) = (
                        paint_shapes
                            .iter()
                            .find(|s| s.key == link.from && !s.hidden),
                        paint_shapes.iter().find(|s| s.key == link.to && !s.hidden),
                    ) else {
                        continue;
                    };
                    if visible.is_some_and(|vis| {
                        !vis.intersects(&view.rect_to_view(&shape_bounds(from).union(&shape_bounds(to))))
                    }) {
                        continue;
                    }
                    let pts: Vec<(f32, f32)> =
                        route_link(&shape_rect(from), &shape_rect(to), link.elbow)
                            .into_iter()
                            .map(|p| view.to_view(p))
                            .collect();
                    let selected = paint_sel_link.as_deref() == Some(link.key.as_str());
                    let faded = paint_erasing_links.contains(&link.key)
                        || paint_erasing_shapes.contains(&link.from)
                        || paint_erasing_shapes.contains(&link.to);
                    let mut color = if selected {
                        paint_colors.accent
                    } else {
                        paint_colors.fg_muted
                    };
                    if faded {
                        color = paint_colors.danger.opacity(0.35);
                    }
                    let stroke = px((if selected { 2.5 } else { 1.8 } * view.zoom).max(1.5));
                    paint_polyline(&pts, origin, stroke, color, false, window);
                    if pts.len() >= 2 {
                        paint_arrowhead(
                            pts[pts.len() - 2],
                            pts[pts.len() - 1],
                            origin,
                            stroke,
                            color,
                            window,
                        );
                    }
                    if selected && pts.len() >= 2 {
                        for ep in [pts[0], *pts.last().unwrap()] {
                            paint_handle_dot(origin, ep, &paint_colors, window);
                        }
                    }
                }

                // 4. Live drawing previews.
                match &paint_gesture {
                    Gesture::DrawingShape {
                        tool,
                        from,
                        to,
                        shift,
                    } => {
                        let preview =
                            preview_shape(*tool, *from, *to, *shift, paint_hue, paint_width);
                        if let Some(shape) = preview {
                            paint_shape(&shape, &view, origin, &paint_colors, false, window);
                        }
                    }
                    Gesture::DrawingArrow {
                        from_shape,
                        from,
                        to,
                        hover_shape,
                        shift,
                    } => {
                        if let Some(src_key) = from_shape
                            && let Some(src) = paint_shapes.iter().find(|s| s.key == *src_key)
                        {
                            paint_connect_halo(
                                &view.rect_to_view(&shape_rect(src)),
                                origin,
                                paint_colors.accent.opacity(0.55),
                                window,
                            );
                        }
                        if let (Some(src_key), Some(dst_key)) = (from_shape, hover_shape)
                            && let (Some(src), Some(dst)) = (
                                paint_shapes.iter().find(|s| s.key == *src_key),
                                paint_shapes.iter().find(|s| s.key == *dst_key),
                            )
                        {
                            paint_connect_halo(
                                &view.rect_to_view(&shape_rect(dst)),
                                origin,
                                paint_colors.accent,
                                window,
                            );
                            let pts: Vec<(f32, f32)> =
                                route_link(&shape_rect(src), &shape_rect(dst), false)
                                    .into_iter()
                                    .map(|p| view.to_view(p))
                                    .collect();
                            let sw = px((2.2 * view.zoom).max(1.8));
                            paint_polyline(&pts, origin, sw, paint_colors.accent, false, window);
                            if pts.len() >= 2 {
                                paint_arrowhead(
                                    pts[0],
                                    pts[1],
                                    origin,
                                    sw,
                                    paint_colors.accent,
                                    window,
                                );
                            }
                        } else {
                            let end = if *shift { snap_45(*from, *to) } else { *to };
                            let a = view.to_view(*from);
                            let b = view.to_view(end);
                            let color = paint_colors.chart[paint_hue % 8];
                            let sw = px((paint_width * view.zoom).max(1.5));
                            paint_polyline(&[a, b], origin, sw, color, false, window);
                            if dist(a, b) > 3.0 {
                                paint_arrowhead(a, b, origin, sw, color, window);
                            }
                        }
                    }
                    Gesture::DrawingStroke { points } if points.len() >= 2 => {
                        let pts: Vec<(f32, f32)> =
                            points.iter().map(|p| view.to_view(*p)).collect();
                        let color = paint_colors.chart[paint_hue % 8];
                        let sw = px((paint_width * view.zoom).max(1.5));
                        paint_polyline(&pts, origin, sw, color, false, window);
                    }
                    Gesture::Marquee { from, to, .. } => {
                        let r = view.rect_to_view(&RectF::from_points(*from, *to));
                        window.paint_quad(
                            fill(quad(origin, &r), paint_colors.accent.opacity(0.10))
                                .border_widths(px(1.0))
                                .border_color(paint_colors.accent.opacity(0.8)),
                        );
                    }
                    _ => {}
                }

                // 5. Alignment snap guides.
                for guide in &paint_guides {
                    let (a, b) = match guide {
                        Guide::Vertical(x) => {
                            let vx = view.to_view((*x, 0.0)).0;
                            ((vx, 0.0), (vx, vh))
                        }
                        Guide::Horizontal(y) => {
                            let vy = view.to_view((0.0, *y)).1;
                            ((0.0, vy), (vw, vy))
                        }
                    };
                    paint_polyline(
                        &[a, b],
                        origin,
                        px(1.0),
                        paint_colors.accent.opacity(0.85),
                        false,
                        window,
                    );
                }

                // 6. Selection outline & handles (hidden during marquee or inline editing of the same item).
                let show_selection = !paint_sel_shapes.is_empty()
                    && !matches!(paint_gesture, Gesture::Marquee { .. });
                if show_selection {
                    if paint_sel_shapes.len() == 1
                        && let Some(shape) =
                            paint_shapes.iter().find(|s| s.key == paint_sel_shapes[0])
                        && editing_target.as_ref() != Some(&EditTarget::Shape(shape.key.clone()))
                    {
                        if is_linear(&shape.kind) {
                            let (s, e) = line_endpoints(shape);
                            paint_handle_dot(origin, view.to_view(s), &paint_colors, window);
                            paint_handle_dot(origin, view.to_view(e), &paint_colors, window);
                        } else {
                            let vr = view.rect_to_view(&shape_rect(shape));
                            window.paint_quad(
                                fill(quad(origin, &vr), gpui::transparent_black())
                                    .border_widths(px(1.5))
                                    .border_color(paint_colors.accent),
                            );
                            for h in Handle::ALL {
                                let (sx, sy) = h.anchor();
                                let pt = (vr.x + vr.w * sx, vr.y + vr.h * sy);
                                paint_handle_square(origin, pt, &paint_colors, window);
                            }
                        }
                    } else if paint_sel_shapes.len() > 1
                        && let Some(whole) = paint_shapes
                            .iter()
                            .filter(|s| paint_sel_shapes.contains(&s.key))
                            .map(shape_rect)
                            .reduce(|a, b| a.union(&b))
                    {
                        let vr = view.rect_to_view(&whole).pad(4.0);
                        window.paint_quad(
                            fill(quad(origin, &vr), gpui::transparent_black())
                                .border_widths(px(1.5))
                                .border_color(paint_colors.accent),
                        );
                    }
                }
            },
        )
        .absolute()
        .inset_0();

        // Keep the object's typography and position while editing. Only
        // its text child changes, including for connector labels.
        let editing = editing_meta.is_some();
        let content = |target: EditTarget, text: &str| -> AnyElement {
            let Some((_, input, multiline)) =
                editing_meta.as_ref().filter(|(t, _, _)| *t == target)
            else {
                let id = match &target {
                    EditTarget::Shape(key) => format!("shape/{key}"),
                    EditTarget::Link(key) => format!("connector/{key}"),
                };
                return self.links.label(
                    id,
                    text,
                    if tool == Tool::Select && !space_pan {
                        LinkMode::Canvas
                    } else {
                        LinkMode::Display
                    },
                    cx,
                );
            };
            let multiline = *multiline;
            let edit_session = session.clone();
            let edit_change = on_change.clone();
            let back_focus = focus.clone();
            div()
                .id("wb-inline-editor")
                .debug_selector(|| "wb-inline-editor".into())
                .w_full()
                .min_w_0()
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .capture_key_down(move |ev: &KeyDownEvent, window, cx| {
                    let k = ev.keystroke.key.as_str();
                    let submit_multi =
                        multiline && k == "enter" && ev.keystroke.modifiers.secondary(cx);
                    if k == "escape" || submit_multi {
                        cx.stop_propagation();
                        edit_session.update(cx, |s, cx| {
                            s.commit_edit(&edit_change, window, cx);
                        });
                        window.focus(&back_focus, cx);
                    }
                })
                .on_key_down(super::plugin_ui::plugin_typing(input.clone()))
                .child(input.clone())
                .into_any_element()
        };
        let mut overlays: Vec<AnyElement> = Vec::new();
        let base_font = 14.0 * view.zoom;
        let overlay_visible = (f32::from(bounds.size.width) > 0.0
            && f32::from(bounds.size.height) > 0.0)
            .then(|| {
                RectF::new(
                    0.0,
                    0.0,
                    f32::from(bounds.size.width),
                    f32::from(bounds.size.height),
                )
                .pad(80.0)
            });
        for shape in effective_shapes.iter().filter(|s| !s.hidden) {
            let target = EditTarget::Shape(shape.key.clone());
            let active = editing_meta.as_ref().is_some_and(|(t, _, _)| *t == target);
            if !active
                && overlay_visible
                    .is_some_and(|vis| !vis.intersects(&view.rect_to_view(&shape_bounds(shape))))
            {
                continue;
            }
            let vr = view.rect_to_view(&shape_rect(shape));
            let faded = erasing_shapes.contains(&shape.key);
            let opacity = if faded { 0.28 } else { 1.0 };
            match shape.kind.as_str() {
                "note" => {
                    let text = shape.text.as_deref().unwrap_or_default();
                    let pad = (12.0 * view.zoom).max(4.0);
                    overlays.push(
                        div()
                            .absolute()
                            .left(px(vr.x))
                            .top(px(vr.y))
                            .w(px(vr.w))
                            .h(px(vr.h))
                            .p(px(pad))
                            .overflow_hidden()
                            .opacity(opacity)
                            .text_size(px(base_font.max(6.0)))
                            .line_height(px((base_font * 1.38).max(8.0)))
                            .text_color(colors.fg)
                            .child(content(target, text))
                            .into_any_element(),
                    );
                }
                "text" => {
                    let text = shape.text.as_deref().unwrap_or_default();
                    let color = if shape.hue == 0 {
                        colors.fg
                    } else {
                        colors.chart[shape.hue % 8]
                    };
                    overlays.push(
                        div()
                            .absolute()
                            .left(px(vr.x))
                            .top(px(vr.y))
                            .w(px(vr.w.max(40.0)))
                            .min_h(px(vr.h))
                            .opacity(opacity)
                            .text_size(px((15.0 * view.zoom).max(6.0)))
                            .line_height(px((21.0 * view.zoom).max(8.0)))
                            .text_color(color)
                            .child(content(target, text))
                            .into_any_element(),
                    );
                }
                _ => {
                    let label = shape.label.as_deref().unwrap_or_default();
                    if active || !label.is_empty() {
                        overlays.push(
                            div()
                                .absolute()
                                .left(px(vr.x))
                                .top(px(vr.y))
                                .w(px(vr.w))
                                .h(px(vr.h))
                                .p(px((8.0 * view.zoom).max(2.0)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_center()
                                .overflow_hidden()
                                .opacity(opacity)
                                .text_size(px(base_font.max(6.0)))
                                .line_height(px((base_font * 1.3).max(8.0)))
                                .text_color(colors.fg)
                                .child(content(target, label))
                                .into_any_element(),
                        );
                    }
                }
            }
        }
        for link in links.iter() {
            let target = EditTarget::Link(link.key.clone());
            let active = editing_meta.as_ref().is_some_and(|(t, _, _)| *t == target);
            let label = link.label.as_deref().unwrap_or_default();
            if !active && label.is_empty() {
                continue;
            }
            let (Some(from), Some(to)) = (
                effective_shapes
                    .iter()
                    .find(|s| s.key == link.from && !s.hidden),
                effective_shapes
                    .iter()
                    .find(|s| s.key == link.to && !s.hidden),
            ) else {
                continue;
            };
            if !active
                && overlay_visible.is_some_and(|vis| {
                    !vis.intersects(&view.rect_to_view(&shape_bounds(from).union(&shape_bounds(to))))
                })
            {
                continue;
            }
            let pts: Vec<(f32, f32)> = route_link(&shape_rect(from), &shape_rect(to), link.elbow)
                .into_iter()
                .map(|p| view.to_view(p))
                .collect();
            let mid = polyline_midpoint(&pts);
            let font = (12.0 * view.zoom).max(7.0);
            overlays.push(
                div()
                    .absolute()
                    .left(px(mid.0))
                    .top(px(mid.1))
                    .size_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .when(active, |d| {
                                d.w(px((label.chars().count() as f32 * font * 0.65 + 24.)
                                    .clamp(72., 240.)))
                            })
                            .px(px((6.0 * view.zoom).max(3.0)))
                            .py(px((2.0 * view.zoom).max(1.0)))
                            .rounded(border_radius)
                            .bg(colors.surface)
                            .shadow(shadow.clone())
                            .text_size(px(font))
                            .text_color(colors.fg)
                            .child(content(target, label)),
                    )
                    .into_any_element(),
            );
        }

        let tool_btn = |t: Tool, glyph: Option<IconName>| {
            let active = tool == t;
            let s = session.clone();
            let back = focus.clone();
            let btn_id = SharedString::from(format!("wb-tool-{}", t.id()));
            let selector = format!("wb-tool/{}", t.id());
            let fg = if active { colors.accent } else { colors.fg };
            let icon_el: AnyElement = match glyph {
                Some(name) => Icon::new(name)
                    .size(IconSize::Sm)
                    .color(fg)
                    .into_any_element(),
                None => diamond_icon(fg),
            };
            div()
                .id(btn_id)
                .debug_selector(move || selector)
                .flex()
                .items_center()
                .justify_center()
                .flex_none()
                .size(if compact_bar { px(40.) } else { px(28.) })
                .rounded_md()
                .cursor_pointer()
                .tooltip(Tooltip::text(t.tip()))
                .when(active, |d| d.bg(colors.accent.opacity(0.18)))
                .when(!active, |d| d.hover(|h| h.bg(colors.hover)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| {
                    s.update(cx, |s, cx| {
                        s.tool = t;
                        cx.notify();
                    });
                    window.focus(&back, cx);
                })
                .child(icon_el)
                .into_any_element()
        };

        let divider = || {
            div()
                .w(px(1.))
                .h(px(18.))
                .mx_0p5()
                .bg(colors.border)
                .into_any_element()
        };

        let lock_btn = {
            let s = session.clone();
            let back = focus.clone();
            let fg = if locked {
                colors.accent
            } else {
                colors.fg_muted
            };
            div()
                .id("wb-tool-lock")
                .debug_selector(|| "wb-tool/lock".into())
                .flex()
                .items_center()
                .justify_center()
                .flex_none()
                .size(if compact_bar { px(40.) } else { px(28.) })
                .rounded_md()
                .cursor_pointer()
                .tooltip(Tooltip::text(if locked {
                    "Tool locked — click to auto-return to Select (Q)"
                } else {
                    "Keep selected tool active after drawing (Q)"
                }))
                .when(locked, |d| d.bg(colors.accent.opacity(0.18)))
                .when(!locked, |d| d.hover(|h| h.bg(colors.hover)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| {
                    s.update(cx, |s, cx| {
                        s.locked = !s.locked;
                        cx.notify();
                    });
                    window.focus(&back, cx);
                })
                .child(
                    Icon::new(if locked {
                        IconName::Lock
                    } else {
                        IconName::LockOpen
                    })
                    .size(IconSize::Sm)
                    .color(fg),
                )
        };

        let dock_bottom = if compact_bar { px(64.) } else { px(12.) };
        let style_bottom = if compact_bar { px(118.) } else { px(54.) };
        let bottom_dock = div()
            .absolute()
            .bottom(dock_bottom)
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .id("wb-tools")
                    .max_w_full()
                    .min_w_0()
                    .overflow_x_scroll()
                    .on_scroll(|_, _, cx| cx.stop_propagation())
                    .flex()
                    .items_center()
                    .gap_0p5()
                    .px_1p5()
                    .py_1()
                    .rounded(border_radius)
                    .bg(colors.surface)
                    .shadow(shadow.clone())
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(tool_btn(Tool::Select, Some(IconName::MousePointer2)))
                    .child(tool_btn(Tool::Hand, Some(IconName::Hand)))
                    .child(divider())
                    .child(tool_btn(Tool::Note, Some(IconName::StickyNote)))
                    .child(tool_btn(Tool::Rect, Some(IconName::Square)))
                    .child(tool_btn(Tool::Diamond, None))
                    .child(tool_btn(Tool::Ellipse, Some(IconName::Circle)))
                    .child(tool_btn(Tool::Arrow, Some(IconName::MoveUpRight)))
                    .child(tool_btn(Tool::Line, Some(IconName::Minus)))
                    .child(tool_btn(Tool::Draw, Some(IconName::Pencil)))
                    .child(tool_btn(Tool::Text, Some(IconName::Type)))
                    .child(tool_btn(Tool::Eraser, Some(IconName::Eraser)))
                    .child(divider())
                    .child(lock_btn),
            );

        // Contextual Style Bar: only shown when drawing or when shapes/links are selected.
        let has_sel_shapes = !selected_shapes.is_empty();
        let has_sel_link = selected_link.is_some();
        let show_style = has_sel_shapes || has_sel_link || tool.is_drawing();
        let show_colors = has_sel_shapes || tool.is_drawing();
        let show_widths = tool.shows_stroke_width()
            || selected_shapes.iter().any(|k| {
                effective_shapes
                    .iter()
                    .find(|s| s.key == *k)
                    .is_some_and(|s| !matches!(s.kind.as_str(), "note" | "text"))
            });

        let style_bar = show_style.then(|| {
            let mut bar = div()
                .id("wb-styles")
                .max_w_full()
                .min_w_0()
                .overflow_x_scroll()
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .flex()
                .items_center()
                .gap_1()
                .px_2()
                .py_1()
                .rounded(border_radius)
                .bg(colors.surface)
                .shadow(shadow.clone())
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

            if show_colors {
                for (i, &swatch) in colors.chart.iter().enumerate() {
                    let active = active_hue % 8 == i;
                    let s = session.clone();
                    let cb = on_change.clone();
                    let back = focus.clone();
                    bar = bar.child(
                        div()
                            .id(SharedString::from(format!("wb-hue-{i}")))
                            .debug_selector(move || format!("wb-hue/{i}"))
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_none()
                            .size(if compact_bar { px(32.) } else { px(22.) })
                            .rounded_full()
                            .cursor_pointer()
                            .tooltip(Tooltip::text(HUE_NAMES[i]))
                            .when(active, |d| d.border_1().border_color(colors.fg))
                            .on_click(move |_, window, cx| {
                                s.update(cx, |s, cx| s.set_hue(i, &cb, window, cx));
                                window.focus(&back, cx);
                            })
                            .child(div().size(px(14.)).rounded_full().bg(swatch)),
                    );
                }
            }

            if show_widths {
                if show_colors {
                    bar = bar.child(divider());
                }
                for (label, w) in [("S", 2.0_f32), ("M", 3.5_f32), ("L", 6.0_f32)] {
                    let active = (active_width - w).abs() < 0.7;
                    let s = session.clone();
                    let cb = on_change.clone();
                    let back = focus.clone();
                    bar = bar.child(
                        div()
                            .id(SharedString::from(format!("wb-width-{label}")))
                            .flex()
                            .items_center()
                            .justify_center()
                            .px_1p5()
                            .flex_none()
                            .h(if compact_bar { px(32.) } else { px(22.) })
                            .rounded_sm()
                            .cursor_pointer()
                            .text_size(px(11.))
                            .text_color(if active {
                                colors.accent
                            } else {
                                colors.fg_muted
                            })
                            .when(active, |d| d.bg(colors.accent.opacity(0.16)))
                            .when(!active, |d| d.hover(|h| h.bg(colors.hover)))
                            .on_click(move |_, window, cx| {
                                s.update(cx, |s, cx| s.set_stroke_width(w, &cb, window, cx));
                                window.focus(&back, cx);
                            })
                            .child(label),
                    );
                }
            }

            if has_sel_link {
                let is_elbow = selected_link
                    .as_deref()
                    .and_then(|k| links.iter().find(|l| l.key == k))
                    .is_some_and(|l| l.elbow);
                let s = session.clone();
                let cb = on_change.clone();
                let back = focus.clone();
                bar = bar.child(
                    div()
                        .id("wb-link-elbow")
                        .debug_selector(|| "wb-link-elbow".into())
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .h(px(24.))
                        .rounded_sm()
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(if is_elbow { colors.accent } else { colors.fg })
                        .when(is_elbow, |d| d.bg(colors.accent.opacity(0.16)))
                        .hover(|h| h.bg(colors.hover))
                        .tooltip(Tooltip::text("Toggle straight / elbow connector"))
                        .on_click(move |_, window, cx| {
                            s.update(cx, |s, cx| s.toggle_link_elbow(&cb, window, cx));
                            window.focus(&back, cx);
                        })
                        .child(
                            Icon::new(IconName::CornerDownRight)
                                .size(IconSize::Sm)
                                .color(if is_elbow {
                                    colors.accent
                                } else {
                                    colors.fg_muted
                                }),
                        )
                        .child(if is_elbow { "Elbow" } else { "Straight" }),
                );
            }

            if has_sel_shapes || has_sel_link {
                bar = bar.child(divider());
                if has_sel_shapes {
                    let dup_s = session.clone();
                    let dup_cb = on_change.clone();
                    let dup_back = focus.clone();
                    let front_s = session.clone();
                    let front_cb = on_change.clone();
                    let front_back = focus.clone();
                    let back_s = session.clone();
                    let back_cb = on_change.clone();
                    let back_focus = focus.clone();
                    bar = bar
                        .child(small_action(
                            compact_bar,
                            "wb-duplicate",
                            "Duplicate (Ctrl+D)",
                            IconName::Copy,
                            colors.fg,
                            colors.hover,
                            move |window, cx| {
                                dup_s
                                    .update(cx, |s, cx| s.duplicate_selection(&dup_cb, window, cx));
                                window.focus(&dup_back, cx);
                            },
                        ))
                        .child(small_action(
                            compact_bar,
                            "wb-front",
                            "Bring to front (])",
                            IconName::ArrowUp,
                            colors.fg,
                            colors.hover,
                            move |window, cx| {
                                front_s.update(cx, |s, cx| {
                                    s.reorder_selection(true, &front_cb, window, cx)
                                });
                                window.focus(&front_back, cx);
                            },
                        ))
                        .child(small_action(
                            compact_bar,
                            "wb-back",
                            "Send to back ([)",
                            IconName::ArrowDown,
                            colors.fg,
                            colors.hover,
                            move |window, cx| {
                                back_s.update(cx, |s, cx| {
                                    s.reorder_selection(false, &back_cb, window, cx)
                                });
                                window.focus(&back_focus, cx);
                            },
                        ));
                }
                let del_s = session.clone();
                let del_cb = on_change.clone();
                let del_back = focus.clone();
                bar = bar.child(small_action(
                    compact_bar,
                    "wb-delete",
                    "Delete (Del)",
                    IconName::Trash,
                    colors.danger,
                    colors.hover,
                    move |window, cx| {
                        del_s.update(cx, |s, cx| s.delete_selection(&del_cb, window, cx));
                        window.focus(&del_back, cx);
                    },
                ));
            }

            div()
                .absolute()
                .bottom(style_bottom)
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(bar)
        });

        // Bottom-Left Undo / Redo Pill.
        let undo_pill = {
            let us = session.clone();
            let ucb = on_change.clone();
            let uback = focus.clone();
            let rs = session.clone();
            let rcb = on_change.clone();
            let rback = focus.clone();
            div()
                .absolute()
                .bottom_3()
                .left_3()
                .flex()
                .items_center()
                .gap_0p5()
                .p_1()
                .rounded(border_radius)
                .bg(colors.surface)
                .shadow(shadow.clone())
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(small_action(
                    compact_bar,
                    "wb-undo",
                    "Undo (Ctrl+Z)",
                    IconName::Undo2,
                    if can_undo {
                        colors.fg
                    } else {
                        colors.fg_disabled
                    },
                    colors.hover,
                    move |window, cx| {
                        us.update(cx, |s, cx| s.undo(&ucb, window, cx));
                        window.focus(&uback, cx);
                    },
                ))
                .child(small_action(
                    compact_bar,
                    "wb-redo",
                    "Redo (Ctrl+Shift+Z)",
                    IconName::Redo2,
                    if can_redo {
                        colors.fg
                    } else {
                        colors.fg_disabled
                    },
                    colors.hover,
                    move |window, cx| {
                        rs.update(cx, |s, cx| s.redo(&rcb, window, cx));
                        window.focus(&rback, cx);
                    },
                ))
        };

        // Bottom-Right Zoom Pill.
        let zoom_pill = {
            let zo = session.clone();
            let zr = session.clone();
            let zi = session.clone();
            let zf = session.clone();
            let pct = format!("{}%", (view.zoom * 100.0).round() as i32);
            let center = (
                f32::from(bounds.size.width) * 0.5,
                f32::from(bounds.size.height) * 0.5,
            );
            div()
                .absolute()
                .bottom_3()
                .right_3()
                .flex()
                .items_center()
                .gap_0p5()
                .p_1()
                .rounded(border_radius)
                .bg(colors.surface)
                .shadow(shadow)
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(small_action(
                    compact_bar,
                    "wb-zoom-out",
                    "Zoom out (Ctrl+-)",
                    IconName::ZoomOut,
                    colors.fg,
                    colors.hover,
                    move |_, cx| {
                        zo.update(cx, |s, cx| {
                            s.view = s.view.zoomed_about(0.8, center);
                            cx.notify();
                        });
                    },
                ))
                .child(
                    div()
                        .id("wb-zoom-reset")
                        .debug_selector(|| "wb-zoom-reset".into())
                        .px_1p5()
                        .h(px(24.))
                        .flex()
                        .items_center()
                        .rounded_sm()
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(colors.fg)
                        .hover(|h| h.bg(colors.hover))
                        .tooltip(Tooltip::text("Reset zoom to 100% (Ctrl+0)"))
                        .on_click(move |_, _, cx| {
                            zr.update(cx, |s, cx| {
                                s.view = s.view.zoomed_about(1.0 / s.view.zoom, center);
                                cx.notify();
                            });
                        })
                        .child(pct),
                )
                .child(small_action(
                    compact_bar,
                    "wb-zoom-in",
                    "Zoom in (Ctrl++)",
                    IconName::ZoomIn,
                    colors.fg,
                    colors.hover,
                    move |_, cx| {
                        zi.update(cx, |s, cx| {
                            s.view = s.view.zoomed_about(1.25, center);
                            cx.notify();
                        });
                    },
                ))
                .child(small_action(
                    compact_bar,
                    "wb-zoom-fit",
                    "Fit all shapes (Shift+1)",
                    IconName::Maximize2,
                    colors.fg,
                    colors.hover,
                    move |_, cx| {
                        zf.update(cx, |s, cx| {
                            s.fit_all();
                            cx.notify();
                        });
                    },
                ))
        };

        let kd_s = session.clone();
        let kd_cb = on_change.clone();
        let ku_s = session.clone();
        let md_l_s = session.clone();
        let md_l_cb = on_change.clone();
        let md_m_s = session.clone();
        let md_m_cb = on_change.clone();
        let mm_s = session.clone();
        let pinch_s = session.clone();
        let sc_s = session;

        div()
            .id(id)
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(colors.sunken)
            .cursor(cursor)
            .track_focus(&focus)
            .on_key_down(move |ev, window, cx| {
                kd_s.update(cx, |s, cx| s.handle_key_down(ev, &kd_cb, window, cx));
            })
            .on_key_up(move |ev, _, cx| {
                ku_s.update(cx, |s, cx| s.handle_key_up(ev, cx));
            })
            .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                md_l_s.update(cx, |s, cx| s.handle_mouse_down(ev, &md_l_cb, window, cx));
            })
            .on_mouse_down(MouseButton::Middle, move |ev, window, cx| {
                md_m_s.update(cx, |s, cx| s.handle_mouse_down(ev, &md_m_cb, window, cx));
            })
            .on_mouse_move(move |ev, _, cx| {
                mm_s.update(cx, |s, cx| s.handle_mouse_move(ev, cx));
            })
            .on_pinch(move |ev, _, cx| {
                pinch_s.update(cx, |s, cx| {
                    let local = ev.position - s.bounds.origin;
                    let about = (f32::from(local.x), f32::from(local.y));
                    s.view = s.view.zoomed_about((1.0 + ev.delta).max(0.2), about);
                    cx.stop_propagation();
                    cx.notify();
                });
            })
            .on_scroll(move |ev, window, cx| {
                sc_s.update(cx, |s, cx| {
                    let delta = match ev.delta {
                        ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
                        ScrollDelta::Lines(l) => {
                            let lh = f32::from(window.line_height());
                            (l.x * lh, l.y * lh)
                        }
                    };
                    if delta == (0.0, 0.0) {
                        return;
                    }
                    let local = ev.position - s.bounds.origin;
                    let about = (f32::from(local.x), f32::from(local.y));
                    if ev.modifiers.platform || ev.modifiers.control {
                        s.view = s.view.zoomed_about((delta.1 / 240.0).exp(), about);
                    } else {
                        s.view = s.view.panned(delta);
                    }
                    cx.stop_propagation();
                    cx.notify();
                });
            })
            .child(painted)
            .children(overlays)
            .when(!editing, |d| {
                d.child(bottom_dock)
                    .children(style_bar)
                    .child(undo_pill)
                    .child(zoom_pill)
            })
    }
}

fn small_action(
    compact: bool,
    id: &'static str,
    tip: &'static str,
    glyph: IconName,
    color: Hsla,
    hover: Hsla,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .flex()
        .items_center()
        .justify_center()
        .flex_none()
        .size(if compact { px(34.) } else { px(24.) })
        .rounded_sm()
        .cursor_pointer()
        .tooltip(Tooltip::text(tip))
        .hover(move |h| h.bg(hover))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(Icon::new(glyph).size(IconSize::Sm).color(color))
        .into_any_element()
}

fn diamond_icon(color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let cx = f32::from(bounds.origin.x + bounds.size.width * 0.5);
            let cy = f32::from(bounds.origin.y + bounds.size.height * 0.5);
            let r = 5.6;
            let pts = [(cx, cy - r), (cx + r, cy), (cx, cy + r), (cx - r, cy)];
            let mut path = PathBuilder::stroke(px(1.4));
            path.move_to(point(px(pts[0].0), px(pts[0].1)));
            for &(x, y) in &pts[1..] {
                path.line_to(point(px(x), px(y)));
            }
            path.close();
            if let Ok(built) = path.build() {
                window.paint_path(built, color);
            }
        },
    )
    .size(px(15.))
    .into_any_element()
}

// --- Geometry, Hit-Testing, Routing & Painting Helpers ---

fn shape_rect(s: &WhiteboardShapeSpec) -> RectF {
    RectF::new(s.x, s.y, s.w, s.h)
}

fn content_bounds(shapes: &[WhiteboardShapeSpec]) -> Option<RectF> {
    shapes
        .iter()
        .filter(|s| !s.hidden)
        .map(shape_rect)
        .reduce(|a, b| a.union(&b))
}

fn is_linear(kind: &str) -> bool {
    matches!(kind, "line" | "arrow")
}

fn line_endpoints(s: &WhiteboardShapeSpec) -> ((f32, f32), (f32, f32)) {
    let r = shape_rect(s);
    match s.corner.as_deref().unwrap_or("br") {
        "tl" | "top_left" => ((r.right(), r.bottom()), (r.x, r.y)),
        "tr" | "top_right" => ((r.x, r.bottom()), (r.right(), r.y)),
        "bl" | "bottom_left" => ((r.right(), r.y), (r.x, r.bottom())),
        _ => ((r.x, r.y), (r.right(), r.bottom())),
    }
}

fn set_line_endpoints(s: &mut WhiteboardShapeSpec, start: (f32, f32), end: (f32, f32)) {
    s.x = start.0.min(end.0);
    s.y = start.1.min(end.1);
    s.w = (end.0 - start.0).abs();
    s.h = (end.1 - start.1).abs();
    s.corner = Some(
        match (end.0 >= start.0, end.1 >= start.1) {
            (true, true) => "br",
            (true, false) => "tr",
            (false, true) => "bl",
            (false, false) => "tl",
        }
        .into(),
    );
}

fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
}

fn dist_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len2 = dx * dx + dy * dy;
    if len2 <= 1e-6 {
        return dist(p, a);
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0);
    dist(p, (a.0 + dx * t, a.1 + dy * t))
}

fn hit_handle(vr: &RectF, view_pt: (f32, f32)) -> Option<Handle> {
    Handle::ALL.into_iter().find(|h| {
        let (sx, sy) = h.anchor();
        let hp = (vr.x + vr.w * sx, vr.y + vr.h * sy);
        (view_pt.0 - hp.0).abs() <= 7.0 && (view_pt.1 - hp.1).abs() <= 7.0
    })
}

fn hit_shape(shapes: &[WhiteboardShapeSpec], at: (f32, f32), reach: f32) -> Option<usize> {
    shapes.iter().rposition(|s| {
        if s.hidden || s.locked {
            return false;
        }
        match s.kind.as_str() {
            "line" | "arrow" => {
                let (a, b) = line_endpoints(s);
                let tol = reach.max(s.width.unwrap_or(2.5) * 0.6);
                dist_to_segment(at, a, b) <= tol
            }
            "path" => {
                let tol = reach.max(s.width.unwrap_or(2.5) * 0.6);
                s.points.windows(2).any(|seg| {
                    let a = (s.x + seg[0].0, s.y + seg[0].1);
                    let b = (s.x + seg[1].0, s.y + seg[1].1);
                    dist_to_segment(at, a, b) <= tol
                })
            }
            "diamond" => {
                let r = shape_rect(s);
                let (cx, cy) = r.center();
                let rx = (r.w * 0.5 + reach).max(1.0);
                let ry = (r.h * 0.5 + reach).max(1.0);
                (at.0 - cx).abs() / rx + (at.1 - cy).abs() / ry <= 1.0
            }
            "ellipse" => {
                let r = shape_rect(s);
                let (cx, cy) = r.center();
                let rx = (r.w * 0.5 + reach).max(1.0);
                let ry = (r.h * 0.5 + reach).max(1.0);
                ((at.0 - cx) / rx).powi(2) + ((at.1 - cy) / ry).powi(2) <= 1.0
            }
            _ => shape_rect(s).pad(reach).contains(at),
        }
    })
}

fn hit_connectable(shapes: &[WhiteboardShapeSpec], at: (f32, f32), reach: f32) -> Option<usize> {
    shapes.iter().rposition(|s| {
        !s.hidden
            && !s.locked
            && !matches!(s.kind.as_str(), "line" | "arrow" | "path")
            && shape_rect(s).pad(reach).contains(at)
    })
}

fn hit_link(
    shapes: &[WhiteboardShapeSpec],
    links: &[WhiteboardLinkSpec],
    at: (f32, f32),
    reach: f32,
) -> Option<String> {
    links.iter().rev().find_map(|link| {
        let from = shapes.iter().find(|s| s.key == link.from && !s.hidden)?;
        let to = shapes.iter().find(|s| s.key == link.to && !s.hidden)?;
        let pts = route_link(&shape_rect(from), &shape_rect(to), link.elbow);
        pts.windows(2)
            .any(|seg| dist_to_segment(at, seg[0], seg[1]) <= reach)
            .then(|| link.key.clone())
    })
}

fn mark_erase(
    board: &WhiteboardBoardSpec,
    at: (f32, f32),
    reach: f32,
    shapes: &mut HashSet<String>,
    links: &mut HashSet<String>,
) {
    if let Some(ix) = hit_shape(&board.shapes, at, reach) {
        shapes.insert(board.shapes[ix].key.clone());
    }
    if let Some(link) = hit_link(&board.shapes, &board.links, at, reach) {
        links.insert(link);
    }
}

fn mark_erase_sweep(
    board: &WhiteboardBoardSpec,
    from: (f32, f32),
    to: (f32, f32),
    reach: f32,
    shapes: &mut HashSet<String>,
    links: &mut HashSet<String>,
) {
    let d = dist(from, to);
    let step = (reach * 0.75).max(2.0);
    let steps = ((d / step).ceil() as usize).clamp(1, 64);
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let p = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
        mark_erase(board, p, reach, shapes, links);
    }
}

fn route_link(from: &RectF, to: &RectF, elbow: bool) -> Vec<(f32, f32)> {
    let (a, b) = (from.center(), to.center());
    let across = (b.0 - a.0).abs() >= (b.1 - a.1).abs();
    let (exit, entry) = match (across, b.0 >= a.0, b.1 >= a.1) {
        (true, true, _) => ((from.right(), a.1), (to.x, b.1)),
        (true, false, _) => ((from.x, a.1), (to.right(), b.1)),
        (false, _, true) => ((a.0, from.bottom()), (b.0, to.y)),
        (false, _, false) => ((a.0, from.y), (b.0, to.bottom())),
    };
    if !elbow {
        vec![exit, entry]
    } else if across {
        let mid = (exit.0 + entry.0) * 0.5;
        vec![exit, (mid, exit.1), (mid, entry.1), entry]
    } else {
        let mid = (exit.1 + entry.1) * 0.5;
        vec![exit, (exit.0, mid), (entry.0, mid), entry]
    }
}

fn polyline_midpoint(pts: &[(f32, f32)]) -> (f32, f32) {
    let total: f32 = pts.windows(2).map(|w| dist(w[0], w[1])).sum();
    let mut rem = total * 0.5;
    for seg in pts.windows(2) {
        let d = dist(seg[0], seg[1]);
        if rem <= d && d > 0.0 {
            let t = rem / d;
            return (
                seg[0].0 + (seg[1].0 - seg[0].0) * t,
                seg[0].1 + (seg[1].1 - seg[0].1) * t,
            );
        }
        rem -= d;
    }
    pts.last().copied().unwrap_or((0.0, 0.0))
}

fn snap_rect(moving: &RectF, others: &[RectF], reach: f32) -> ((f32, f32), Vec<Guide>) {
    let lines = |r: &RectF| {
        (
            [r.x, r.x + r.w * 0.5, r.right()],
            [r.y, r.y + r.h * 0.5, r.bottom()],
        )
    };
    let (xs, ys) = lines(moving);
    let best = |mine: [f32; 3], theirs: Vec<f32>| {
        mine.iter()
            .flat_map(|m| theirs.iter().map(move |t| (t - m, *t)))
            .filter(|(gap, _)| gap.abs() <= reach)
            .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
    };
    let bx = best(xs, others.iter().flat_map(|r| lines(r).0).collect());
    let by = best(ys, others.iter().flat_map(|r| lines(r).1).collect());
    let mut guides = Vec::new();
    if let Some((_, x)) = bx {
        guides.push(Guide::Vertical(x));
    }
    if let Some((_, y)) = by {
        guides.push(Guide::Horizontal(y));
    }
    (
        (bx.map_or(0.0, |(g, _)| g), by.map_or(0.0, |(g, _)| g)),
        guides,
    )
}

fn constrain_square(from: (f32, f32), to: (f32, f32)) -> (f32, f32) {
    let side = (to.0 - from.0).abs().max((to.1 - from.1).abs());
    (
        from.0 + side.copysign(to.0 - from.0),
        from.1 + side.copysign(to.1 - from.1),
    )
}

fn snap_45(from: (f32, f32), to: (f32, f32)) -> (f32, f32) {
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let r = (dx * dx + dy * dy).sqrt();
    if r < 1e-3 {
        return to;
    }
    let step = std::f32::consts::FRAC_PI_4;
    let angle = (dy.atan2(dx) / step).round() * step;
    (from.0 + r * angle.cos(), from.1 + r * angle.sin())
}

fn simplify_path(points: &[(f32, f32)], epsilon: f32) -> Vec<(f32, f32)> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let first = points[0];
    let last = *points.last().unwrap();
    let mut best_dist = 0.0_f32;
    let mut best_ix = 0;
    for (i, &p) in points.iter().enumerate().skip(1).take(points.len() - 2) {
        let d = dist_to_segment(p, first, last);
        if d > best_dist {
            best_dist = d;
            best_ix = i;
        }
    }
    if best_dist > epsilon {
        let mut left = simplify_path(&points[..=best_ix], epsilon);
        let right = simplify_path(&points[best_ix..], epsilon);
        left.pop();
        left.extend(right);
        left
    } else {
        vec![first, last]
    }
}

fn preview_shape(
    tool: Tool,
    from: (f32, f32),
    to: (f32, f32),
    shift: bool,
    hue: usize,
    width: f32,
) -> Option<WhiteboardShapeSpec> {
    match tool {
        Tool::Note | Tool::Rect | Tool::Diamond | Tool::Ellipse => {
            let to = if shift && tool != Tool::Note {
                constrain_square(from, to)
            } else {
                to
            };
            let r = RectF::from_points(from, to);
            let kind = match tool {
                Tool::Note => "note",
                Tool::Diamond => "diamond",
                Tool::Ellipse => "ellipse",
                _ => "rect",
            };
            Some(WhiteboardShapeSpec {
                key: "+preview".into(),
                kind: kind.into(),
                x: r.x,
                y: r.y,
                w: r.w.max(2.0),
                h: r.h.max(2.0),
                hue,
                width: Some(width),
                ..Default::default()
            })
        }
        Tool::Line => {
            let end = if shift { snap_45(from, to) } else { to };
            let mut s = WhiteboardShapeSpec {
                key: "+preview".into(),
                kind: "line".into(),
                hue,
                width: Some(width),
                ..Default::default()
            };
            set_line_endpoints(&mut s, from, end);
            Some(s)
        }
        _ => None,
    }
}

fn shape_bounds(shape: &WhiteboardShapeSpec) -> RectF {
    if is_linear(&shape.kind) {
        let (s, e) = line_endpoints(shape);
        RectF::from_points(s, e).pad(shape.width.unwrap_or(2.5) + 4.0)
    } else {
        shape_rect(shape)
    }
}

fn grid_spacing(zoom: f32, vw: f32, vh: f32) -> f32 {
    let z = zoom.max(MIN_ZOOM);
    let mut step = 24.0;
    while step * z < 24.0 {
        step *= 2.0;
    }
    while step * z > 72.0 {
        step *= 0.5;
    }
    while ((vw / (step * z)).ceil() + 2.0) * ((vh / (step * z)).ceil() + 2.0) > 1500.0 {
        step *= 2.0;
    }
    step
}

fn grid_marks(start: f32, end: f32, step: f32) -> Vec<f32> {
    let first = (start / step).floor() as i64;
    let last = (end / step).ceil() as i64;
    (first..=last).map(|i| i as f32 * step).collect()
}

fn at(origin: Point<Pixels>, (x, y): (f32, f32)) -> Point<Pixels> {
    origin + point(px(x), px(y))
}

fn quad(origin: Point<Pixels>, r: &RectF) -> Bounds<Pixels> {
    Bounds::new(at(origin, (r.x, r.y)), size(px(r.w), px(r.h)))
}

fn paint_polyline(
    pts: &[(f32, f32)],
    origin: Point<Pixels>,
    width: Pixels,
    color: Hsla,
    closed: bool,
    window: &mut Window,
) {
    if pts.len() < 2 {
        return;
    }
    let mut path = PathBuilder::stroke(width);
    path.move_to(at(origin, pts[0]));
    for &p in &pts[1..] {
        path.line_to(at(origin, p));
    }
    if closed {
        path.close();
    }
    if let Ok(built) = path.build() {
        window.paint_path(built, color);
    }
}

fn paint_fill(pts: &[(f32, f32)], origin: Point<Pixels>, color: Hsla, window: &mut Window) {
    if pts.len() < 3 {
        return;
    }
    let mut path = PathBuilder::fill();
    path.move_to(at(origin, pts[0]));
    for &p in &pts[1..] {
        path.line_to(at(origin, p));
    }
    path.close();
    if let Ok(built) = path.build() {
        window.paint_path(built, color);
    }
}

fn paint_arrowhead(
    from: (f32, f32),
    to: (f32, f32),
    origin: Point<Pixels>,
    stroke: Pixels,
    color: Hsla,
    window: &mut Window,
) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let (ux, uy) = (dx / len, dy / len);
    let reach = (f32::from(stroke) * 4.5).clamp(8.0, 18.0);
    let back = (to.0 - ux * reach, to.1 - uy * reach);
    let spread = reach * 0.48;
    paint_fill(
        &[
            to,
            (back.0 - uy * spread, back.1 + ux * spread),
            (back.0 + uy * spread, back.1 - ux * spread),
        ],
        origin,
        color,
        window,
    );
}

fn paint_shape(
    shape: &WhiteboardShapeSpec,
    view: &Viewport,
    origin: Point<Pixels>,
    palette: &Palette,
    faded: bool,
    window: &mut Window,
) {
    let base = palette.chart[shape.hue % 8];
    let ink = if faded { base.opacity(0.28) } else { base };
    let wash = if faded {
        base.opacity(0.06)
    } else {
        base.opacity(0.14)
    };
    let vr = view.rect_to_view(&shape_rect(shape));
    let stroke = px((shape.width.unwrap_or(2.2) * view.zoom).max(1.2));

    match shape.kind.as_str() {
        "note" => {
            let corner = px((10.0 * view.zoom).clamp(3.0, 16.0));
            window.paint_quad(
                fill(
                    quad(origin, &vr),
                    base.opacity(if faded { 0.08 } else { 0.20 }),
                )
                .corner_radii(corner),
            );
        }
        "rect" => {
            let corner = px((8.0 * view.zoom).clamp(2.0, 14.0));
            window.paint_quad(
                fill(quad(origin, &vr), wash)
                    .corner_radii(corner)
                    .border_widths(stroke)
                    .border_color(ink),
            );
        }
        "diamond" => {
            let (cx, cy) = vr.center();
            let pts = [(cx, vr.y), (vr.right(), cy), (cx, vr.bottom()), (vr.x, cy)];
            paint_fill(&pts, origin, wash, window);
            paint_polyline(&pts, origin, stroke, ink, true, window);
        }
        "ellipse" | "polygon" => {
            let sides = if shape.kind == "polygon" {
                shape.sides.unwrap_or(6).max(3)
            } else {
                56
            };
            let (cx, cy) = vr.center();
            let (rx, ry) = (vr.w * 0.5, vr.h * 0.5);
            let pts: Vec<(f32, f32)> = (0..sides)
                .map(|i| {
                    let a = std::f32::consts::TAU * (i as f32) / (sides as f32)
                        - std::f32::consts::FRAC_PI_2;
                    (cx + rx * a.cos(), cy + ry * a.sin())
                })
                .collect();
            paint_fill(&pts, origin, wash, window);
            paint_polyline(&pts, origin, stroke, ink, true, window);
        }
        "line" | "arrow" => {
            let (s, e) = line_endpoints(shape);
            let a = view.to_view(s);
            let b = view.to_view(e);
            paint_polyline(&[a, b], origin, stroke, ink, false, window);
            if shape.kind == "arrow" && dist(a, b) > 2.0 {
                paint_arrowhead(a, b, origin, stroke, ink, window);
            }
        }
        "path" => {
            let pts: Vec<(f32, f32)> = shape
                .points
                .iter()
                .map(|p| view.to_view((shape.x + p.0, shape.y + p.1)))
                .collect();
            paint_polyline(&pts, origin, stroke, ink, false, window);
        }
        "text" => {}
        _ => {
            window.paint_quad(
                fill(quad(origin, &vr), wash)
                    .corner_radii(px(6.0))
                    .border_widths(stroke)
                    .border_color(ink),
            );
        }
    }
}

fn paint_connect_halo(vr: &RectF, origin: Point<Pixels>, color: Hsla, window: &mut Window) {
    let halo = vr.pad(4.0);
    window.paint_quad(
        fill(quad(origin, &halo), color.opacity(0.08))
            .corner_radii(px(10.0))
            .border_widths(px(2.0))
            .border_color(color),
    );
}

fn paint_handle_square(
    origin: Point<Pixels>,
    pt: (f32, f32),
    palette: &Palette,
    window: &mut Window,
) {
    let r = RectF::new(pt.0 - 4.0, pt.1 - 4.0, 8.0, 8.0);
    window.paint_quad(
        fill(quad(origin, &r), palette.surface)
            .corner_radii(px(2.0))
            .border_widths(px(1.5))
            .border_color(palette.accent),
    );
}

fn paint_handle_dot(origin: Point<Pixels>, pt: (f32, f32), palette: &Palette, window: &mut Window) {
    let r = RectF::new(pt.0 - 5.0, pt.1 - 5.0, 10.0, 10.0);
    window.paint_quad(
        fill(quad(origin, &r), palette.surface)
            .corner_radii(px(5.0))
            .border_widths(px(2.0))
            .border_color(palette.accent),
    );
}
