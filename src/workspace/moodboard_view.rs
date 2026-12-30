use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

use contwr::{
    canvas::{Frame, Pinch, Viewport, at},
    controls::{
        Button, ButtonVariant, Checkbox, ColorSwatch, Field, IconButton, InputEvent, TextInput,
    },
    display::{badge, progress_bar},
    icons::IconName,
    layout::{column, icon, row, small_label},
    overlays::Tooltip,
    surfaces::{Cutout, paper_shadows},
    theme::{ActiveTheme, ControlSize, Elevation, HUE_NAMES, IconSize, Palette, Tone, corner_radius},
};
use gpui::{
    AnyElement, Bounds, ClickEvent, ClipboardEntry, Context, CursorStyle, DispatchPhase, Div,
    Entity, ExternalPaths, FocusHandle, FontWeight, Hsla, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, PinchEvent, Pixels, Point,
    ScrollDelta, ScrollEvent, SharedString, Subscription, TouchDragEvent, TouchPhase, Window,
    canvas, div, fill, linear_color_stop, linear_gradient, point, prelude::*, px, size,
};

use super::{
    Page, Workspace,
    context_menu::Action,
    markdown_images::{clipboard_image_path, image_extension, named_image},
    markdown_view::ReadingMode,
    sidebar::{VaultDragKind, VaultItemDrag},
    view::display_name,
};
use crate::{
    kanban::{KanbanCard, clean_checklist_label},
    moodboard::{
        BoardConnector, BoardHistory, BoardItem, BoardItemKind, COLUMN_HEADER_H,
        ConnectorEndpoint, FreehandStroke, Moodboard, snap_endpoint,
    },
    templates::{self, DEFAULT_STYLE},
    vault::{
        AssetKind, Kind, Vault, body_without_title, classify_asset, normalized_join,
        portable_path, relative_path,
    },
};

const MIN_ITEM_W: f32 = 128.0;
const MIN_ITEM_H: f32 = 76.0;
const MIN_BOARD_ZOOM: f32 = 0.2;
const MAX_BOARD_ZOOM: f32 = 3.0;
const ZOOM_LIMITS: (f32, f32) = (MIN_BOARD_ZOOM, MAX_BOARD_ZOOM);
const DOUBLE_CLICK_WINDOW: Duration = Duration::from_millis(380);
const DRAW_WIDTHS: [f32; 3] = [2.0, 4.0, 8.0];

fn touch_endpoint(pt: (f32, f32), items: &[BoardItem], zoom: f32) -> ConnectorEndpoint {
    if let Some(item) = items
        .iter()
        .rev()
        .find(|i| (i.x..=i.x + i.w).contains(&pt.0) && (i.y..=i.y + i.h).contains(&pt.1))
    {
        return snap_endpoint(pt, std::slice::from_ref(item), f32::MAX);
    }
    snap_endpoint(pt, items, 24. / zoom)
}

fn clamp_zoom(vp: Viewport, factor: f32, about: (f32, f32)) -> Viewport {
    vp.zoomed_with_limits(factor, about, ZOOM_LIMITS)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum MoodboardTool {
    #[default]
    Pointer,
    Connect,
    Draw,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PaletteItemKind {
    Note,
    Checklist,
    Column,
    SubBoard,
    Swatch,
}

impl PaletteItemKind {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Note => "Note",
            Self::Checklist => "To-do",
            Self::Column => "Column",
            Self::SubBoard => "Board",
            Self::Swatch => "Swatch",
        }
    }

    pub(super) fn glyph(self) -> IconName {
        match self {
            Self::Note => IconName::StickyNote,
            Self::Checklist => IconName::ListChecks,
            Self::Column => IconName::Columns2,
            Self::SubBoard => IconName::LayoutGrid,
            Self::Swatch => IconName::Palette,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct PaletteDrag {
    kind: PaletteItemKind,
}

struct PaletteDragView {
    label: &'static str,
    glyph: IconName,
}

impl gpui::Render for PaletteDragView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = &cx.theme().colors;
        row()
            .gap_1p5()
            .px_2p5()
            .py_1()
            .rounded(corner_radius(cx))
            .bg(colors.surface)
            .border_1()
            .border_color(colors.accent)
            .text_color(colors.fg)
            .text_size(px(12.))
            .shadow(cx.theme().elevation(Elevation::Floating))
            .child(icon(self.glyph, colors.accent))
            .child(self.label)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum BoardSelection {
    Item(String),
    Column(String),
    Connector(String),
    Stroke(String),
}

enum CanvasGesture {
    Pan {
        start_screen: Point<Pixels>,
        last: Point<Pixels>,
        moved: bool,
    },
    MoveItem {
        id: String,
        start_screen: Point<Pixels>,
        start_canvas: (f32, f32),
        last_canvas: (f32, f32),
        orig_pos: (f32, f32),
        moved: bool,
        snapshot: Moodboard,
    },
    ResizeItem {
        id: String,
        start_screen: Point<Pixels>,
        start_canvas: (f32, f32),
        orig_size: (f32, f32),
        moved: bool,
        snapshot: Moodboard,
    },
    MoveColumn {
        id: String,
        start_screen: Point<Pixels>,
        start_canvas: (f32, f32),
        orig_pos: (f32, f32),
        moved: bool,
        snapshot: Moodboard,
    },
    ResizeColumn {
        id: String,
        start_screen: Point<Pixels>,
        start_canvas: (f32, f32),
        orig_width: f32,
        moved: bool,
        snapshot: Moodboard,
    },
    MoveStroke {
        id: String,
        start_screen: Point<Pixels>,
        start_canvas: (f32, f32),
        orig_points: Vec<(f32, f32)>,
        moved: bool,
        snapshot: Moodboard,
    },
    MoveConnector {
        id: String,
        start_screen: Point<Pixels>,
        start_canvas: (f32, f32),
        orig_from: ConnectorEndpoint,
        orig_to: ConnectorEndpoint,
        moved: bool,
        snapshot: Moodboard,
    },
    Connect {
        from: ConnectorEndpoint,
        current_canvas: (f32, f32),
        snapped_to: Option<ConnectorEndpoint>,
    },
    Draw {
        color: String,
        width: f32,
        points: Vec<(f32, f32)>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum InlineEditTarget {
    Note(String),
    ColumnTitle(String),
    Swatch(String),
    Link(String),
    ChecklistAdd(String),
    ConnectorLabel(String),
    NewSubBoard { x: f32, y: f32 },
}

pub(super) struct InlineMoodboardEdit {
    pub(super) target: InlineEditTarget,
    pub(super) primary: Entity<TextInput>,
    pub(super) secondary: Option<Entity<TextInput>>,
    _subs: Vec<Subscription>,
}

pub(super) struct MoodboardPaneState {
    board_path: Option<PathBuf>,
    pub(super) trail: Vec<PathBuf>,
    focus: Option<FocusHandle>,
    pub(super) viewport: Viewport,
    pub(super) tool: MoodboardTool,
    pub(super) adding: bool,
    touch_active: bool,
    pinch: Pinch,
    pub(super) draw_hue: usize,
    pub(super) draw_width: f32,
    pub(super) selected: Option<BoardSelection>,
    gesture: Option<CanvasGesture>,
    pub(super) working_board: Option<Moodboard>,
    canvas_bounds: Rc<RefCell<Bounds<Pixels>>>,
    pub(super) inline_edit: Option<InlineMoodboardEdit>,
    last_empty_click: Option<(Instant, Point<Pixels>)>,
    pub(super) history: Rc<RefCell<BoardHistory>>,
}

impl Default for MoodboardPaneState {
    fn default() -> Self {
        Self {
            board_path: None,
            trail: Vec::new(),
            focus: None,
            viewport: Viewport::new(0.0, 0.0, 1.0),
            tool: MoodboardTool::Pointer,
            adding: false,
            touch_active: false,
            pinch: Default::default(),
            draw_hue: 0,
            draw_width: 3.0,
            selected: None,
            gesture: None,
            working_board: None,
            canvas_bounds: Rc::new(RefCell::new(Bounds::default())),
            inline_edit: None,
            last_empty_click: None,
            history: Default::default(),
        }
    }
}

impl MoodboardPaneState {
    fn reset(&mut self) {
        self.viewport = Viewport::new(0.0, 0.0, 1.0);
        self.tool = MoodboardTool::Pointer;
        self.adding = false;
        self.touch_active = false;
        self.pinch = Default::default();
        self.selected = None;
        self.gesture = None;
        self.working_board = None;
        self.inline_edit = None;
        self.last_empty_click = None;
        self.history = Default::default();
    }

    fn screen_to_canvas(&self, pos: Point<Pixels>) -> (f32, f32) {
        let bounds = *self.canvas_bounds.borrow();
        let rel = pos - bounds.origin;
        self.viewport.to_canvas((f32::from(rel.x), f32::from(rel.y)))
    }

    /// Prefer the center, then nearby open space inside the phone viewport.
    pub(super) fn mobile_placement(&self, board: &Moodboard) -> (f32, f32) {
        let center = self.viewport_center();
        let size = self.canvas_bounds.borrow().size;
        let dx = (f32::from(size.width) / self.viewport.zoom * 0.5 - 132.).clamp(0., 264.);
        let dy = (f32::from(size.height) / self.viewport.zoom * 0.5 - 84.).clamp(0., 168.);
        let mut best = center;
        let mut least_overlap = f32::INFINITY;
        for (x, y) in [
            (0., 0.),
            (0., dy),
            (0., -dy),
            (dx, 0.),
            (-dx, 0.),
            (dx, dy),
            (-dx, dy),
            (dx, -dy),
            (-dx, -dy),
        ] {
            let (x, y) = (center.0 + x, center.1 + y);
            let overlap = board
                .items
                .iter()
                .map(|item| {
                    let w = (x + 124.).min(item.x + item.w) - (x - 124.).max(item.x);
                    let h = (y + 76.).min(item.y + item.h) - (y - 76.).max(item.y);
                    w.max(0.) * h.max(0.)
                })
                .sum::<f32>();
            if overlap < least_overlap {
                best = (x, y);
                least_overlap = overlap;
                if overlap == 0. {
                    break;
                }
            }
        }
        best
    }

    pub(super) fn viewport_center(&self) -> (f32, f32) {
        let bounds = *self.canvas_bounds.borrow();
        let w = f32::from(bounds.size.width);
        let h = f32::from(bounds.size.height);
        let w = if w > 0.0 { w } else { 600.0 };
        let h = if h > 0.0 { h } else { 400.0 };
        self.viewport.to_canvas((w * 0.5, h * 0.5))
    }
}

pub(super) fn board_display_title(path: &Path, board: &Moodboard) -> String {
    if board.title.trim().is_empty() {
        display_name(path.parent().unwrap_or(path))
    } else {
        board.title.clone()
    }
}

fn hue_hex(idx: usize) -> &'static str {
    match idx % HUE_NAMES.len() {
        0 => "#5b8bd9",
        1 => "#2e9ea6",
        2 => "#d19a47",
        3 => "#d46a7e",
        4 => "#8c72cf",
        5 => "#5ea368",
        6 => "#cf6d44",
        _ => "#43a4c7",
    }
}

pub(super) fn parse_board_color(raw: &str, colors: &Palette) -> Hsla {
    let trimmed = raw.trim();
    if let Some(hex_str) = trimmed.strip_prefix('#') {
        let rgb = if hex_str.len() == 3 {
            let mut chars = hex_str.chars();
            let (Some(r), Some(g), Some(b)) = (chars.next(), chars.next(), chars.next()) else {
                return colors.accent;
            };
            let expanded = format!("{r}{r}{g}{g}{b}{b}");
            u32::from_str_radix(&expanded, 16).ok()
        } else if hex_str.len() == 6 {
            u32::from_str_radix(hex_str, 16).ok()
        } else {
            None
        };
        if let Some(value) = rgb {
            return gpui::rgb(value).into();
        }
    }
    if let Some(idx) = HUE_NAMES
        .iter()
        .position(|name| name.eq_ignore_ascii_case(trimmed))
    {
        return colors.hue(idx, "moodboard-swatch");
    }
    colors.accent
}

fn paint_segment(
    a: (f32, f32),
    b: (f32, f32),
    origin: Point<Pixels>,
    width: Pixels,
    color: Hsla,
    window: &mut Window,
) {
    let mut path = PathBuilder::stroke(width);
    path.move_to(at(origin, a));
    path.line_to(at(origin, b));
    if let Ok(built) = path.build() {
        window.paint_path(built, color);
    }
}

fn paint_arrow_head(
    a: (f32, f32),
    b: (f32, f32),
    origin: Point<Pixels>,
    width: Pixels,
    color: Hsla,
    window: &mut Window,
) {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 4.0 {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let size = 10.0;
    let wing = 5.5;
    let left = (b.0 - ux * size - uy * wing, b.1 - uy * size + ux * wing);
    let right = (b.0 - ux * size + uy * wing, b.1 - uy * size - ux * wing);
    let mut path = PathBuilder::stroke(width);
    path.move_to(at(origin, left));
    path.line_to(at(origin, b));
    path.line_to(at(origin, right));
    if let Ok(built) = path.build() {
        window.paint_path(built, color);
    }
}

fn paint_polyline(
    pts: &[(f32, f32)],
    origin: Point<Pixels>,
    width: Pixels,
    color: Hsla,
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
    if let Ok(built) = path.build() {
        window.paint_path(built, color);
    }
}

fn stop_mouse_down<E: InteractiveElement>(el: E) -> E {
    el.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// Returns true only when a Wiki body has meaningful prose/content beyond an
/// empty starter heading such as `## Overview`.
fn has_meaningful_markdown(body: &str) -> bool {
    body.lines().any(|line| {
        let trimmed = line.trim();
        !trimmed.is_empty() && !trimmed.starts_with('#')
    })
}

fn screen_dist_exceeded(a: Point<Pixels>, b: Point<Pixels>, threshold: f32) -> bool {
    f32::from((a.x - b.x).abs()).max(f32::from((a.y - b.y).abs())) > threshold
}

fn card_bottom_fade(surface: Hsla, zoom: f32) -> Div {
    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(px((18.0 * zoom).clamp(6.0, 24.0)))
        .bg(linear_gradient(
            180.,
            linear_color_stop(surface.alpha(0.), 0.),
            linear_color_stop(surface, 1.),
        ))
}

impl Workspace {
    fn focus_moodboard(&self, slot: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handle) = &self.moodboard_panes[slot].focus {
            window.focus(handle, cx);
        }
    }

    fn current_moodboard(&self, slot: usize, board_path: &Path) -> Option<Moodboard> {
        self.moodboard_panes[slot].working_board.clone().or_else(|| {
            self.vault
                .as_ref()
                .and_then(|v| v.moodboards.get(board_path))
                .map(|(b, _)| b.clone())
        })
    }

    fn try_select_stroke_at(
        &mut self,
        slot: usize,
        board_path: &Path,
        position: Point<Pixels>,
        screen_tol: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(saved) = self.current_moodboard(slot, board_path) else {
            return false;
        };
        let canvas_pt = self.moodboard_panes[slot].screen_to_canvas(position);
        let tol = screen_tol / self.moodboard_panes[slot].viewport.zoom.max(0.2);
        let Some(id) = saved.hit_test_stroke(canvas_pt, tol) else {
            return false;
        };
        let Some(orig_points) = saved
            .strokes
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.points.clone())
        else {
            return false;
        };
        self.focus_moodboard(slot, window, cx);
        self.moodboard_panes[slot].selected = Some(BoardSelection::Stroke(id.clone()));
        self.moodboard_panes[slot].working_board = Some(saved.clone());
        self.moodboard_panes[slot].gesture = Some(CanvasGesture::MoveStroke {
            id,
            start_screen: position,
            start_canvas: canvas_pt,
            orig_points,
            moved: false,
            snapshot: saved,
        });
        cx.notify();
        true
    }

    pub(super) fn sync_moodboard_state(
        &mut self,
        slot: usize,
        board_path: &Path,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.moodboard_panes[slot].focus.is_none() {
            self.moodboard_panes[slot].focus = Some(cx.focus_handle());
        }
        let same_board = self.moodboard_panes[slot].board_path.as_deref() == Some(board_path);
        if !same_board {
            let keep_trail = self.moodboard_panes[slot]
                .trail
                .last()
                .is_some_and(|p| p == board_path);
            let existing_trail = if keep_trail {
                std::mem::take(&mut self.moodboard_panes[slot].trail)
            } else {
                Vec::new()
            };
            self.moodboard_panes[slot].reset();
            // The camera belongs to the pane. Undo belongs to the board.
            if self.moodboard_panes[1 - slot].board_path.as_deref() == Some(board_path) {
                self.moodboard_panes[slot].history = self.moodboard_panes[1 - slot].history.clone();
            }
            self.moodboard_panes[slot].board_path = Some(board_path.to_owned());
            if let Some(vault) = &self.vault {
                if let Some((board, _)) = vault.moodboards.get(board_path) {
                    self.moodboard_panes[slot].viewport = Viewport::new(
                        board.camera.x,
                        board.camera.y,
                        board.camera.zoom.clamp(MIN_BOARD_ZOOM, MAX_BOARD_ZOOM),
                    );
                }
                self.moodboard_panes[slot].trail = if !existing_trail.is_empty() {
                    existing_trail
                } else {
                    vault.moodboard_parent_chain(board_path)
                };
            }
        }
    }

    fn record_moodboard_change(&self, slot: usize, previous: Moodboard) {
        let pane = &self.moodboard_panes[slot];
        if let Some(path) = &pane.board_path
            && let Some((current, _)) = self.vault.as_ref().and_then(|v| v.moodboards.get(path))
        {
            pane.history.borrow_mut().push(previous, current);
        }
    }

    pub(super) fn flush_moodboard_edit(&mut self, slot: usize, cx: &mut Context<Self>) -> bool {
        let Some(board_path) = self.moodboard_panes[slot].board_path.clone() else {
            return true;
        };
        let Some(edit) = self.moodboard_panes[slot].inline_edit.take() else {
            return true;
        };
        let primary = edit.primary.read(cx).text().to_owned();
        let secondary = edit.secondary.as_ref().map(|e| e.read(cx).text().to_owned());

        let Some((before, _)) = self
            .vault
            .as_ref()
            .and_then(|v| v.moodboards.get(&board_path))
            .cloned()
        else {
            return true;
        };
        let mut next = before.clone();
        let mut changed = false;

        match edit.target.clone() {
            InlineEditTarget::Note(id) => {
                if let Some(item) = next.items.iter_mut().find(|i| i.id == id) {
                    let t = primary.trim().to_owned();
                    let new_title = (!t.is_empty()).then_some(t);
                    let new_body = secondary.filter(|s| !s.trim().is_empty());
                    if item.title != new_title || item.text != new_body {
                        item.title = new_title;
                        item.text = new_body;
                        changed = true;
                    }
                }
            }
            InlineEditTarget::ColumnTitle(id) => {
                let t = primary.trim();
                if !t.is_empty()
                    && let Some(col) = next.columns.iter_mut().find(|c| c.id == id)
                    && col.title != t
                {
                    col.title = t.to_owned();
                    changed = true;
                }
            }
            InlineEditTarget::Swatch(id) => {
                if let Some(item) = next.items.iter_mut().find(|i| i.id == id) {
                    let t = primary.trim().to_owned();
                    let new_title = (!t.is_empty()).then_some(t);
                    let new_color = secondary
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty());
                    if item.title != new_title || item.color != new_color {
                        item.title = new_title;
                        item.color = new_color;
                        changed = true;
                    }
                }
            }
            InlineEditTarget::Link(id) => {
                if let Some(item) = next.items.iter_mut().find(|i| i.id == id) {
                    let t = primary.trim().to_owned();
                    let new_title = (!t.is_empty()).then_some(t);
                    let new_url = secondary
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty());
                    if item.title != new_title || item.url != new_url {
                        item.title = new_title;
                        item.url = new_url;
                        changed = true;
                    }
                }
            }
            InlineEditTarget::ChecklistAdd(id) => {
                let text = primary.trim();
                if !text.is_empty() && next.add_checklist_entry(&id, text.to_owned()) {
                    changed = true;
                }
            }
            InlineEditTarget::ConnectorLabel(id) => {
                if let Some(link) = next.links.iter_mut().find(|l| l.id == id) {
                    let lbl = primary.trim().to_owned();
                    let next_lbl = (!lbl.is_empty()).then_some(lbl);
                    if link.label != next_lbl {
                        link.label = next_lbl;
                        changed = true;
                    }
                }
            }
            InlineEditTarget::NewSubBoard { .. } => {
                return true;
            }
        }

        if changed {
            if let Err(err) =
                self.apply_board_edit(cx, |vault| vault.save_moodboard(&board_path, next))
            {
                self.moodboard_panes[slot].inline_edit = Some(edit);
                self.set_status(err, cx);
                return false;
            }
            self.record_moodboard_change(slot, before);
        }
        true
    }

    fn commit_moodboard_change(
        &mut self,
        slot: usize,
        board_path: PathBuf,
        previous: Moodboard,
        mut next: Moodboard,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let vp = self.moodboard_panes[slot].viewport;
        next.camera.x = vp.x;
        next.camera.y = vp.y;
        next.camera.zoom = vp.zoom;
        self.moodboard_panes[slot].working_board = None;
        if self
            .vault
            .as_ref()
            .and_then(|v| v.moodboards.get(&board_path))
            .map(|(b, _)| b)
            != Some(&previous)
        {
            self.set_notice("Board changed during the gesture. Try again.", cx);
            return;
        }
        self.mutate_board(
            window,
            cx,
            move |vault| vault.save_moodboard(&board_path, next),
            move |view, (), _, cx| {
                view.record_moodboard_change(slot, previous);
                view.status = None;
                cx.notify();
            },
        );
    }

    pub(super) fn moodboard_undo(&mut self, slot: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.step_moodboard_history(slot, false, cx);
    }

    pub(super) fn moodboard_redo(&mut self, slot: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.step_moodboard_history(slot, true, cx);
    }

    fn step_moodboard_history(&mut self, slot: usize, redo: bool, cx: &mut Context<Self>) {
        if !self.flush_moodboard_edit(slot, cx) {
            return;
        }
        let Some(path) = self.moodboard_panes[slot].board_path.clone() else {
            return;
        };
        let Some((current, _)) = self.vault.as_ref().and_then(|v| v.moodboards.get(&path)) else {
            return;
        };
        let history = self.moodboard_panes[slot].history.clone();
        let mut history = history.borrow_mut();
        let next = if redo {
            history.redo(current)
        } else {
            history.undo(current)
        };
        let Some(next) = next else { return };
        if let Err(error) =
            self.apply_board_edit(cx, |vault| vault.save_moodboard(&path, next.clone()))
        {
            // Restore the stack position when the store rejects the change.
            if redo {
                history.undo(&next);
            } else {
                history.redo(&next);
            }
            self.set_status(error, cx);
            return;
        }
        self.status = None;
        cx.notify();
    }

    pub(super) fn moodboard_fit_content(&mut self, slot: usize, board_path: &Path, cx: &mut Context<Self>) {
        let Some((board, _)) = self
            .vault
            .as_ref()
            .and_then(|v| v.moodboards.get(board_path))
        else {
            return;
        };
        let bounds = *self.moodboard_panes[slot].canvas_bounds.borrow();
        let view_size = (
            f32::from(bounds.size.width).max(320.0),
            f32::from(bounds.size.height).max(240.0),
        );
        self.moodboard_panes[slot].viewport = match board.content_bounds() {
            Some((x, y, w, h)) => {
                Viewport::fit(Frame::new(x, y, w, h), view_size, 56.0, ZOOM_LIMITS)
            }
            None => Viewport::new(0.0, 0.0, 1.0),
        };
        cx.notify();
    }

    pub(super) fn begin_moodboard_inline_edit(
        &mut self,
        slot: usize,
        target: InlineEditTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.flush_moodboard_edit(slot, cx) {
            return;
        }
        let Some(board_path) = self.moodboard_panes[slot].board_path.clone() else {
            return;
        };
        let Some((board, _)) = self
            .vault
            .as_ref()
            .and_then(|v| v.moodboards.get(&board_path))
            .cloned()
        else {
            return;
        };
        let make_field = |val: &str, hint: &'static str, multi: bool, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut field = TextInput::new(window, cx).placeholder(hint, window, cx);
                if multi {
                    field = field.multi_line(3, 8, window, cx);
                }
                if !val.is_empty() {
                    field.set_text(val, window, cx);
                }
                field
            })
        };
        let focus_secondary = matches!(target, InlineEditTarget::Note(_));
        let (primary, secondary) = match &target {
            InlineEditTarget::Note(id) => {
                let item = board.items.iter().find(|i| &i.id == id);
                let title = item.and_then(|i| i.title.as_deref()).unwrap_or("");
                let body = item.and_then(|i| i.text.as_deref()).unwrap_or("");
                (
                    make_field(title, "Title (optional)", false, window, cx),
                    Some(make_field(body, "Write something…", true, window, cx)),
                )
            }
            InlineEditTarget::ColumnTitle(id) => {
                let title = board
                    .columns
                    .iter()
                    .find(|c| &c.id == id)
                    .map_or("", |c| c.title.as_str());
                (make_field(title, "Column name", false, window, cx), None)
            }
            InlineEditTarget::Swatch(id) => {
                let item = board.items.iter().find(|i| &i.id == id);
                let label = item.and_then(|i| i.title.as_deref()).unwrap_or("");
                let color = item.and_then(|i| i.color.as_deref()).unwrap_or("#d46a7e");
                (
                    make_field(label, "Label", false, window, cx),
                    Some(make_field(color, "#rrggbb", false, window, cx)),
                )
            }
            InlineEditTarget::Link(id) => {
                let item = board.items.iter().find(|i| &i.id == id);
                let title = item.and_then(|i| i.title.as_deref()).unwrap_or("");
                let url = item.and_then(|i| i.url.as_deref()).unwrap_or("");
                (
                    make_field(title, "Title", false, window, cx),
                    Some(make_field(url, "https://…", false, window, cx)),
                )
            }
            InlineEditTarget::ChecklistAdd(_) => {
                (make_field("", "Add to-do…", false, window, cx), None)
            }
            InlineEditTarget::ConnectorLabel(id) => {
                let label = board
                    .links
                    .iter()
                    .find(|l| &l.id == id)
                    .and_then(|l| l.label.as_deref())
                    .unwrap_or("");
                (make_field(label, "Label", false, window, cx), None)
            }
            InlineEditTarget::NewSubBoard { .. } => {
                (make_field("", "Sub-board name", false, window, cx), None)
            }
        };

        let mut subs = vec![cx.subscribe_in(
            &primary,
            window,
            move |view, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Submit) {
                    view.commit_moodboard_inline_edit(slot, window, cx);
                }
            },
        )];
        if let Some(sec) = &secondary
            && !matches!(target, InlineEditTarget::Note(_))
        {
            subs.push(cx.subscribe_in(
                sec,
                window,
                move |view, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Submit) {
                        view.commit_moodboard_inline_edit(slot, window, cx);
                    }
                },
            ));
        }

        let focus_target = if focus_secondary {
            secondary.as_ref().unwrap_or(&primary)
        } else {
            &primary
        };
        window.focus(&focus_target.read(cx).focus().clone(), cx);
        self.moodboard_panes[slot].inline_edit = Some(InlineMoodboardEdit {
            target,
            primary,
            secondary,
            _subs: subs,
        });
        cx.notify();
    }

    pub(super) fn commit_moodboard_inline_edit(
        &mut self,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(board_path) = self.moodboard_panes[slot].board_path.clone() else {
            return;
        };
        if let Some(InlineEditTarget::NewSubBoard { x, y }) = self.moodboard_panes[slot]
            .inline_edit
            .as_ref()
            .map(|e| e.target.clone())
        {
            let name = self.moodboard_panes[slot]
                .inline_edit
                .take()
                .map(|e| e.primary.read(cx).text().trim().to_owned())
                .unwrap_or_default();
            if name.is_empty() {
                cx.notify();
                return;
            }
            let before = self
                .vault
                .as_ref()
                .and_then(|v| v.moodboards.get(&board_path))
                .map(|(b, _)| b.clone());
            self.mutate_board(
                window,
                cx,
                move |vault| vault.create_sub_moodboard(&board_path, &name, x, y),
                move |view, (_, item_id), window, cx| {
                    if let Some(prev) = before {
                        view.record_moodboard_change(slot, prev);
                    }
                    view.moodboard_panes[slot].selected = Some(BoardSelection::Item(item_id));
                    window.focus(&view.focus, cx);
                    cx.notify();
                },
            );
            return;
        }
        let checklist_reopen = self.moodboard_panes[slot]
            .inline_edit
            .as_ref()
            .and_then(|e| match &e.target {
                InlineEditTarget::ChecklistAdd(id) => {
                    let has_text = !e.primary.read(cx).text().trim().is_empty();
                    has_text.then(|| id.clone())
                }
                _ => None,
            });
        if !self.flush_moodboard_edit(slot, cx) {
            return;
        }
        if let Some(id) = checklist_reopen {
            self.begin_moodboard_inline_edit(slot, InlineEditTarget::ChecklistAdd(id), window, cx);
        } else {
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    pub(super) fn place_palette_item(
        &mut self,
        slot: usize,
        board_path: PathBuf,
        kind: PaletteItemKind,
        canvas_pt: (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.flush_moodboard_edit(slot, cx) {
            return;
        }
        self.moodboard_panes[slot].tool = MoodboardTool::Pointer;
        match kind {
            PaletteItemKind::SubBoard => {
                self.begin_moodboard_inline_edit(
                    slot,
                    InlineEditTarget::NewSubBoard {
                        x: canvas_pt.0 - 110.0,
                        y: canvas_pt.1 - 56.0,
                    },
                    window,
                    cx,
                );
            }
            PaletteItemKind::Column => {
                let Some((before, _)) = self
                    .vault
                    .as_ref()
                    .and_then(|v| v.moodboards.get(&board_path))
                    .cloned()
                else {
                    return;
                };
                let mut next = before.clone();
                let col_id = next.add_column("Column", canvas_pt.0 - 148.0, canvas_pt.1 - 32.0);
                let col_edit = col_id.clone();
                self.mutate_board(
                    window,
                    cx,
                    move |vault| vault.save_moodboard(&board_path, next),
                    move |view, (), window, cx| {
                        view.record_moodboard_change(slot, before);
                        view.moodboard_panes[slot].selected =
                            Some(BoardSelection::Column(col_id.clone()));
                        view.begin_moodboard_inline_edit(
                            slot,
                            InlineEditTarget::ColumnTitle(col_edit),
                            window,
                            cx,
                        );
                    },
                );
            }
            PaletteItemKind::Note | PaletteItemKind::Checklist | PaletteItemKind::Swatch => {
                let (w, h, item) = match kind {
                    PaletteItemKind::Note => (
                        236.0,
                        136.0,
                        BoardItem {
                            kind: BoardItemKind::Note,
                            x: canvas_pt.0 - 118.0,
                            y: canvas_pt.1 - 68.0,
                            w: 236.0,
                            h: 136.0,
                            ..Default::default()
                        },
                    ),
                    PaletteItemKind::Checklist => (
                        244.0,
                        148.0,
                        BoardItem {
                            kind: BoardItemKind::Checklist,
                            title: Some("To-do".into()),
                            x: canvas_pt.0 - 122.0,
                            y: canvas_pt.1 - 74.0,
                            w: 244.0,
                            h: 148.0,
                            ..Default::default()
                        },
                    ),
                    PaletteItemKind::Swatch => (
                        156.0,
                        144.0,
                        BoardItem {
                            kind: BoardItemKind::Swatch,
                            title: Some("Accent".into()),
                            color: Some(hue_hex(3).to_owned()),
                            x: canvas_pt.0 - 78.0,
                            y: canvas_pt.1 - 72.0,
                            w: 156.0,
                            h: 144.0,
                            ..Default::default()
                        },
                    ),
                    _ => unreachable!(),
                };
                let _ = (w, h);
                self.add_moodboard_card(slot, board_path, item, Some(canvas_pt), true, window, cx);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn add_moodboard_card(
        &mut self,
        slot: usize,
        board_path: PathBuf,
        item: BoardItem,
        attach_at: Option<(f32, f32)>,
        open_editor: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.flush_moodboard_edit(slot, cx) {
            return;
        }
        let Some((before, _)) = self
            .vault
            .as_ref()
            .and_then(|v| v.moodboards.get(&board_path))
            .cloned()
        else {
            return;
        };
        let mut next = before.clone();
        let kind = item.kind;
        let id = next.add_item(item);
        if let Some(pt) = attach_at
            && let Some((col_id, idx)) = next.column_drop_target(&id, pt)
        {
            next.attach_item_to_column(&id, &col_id, Some(idx));
        }
        let select_id = id.clone();
        let bp = board_path.clone();
        self.mutate_board(
            window,
            cx,
            move |vault| vault.save_moodboard(&bp, next),
            move |view, (), window, cx| {
                view.record_moodboard_change(slot, before);
                view.moodboard_panes[slot].selected = Some(BoardSelection::Item(select_id.clone()));
                if open_editor {
                    let target = match kind {
                        BoardItemKind::Note => Some(InlineEditTarget::Note(select_id)),
                        BoardItemKind::Swatch => Some(InlineEditTarget::Swatch(select_id)),
                        BoardItemKind::Link => Some(InlineEditTarget::Link(select_id)),
                        BoardItemKind::Checklist => Some(InlineEditTarget::ChecklistAdd(select_id)),
                        _ => None,
                    };
                    if let Some(target) = target {
                        view.begin_moodboard_inline_edit(slot, target, window, cx);
                    }
                }
                cx.notify();
            },
        );
    }

    pub(super) fn drop_vault_item_on_moodboard(
        &mut self,
        slot: usize,
        board_path: PathBuf,
        drag: &VaultItemDrag,
        canvas_pt: (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.flush_moodboard_edit(slot, cx) {
            return;
        }
        let Some((before, _)) = self
            .vault
            .as_ref()
            .and_then(|v| v.moodboards.get(&board_path))
            .cloned()
        else {
            return;
        };
        if drag.kind == VaultDragKind::Moodboard && drag.path == board_path {
            return;
        }
        let mut next = before.clone();
        match drag.kind {
            VaultDragKind::WikiFolder => {
                let mut entries: Vec<(PathBuf, String)> = self
                    .vault
                    .as_ref()
                    .map(|v| {
                        v.entries
                            .iter()
                            .filter(|(p, e)| e.kind == Kind::Wiki && p.starts_with(&drag.path))
                            .map(|(p, e)| (p.clone(), e.title.clone()))
                            .collect()
                    })
                    .unwrap_or_default();
                entries.sort_by_key(|a| a.1.to_lowercase());
                let col_id = next.add_column(&drag.title, canvas_pt.0 - 148.0, canvas_pt.1 - 40.0);
                for (entry_path, entry_title) in entries {
                    let has_body = self
                        .vault
                        .as_ref()
                        .and_then(|v| {
                            let e = v.entries.get(&entry_path)?;
                            Some(has_meaningful_markdown(&v.editor_text(&entry_path, &e.text)))
                        })
                        .unwrap_or(false);
                    let rel = portable_path(&relative_path(&board_path, &entry_path)).into_owned();
                    let item_id = next.add_item(BoardItem {
                        kind: BoardItemKind::Doc,
                        title: Some(entry_title),
                        path: Some(rel),
                        w: 272.0,
                        h: if has_body { 112.0 } else { 52.0 },
                        ..Default::default()
                    });
                    next.attach_item_to_column(&item_id, &col_id, None);
                }
                self.moodboard_panes[slot].selected = Some(BoardSelection::Column(col_id));
            }
            VaultDragKind::Moodboard => {
                let rel = portable_path(&relative_path(&board_path, &drag.path)).into_owned();
                let item_id = next.add_item(BoardItem {
                    kind: BoardItemKind::Board,
                    title: Some(drag.title.clone()),
                    path: Some(rel),
                    x: canvas_pt.0 - 112.0,
                    y: canvas_pt.1 - 60.0,
                    w: 224.0,
                    h: 116.0,
                    ..Default::default()
                });
                if let Some((col_id, idx)) = next.column_drop_target(&item_id, canvas_pt) {
                    next.attach_item_to_column(&item_id, &col_id, Some(idx));
                }
                self.moodboard_panes[slot].selected = Some(BoardSelection::Item(item_id));
            }
            VaultDragKind::Document | VaultDragKind::Kanban | VaultDragKind::Image => {
                let rel = portable_path(&relative_path(&board_path, &drag.path)).into_owned();
                let (kind, w, h) = if drag.kind == VaultDragKind::Image {
                    (BoardItemKind::Asset, 260., 200.)
                } else {
                    (BoardItemKind::Doc, 240., 108.)
                };
                let item_id = next.add_item(BoardItem {
                    kind,
                    title: Some(drag.title.clone()),
                    path: Some(rel),
                    x: canvas_pt.0 - w / 2.,
                    y: canvas_pt.1 - h / 2.,
                    w,
                    h,
                    ..Default::default()
                });
                if let Some((col_id, idx)) = next.column_drop_target(&item_id, canvas_pt) {
                    next.attach_item_to_column(&item_id, &col_id, Some(idx));
                }
                self.moodboard_panes[slot].selected = Some(BoardSelection::Item(item_id));
            }
        }
        self.commit_moodboard_change(slot, board_path, before, next, window, cx);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn insert_moodboard_asset(
        &mut self,
        slot: usize,
        board_path: &Path,
        stem: Option<&str>,
        extension: &str,
        bytes: &[u8],
        (x, y): (f32, f32),
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.moodboard_panes[slot].board_path.as_deref() == Some(board_path),
            "The active board changed"
        );
        let before = self
            .vault
            .as_ref()
            .and_then(|v| v.moodboards.get(board_path))
            .map(|(board, _)| board.clone())
            .ok_or_else(|| anyhow::anyhow!("The moodboard is missing"))?;
        let id = self.apply_board_edit(cx, |vault| {
            vault.add_moodboard_asset_item(board_path, stem, extension, bytes, x - 130., y - 100.)
        })?;
        self.record_moodboard_change(slot, before);
        self.moodboard_panes[slot].selected = Some(BoardSelection::Item(id));
        cx.notify();
        Ok(())
    }

    fn paste_moodboard_image(
        &mut self,
        slot: usize,
        board_path: PathBuf,
        at_canvas: Option<(f32, f32)>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        let file = item.text().and_then(|text| clipboard_image_path(&text));
        let image = item
            .entries
            .into_iter()
            .find_map(|entry| match entry {
                ClipboardEntry::Image(image) => Some(Ok((image, "Pasted image".into()))),
                ClipboardEntry::ExternalPaths(paths) => paths
                    .paths()
                    .iter()
                    .find(|path| image_extension(path).is_some())
                    .map(|path| named_image(path)),
                _ => None,
            })
            .or_else(|| file.as_deref().map(named_image));
        let Some(image) = image else {
            self.set_notice("No image in clipboard", cx);
            return;
        };
        match image {
            Ok((image, label)) => {
                let (x, y) = at_canvas.unwrap_or_else(|| self.moodboard_panes[slot].viewport_center());
                match self.insert_moodboard_asset(
                    slot,
                    &board_path,
                    Some(&label),
                    image.format.extension(),
                    &image.bytes,
                    (x, y),
                    cx,
                ) {
                    Ok(()) => self.set_notice("Image pasted onto board", cx),
                    Err(err) => self.set_status(err, cx),
                }
            }
            Err(err) => self.set_status(err, cx),
        }
    }

    pub(super) fn delete_moodboard_selection(
        &mut self,
        slot: usize,
        board_path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(sel) = self.moodboard_panes[slot].selected.clone() else {
            return;
        };
        let Some((before, _)) = self
            .vault
            .as_ref()
            .and_then(|v| v.moodboards.get(&board_path))
            .cloned()
        else {
            return;
        };
        let mut next = before.clone();
        let changed = match sel {
            BoardSelection::Item(id) => next.delete_item(&id),
            BoardSelection::Column(id) => next.delete_column(&id),
            BoardSelection::Connector(id) => next.delete_connector(&id),
            BoardSelection::Stroke(id) => next.delete_stroke(&id),
        };
        if changed {
            self.moodboard_panes[slot].selected = None;
            self.commit_moodboard_change(slot, board_path, before, next, window, cx);
        }
    }

    pub(super) fn open_sub_moodboard(
        &mut self,
        slot: usize,
        parent_board: &Path,
        sub_board: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut trail = self.moodboard_panes[slot].trail.clone();
        if trail.last().map(PathBuf::as_path) != Some(parent_board) {
            trail.push(parent_board.to_owned());
        }
        if trail.last() != Some(&sub_board) {
            trail.push(sub_board.clone());
        }
        self.moodboard_panes[slot].trail = trail;
        self.navigate(slot, Page::Moodboard(sub_board), window, cx);
    }

    fn handle_moodboard_key(
        &mut self,
        slot: usize,
        board_path: PathBuf,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.moodboard_panes[slot].inline_edit.is_some() {
            if event.keystroke.key == "escape" {
                if !self.flush_moodboard_edit(slot, cx) {
                    return;
                }
                window.focus(&self.focus, cx);
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        let key = event.keystroke.key.as_str();
        let mods = &event.keystroke.modifiers;
        if mods.secondary(cx) && key.eq_ignore_ascii_case("z") {
            cx.stop_propagation();
            if mods.shift {
                self.moodboard_redo(slot, window, cx);
            } else {
                self.moodboard_undo(slot, window, cx);
            }
            return;
        }
        if mods.secondary(cx) && key.eq_ignore_ascii_case("v") {
            cx.stop_propagation();
            self.paste_moodboard_image(slot, board_path, None, window, cx);
            return;
        }
        if mods.control || mods.platform || mods.alt {
            return;
        }
        match key {
            "escape" => {
                self.moodboard_panes[slot].tool = MoodboardTool::Pointer;
                self.moodboard_panes[slot].selected = None;
            }
            "v" => {
                self.moodboard_panes[slot].tool = MoodboardTool::Pointer;
            }
            "a" => {
                self.moodboard_panes[slot].tool =
                    if self.moodboard_panes[slot].tool == MoodboardTool::Connect {
                        MoodboardTool::Pointer
                    } else {
                        MoodboardTool::Connect
                    };
            }
            "p" => {
                self.moodboard_panes[slot].tool =
                    if self.moodboard_panes[slot].tool == MoodboardTool::Draw {
                        MoodboardTool::Pointer
                    } else {
                        MoodboardTool::Draw
                    };
            }
            "n" => {
                let center = self.moodboard_panes[slot].viewport_center();
                self.place_palette_item(slot, board_path, PaletteItemKind::Note, center, window, cx);
                return;
            }
            "delete" | "backspace" => {
                self.delete_moodboard_selection(slot, board_path, window, cx);
                return;
            }
            "0" => {
                self.moodboard_fit_content(slot, &board_path, cx);
                return;
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    // Android offers a raw drag before deciding whether a finger will tap or
    // scroll. Claim only tool strokes and selected objects. The rest keep GPUI's
    // ordinary tap, checkbox, two-finger pinch and inertial pan behavior.
    fn start_board_touch(&mut self, slot: usize, path: &Path, pos: Point<Pixels>) -> bool {
        let state = &mut self.moodboard_panes[slot];
        if state.adding
            || state.inline_edit.is_some()
            || !state.canvas_bounds.borrow().contains(&pos)
            || self.context_menu.is_some()
            || self.image_preview.is_some()
        {
            return false;
        }
        let Some((board, _)) = self.vault.as_ref().and_then(|v| v.moodboards.get(path)) else {
            return false;
        };
        let start = state.screen_to_canvas(pos);
        let zoom = state.viewport.zoom;
        let hit = |x: f32, y: f32, w: f32, h: f32| {
            (x..=x + w).contains(&start.0) && (y..=y + h).contains(&start.1)
        };
        let gesture = match state.tool {
            MoodboardTool::Draw => CanvasGesture::Draw {
                color: hue_hex(state.draw_hue).to_owned(),
                width: state.draw_width,
                points: vec![start],
            },
            MoodboardTool::Connect => CanvasGesture::Connect {
                from: touch_endpoint(start, &board.items, zoom),
                current_canvas: start,
                snapped_to: None,
            },
            MoodboardTool::Pointer => match &state.selected {
                Some(BoardSelection::Item(id)) => {
                    let Some(item) = board.items.iter().find(|i| &i.id == id) else {
                        return false;
                    };
                    if item.locked || !hit(item.x, item.y, item.w, item.h) {
                        return false;
                    }
                    if (item.x + item.w - start.0) * zoom <= 32.
                        && (item.y + item.h - start.1) * zoom <= 32.
                    {
                        CanvasGesture::ResizeItem {
                            id: id.clone(),
                            start_screen: pos,
                            start_canvas: start,
                            orig_size: (item.w, item.h),
                            moved: false,
                            snapshot: board.clone(),
                        }
                    } else {
                        if item.kind == BoardItemKind::Checklist && start.1 - item.y > 36. {
                            return false;
                        }
                        CanvasGesture::MoveItem {
                            id: id.clone(),
                            start_screen: pos,
                            start_canvas: start,
                            last_canvas: start,
                            orig_pos: (item.x, item.y),
                            moved: false,
                            snapshot: board.clone(),
                        }
                    }
                }
                Some(BoardSelection::Column(id)) => {
                    let Some(idx) = board.columns.iter().position(|c| &c.id == id) else {
                        return false;
                    };
                    let (x, y, w, h) = board.column_rect(idx);
                    if !hit(x, y, w, h) {
                        return false;
                    }
                    if (x + w - start.0) * zoom < 18. {
                        CanvasGesture::ResizeColumn {
                            id: id.clone(),
                            start_screen: pos,
                            start_canvas: start,
                            orig_width: w,
                            moved: false,
                            snapshot: board.clone(),
                        }
                    } else if start.1 - y < COLUMN_HEADER_H && (x + w - start.0) * zoom > 60. {
                        CanvasGesture::MoveColumn {
                            id: id.clone(),
                            start_screen: pos,
                            start_canvas: start,
                            orig_pos: (x, y),
                            moved: false,
                            snapshot: board.clone(),
                        }
                    } else {
                        return false;
                    }
                }
                Some(BoardSelection::Stroke(id))
                    if board.hit_test_stroke(start, 18. / zoom).as_ref() == Some(id) =>
                {
                    let Some(stroke) = board.strokes.iter().find(|s| &s.id == id) else {
                        return false;
                    };
                    CanvasGesture::MoveStroke {
                        id: id.clone(),
                        start_screen: pos,
                        start_canvas: start,
                        orig_points: stroke.points.clone(),
                        moved: false,
                        snapshot: board.clone(),
                    }
                }
                Some(BoardSelection::Connector(id))
                    if board.hit_test_connector(start, 18. / zoom).as_ref() == Some(id) =>
                {
                    let Some(link) = board.links.iter().find(|l| &l.id == id) else {
                        return false;
                    };
                    CanvasGesture::MoveConnector {
                        id: id.clone(),
                        start_screen: pos,
                        start_canvas: start,
                        orig_from: link.from.clone(),
                        orig_to: link.to.clone(),
                        moved: false,
                        snapshot: board.clone(),
                    }
                }
                _ => return false,
            },
        };
        state.gesture = Some(gesture);
        state.working_board = Some(board.clone());
        state.touch_active = true;
        true
    }

    fn handle_canvas_pointer_move(
        &mut self,
        slot: usize,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(gesture) = self.moodboard_panes[slot].gesture.take() else {
            return false;
        };
        let canvas_pt = self.moodboard_panes[slot].screen_to_canvas(position);
        let next_gesture = match gesture {
            CanvasGesture::Pan {
                start_screen,
                last,
                moved,
            } => {
                let delta = position - last;
                let moved = moved || screen_dist_exceeded(position, start_screen, 3.0);
                if moved {
                    self.moodboard_panes[slot].last_empty_click = None;
                    self.moodboard_panes[slot].viewport = self.moodboard_panes[slot]
                        .viewport
                        .panned((f32::from(delta.x), f32::from(delta.y)));
                }
                CanvasGesture::Pan {
                    start_screen,
                    last: position,
                    moved,
                }
            }
            CanvasGesture::MoveItem {
                id,
                start_screen,
                start_canvas,
                orig_pos,
                moved,
                snapshot,
                ..
            } => {
                let dx = canvas_pt.0 - start_canvas.0;
                let dy = canvas_pt.1 - start_canvas.1;
                let moved = moved || screen_dist_exceeded(position, start_screen, 5.0);
                if moved
                    && let Some(board) = self.moodboard_panes[slot].working_board.as_mut()
                {
                    if board.column_of_item(&id).is_some() {
                        board.detach_item_from_columns(&id);
                    }
                    if let Some(item) = board.items.iter_mut().find(|i| i.id == id) {
                        item.x = orig_pos.0 + dx;
                        item.y = orig_pos.1 + dy;
                    }
                }
                CanvasGesture::MoveItem {
                    id,
                    start_screen,
                    start_canvas,
                    last_canvas: canvas_pt,
                    orig_pos,
                    moved,
                    snapshot,
                }
            }
            CanvasGesture::ResizeItem {
                id,
                start_screen,
                start_canvas,
                orig_size,
                moved,
                snapshot,
            } => {
                let dx = canvas_pt.0 - start_canvas.0;
                let dy = canvas_pt.1 - start_canvas.1;
                let moved = moved || screen_dist_exceeded(position, start_screen, 2.0);
                if moved && let Some(board) = self.moodboard_panes[slot].working_board.as_mut() {
                    if let Some(item) = board.items.iter_mut().find(|i| i.id == id) {
                        item.w = (orig_size.0 + dx).max(MIN_ITEM_W);
                        item.h = (orig_size.1 + dy).max(MIN_ITEM_H);
                    }
                    if let Some(col_idx) = board.column_of_item(&id) {
                        let col_id = board.columns[col_idx].id.clone();
                        board.layout_column(&col_id);
                    }
                }
                CanvasGesture::ResizeItem {
                    id,
                    start_screen,
                    start_canvas,
                    orig_size,
                    moved,
                    snapshot,
                }
            }
            CanvasGesture::MoveColumn {
                id,
                start_screen,
                start_canvas,
                orig_pos,
                moved,
                snapshot,
            } => {
                let dx = canvas_pt.0 - start_canvas.0;
                let dy = canvas_pt.1 - start_canvas.1;
                let moved = moved || screen_dist_exceeded(position, start_screen, 4.0);
                if moved
                    && let Some(board) = self.moodboard_panes[slot].working_board.as_mut()
                    && let Some(col) = board.columns.iter().find(|c| c.id == id)
                {
                    let step_x = (orig_pos.0 + dx) - col.x;
                    let step_y = (orig_pos.1 + dy) - col.y;
                    board.move_column(&id, step_x, step_y);
                }
                CanvasGesture::MoveColumn {
                    id,
                    start_screen,
                    start_canvas,
                    orig_pos,
                    moved,
                    snapshot,
                }
            }
            CanvasGesture::ResizeColumn {
                id,
                start_screen,
                start_canvas,
                orig_width,
                moved,
                snapshot,
            } => {
                let dx = canvas_pt.0 - start_canvas.0;
                let moved = moved || screen_dist_exceeded(position, start_screen, 2.0);
                if moved && let Some(board) = self.moodboard_panes[slot].working_board.as_mut() {
                    if let Some(col) = board.columns.iter_mut().find(|c| c.id == id) {
                        col.width = (orig_width + dx).clamp(220.0, 640.0);
                    }
                    board.layout_column(&id);
                }
                CanvasGesture::ResizeColumn {
                    id,
                    start_screen,
                    start_canvas,
                    orig_width,
                    moved,
                    snapshot,
                }
            }
            CanvasGesture::MoveStroke {
                id,
                start_screen,
                start_canvas,
                orig_points,
                moved,
                snapshot,
            } => {
                let dx = canvas_pt.0 - start_canvas.0;
                let dy = canvas_pt.1 - start_canvas.1;
                let moved = moved || screen_dist_exceeded(position, start_screen, 3.0);
                if moved
                    && let Some(board) = self.moodboard_panes[slot].working_board.as_mut()
                    && let Some(stroke) = board.strokes.iter_mut().find(|s| s.id == id)
                {
                    stroke.points = orig_points
                        .iter()
                        .map(|&(x, y)| (x + dx, y + dy))
                        .collect();
                }
                CanvasGesture::MoveStroke {
                    id,
                    start_screen,
                    start_canvas,
                    orig_points,
                    moved,
                    snapshot,
                }
            }
            CanvasGesture::MoveConnector {
                id,
                start_screen,
                start_canvas,
                orig_from,
                orig_to,
                moved,
                snapshot,
            } => {
                let dx = canvas_pt.0 - start_canvas.0;
                let dy = canvas_pt.1 - start_canvas.1;
                let moved = moved || screen_dist_exceeded(position, start_screen, 3.0);
                if moved
                    && let Some(board) = self.moodboard_panes[slot].working_board.as_mut()
                    && let Some(link) = board.links.iter_mut().find(|l| l.id == id)
                {
                    link.from = match &orig_from {
                        ConnectorEndpoint::Free { point } => ConnectorEndpoint::Free {
                            point: (point.0 + dx, point.1 + dy),
                        },
                        other => other.clone(),
                    };
                    link.to = match &orig_to {
                        ConnectorEndpoint::Free { point } => ConnectorEndpoint::Free {
                            point: (point.0 + dx, point.1 + dy),
                        },
                        other => other.clone(),
                    };
                }
                CanvasGesture::MoveConnector {
                    id,
                    start_screen,
                    start_canvas,
                    orig_from,
                    orig_to,
                    moved,
                    snapshot,
                }
            }
            CanvasGesture::Connect { from, .. } => {
                let zoom = self.moodboard_panes[slot].viewport.zoom.max(0.2);
                let snapped = self.moodboard_panes[slot].working_board.as_ref().map(|b| {
                    if self.moodboard_panes[slot].touch_active {
                        touch_endpoint(canvas_pt, &b.items, zoom)
                    } else {
                        snap_endpoint(canvas_pt, &b.items, 18.0 / zoom)
                    }
                });
                CanvasGesture::Connect {
                    from,
                    current_canvas: canvas_pt,
                    snapped_to: snapped.filter(|e| matches!(e, ConnectorEndpoint::Attached { .. })),
                }
            }
            CanvasGesture::Draw {
                color,
                width,
                mut points,
            } => {
                let push = points.last().is_none_or(|p| {
                    (canvas_pt.0 - p.0).powi(2) + (canvas_pt.1 - p.1).powi(2) >= 4.0
                });
                if push {
                    points.push(canvas_pt);
                }
                CanvasGesture::Draw {
                    color,
                    width,
                    points,
                }
            }
        };
        self.moodboard_panes[slot].gesture = Some(next_gesture);
        cx.notify();
        true
    }

    /// Returns `true` ONLY when a real drag/draw/connect gesture consumed the pointer up,
    /// so plain 0-pixel clicks on cards and buttons are never swallowed.
    fn handle_canvas_pointer_up(
        &mut self,
        slot: usize,
        board_path: &Path,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(gesture) = self.moodboard_panes[slot].gesture.take() else {
            return false;
        };
        let canvas_pt = self.moodboard_panes[slot].screen_to_canvas(position);
        let working = self.moodboard_panes[slot].working_board.take();
        let consumed = match gesture {
            CanvasGesture::Pan { moved, .. } => moved,
            CanvasGesture::MoveItem {
                id,
                moved,
                snapshot,
                ..
            } => {
                if moved && let Some(mut board) = working {
                    if let Some((col_id, idx)) = board.column_drop_target(&id, canvas_pt) {
                        board.attach_item_to_column(&id, &col_id, Some(idx));
                    }
                    self.commit_moodboard_change(
                        slot,
                        board_path.to_owned(),
                        snapshot,
                        board,
                        window,
                        cx,
                    );
                }
                moved
            }
            CanvasGesture::ResizeItem {
                moved, snapshot, ..
            }
            | CanvasGesture::MoveColumn {
                moved, snapshot, ..
            }
            | CanvasGesture::ResizeColumn {
                moved, snapshot, ..
            }
            | CanvasGesture::MoveStroke {
                moved, snapshot, ..
            }
            | CanvasGesture::MoveConnector {
                moved, snapshot, ..
            } => {
                if moved && let Some(board) = working {
                    self.commit_moodboard_change(
                        slot,
                        board_path.to_owned(),
                        snapshot,
                        board,
                        window,
                        cx,
                    );
                }
                moved
            }
            CanvasGesture::Connect {
                from, snapped_to, ..
            } => {
                if let Some(before) = working {
                    let to = snapped_to.unwrap_or(ConnectorEndpoint::Free { point: canvas_pt });
                    let same_item = matches!(
                        (&from, &to),
                        (
                            ConnectorEndpoint::Attached { item: a, .. },
                            ConnectorEndpoint::Attached { item: b, .. }
                        ) if a == b
                    );
                    if !same_item {
                        let mut next = before.clone();
                        let id = next.next_id("lnk");
                        next.links.push(BoardConnector {
                            id: id.clone(),
                            from,
                            to,
                            label: None,
                            color: None,
                        });
                        self.moodboard_panes[slot].selected = Some(BoardSelection::Connector(id));
                        self.commit_moodboard_change(
                            slot,
                            board_path.to_owned(),
                            before,
                            next,
                            window,
                            cx,
                        );
                    }
                }
                true
            }
            CanvasGesture::Draw {
                color,
                width,
                points,
            } => {
                if points.len() >= 2 && let Some(before) = working {
                    let mut next = before.clone();
                    let id = next.next_id("str");
                    next.strokes.push(FreehandStroke {
                        id,
                        color,
                        width,
                        points,
                    });
                    self.commit_moodboard_change(
                        slot,
                        board_path.to_owned(),
                        before,
                        next,
                        window,
                        cx,
                    );
                }
                true
            }
        };
        cx.notify();
        consumed
    }

    pub(super) fn render_moodboard(
        &self,
        slot: usize,
        board_path: &Path,
        vault: &Vault,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = &cx.theme().colors;
        let state = &self.moodboard_panes[slot];
        let Some((saved_board, _)) = vault.moodboards.get(board_path) else {
            return div()
                .p_6()
                .text_color(colors.fg_muted)
                .child("Moodboard not found.")
                .into_any_element();
        };
        let board = state.working_board.as_ref().unwrap_or(saved_board);
        let vp = state.viewport;
        let show_breadcrumbs = state.trail.len() > 1;
        let subboard_prompt = state
            .inline_edit
            .as_ref()
            .filter(|e| matches!(e.target, InlineEditTarget::NewSubBoard { .. }));

        div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(self.moodboard_canvas(slot, board_path, board, vp, vault, cx))
            .child(self.moodboard_rail(slot, board_path, cx))
            .when(show_breadcrumbs, |root| {
                root.child(self.moodboard_breadcrumbs(slot, vault, cx))
            })
            .child(self.moodboard_zoom_pill(slot, board_path, cx))
            .when_some(subboard_prompt, |root, edit| {
                root.child(self.moodboard_subboard_prompt(slot, edit, cx))
            })
            .into_any_element()
    }

    fn moodboard_breadcrumbs(
        &self,
        slot: usize,
        vault: &Vault,
        cx: &Context<Self>,
    ) -> Div {
        let colors = &cx.theme().colors;
        let trail = &self.moodboard_panes[slot].trail;
        let bar = row()
            .debug_selector(|| "moodboard-breadcrumbs".into())
            .px_2()
            .py_1()
            .gap_1()
            .items_center()
            .children(trail.iter().enumerate().map(|(i, crumb)| {
                let is_last = i + 1 == trail.len();
                let title = vault
                    .moodboards
                    .get(crumb)
                    .map(|(b, _)| board_display_title(crumb, b))
                    .unwrap_or_else(|| display_name(crumb.parent().unwrap_or(crumb)));
                let target = crumb.clone();
                let trimmed_trail: Vec<PathBuf> = trail[..=i].to_vec();
                row()
                    .gap_1()
                    .items_center()
                    .when(i > 0, |r| {
                        r.child(icon(IconName::ChevronRight, colors.fg_muted).size(IconSize::Sm))
                    })
                    .child(
                        Button::new(format!("mb-crumb-{i}"), title)
                            .size(ControlSize::Sm)
                            .variant(if is_last {
                                ButtonVariant::Subtle
                            } else {
                                ButtonVariant::Ghost
                            })
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.moodboard_panes[slot].trail = trimmed_trail.clone();
                                view.navigate(slot, Page::Moodboard(target.clone()), window, cx);
                            })),
                    )
            }));
        stop_mouse_down(div().occlude().absolute().top_3().left(px(88.)))
            .child(Cutout::floating(("mb-crumbs-cutout", slot), bar))
    }

    fn moodboard_zoom_pill(&self, slot: usize, board_path: &Path, cx: &Context<Self>) -> Div {
        let zoom_pct = (self.moodboard_panes[slot].viewport.zoom * 100.0).round() as i32;
        let bp_fit = board_path.to_owned();
        let pill = row()
            .debug_selector(|| "moodboard-zoom-pill".into())
            .p_1()
            .gap_0p5()
            .items_center()
            .child(
                div().debug_selector(|| "moodboard-zoom-out".into()).child(
                    IconButton::new("mb-zoom-out", IconName::ZoomOut)
                        .size(ControlSize::Sm)
                        .tooltip("Zoom out")
                        .on_click(cx.listener(move |view, _, _, cx| {
                            let b = *view.moodboard_panes[slot].canvas_bounds.borrow();
                            let center = (
                                f32::from(b.size.width) * 0.5,
                                f32::from(b.size.height) * 0.5,
                            );
                            view.moodboard_panes[slot].viewport =
                                clamp_zoom(view.moodboard_panes[slot].viewport, 0.8, center);
                            cx.notify();
                        })),
                ),
            )
            .child(
                Button::new("mb-zoom-reset", format!("{zoom_pct}%"))
                    .size(ControlSize::Sm)
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        let b = *view.moodboard_panes[slot].canvas_bounds.borrow();
                        let center = (
                            f32::from(b.size.width) * 0.5,
                            f32::from(b.size.height) * 0.5,
                        );
                        let cur = view.moodboard_panes[slot].viewport;
                        view.moodboard_panes[slot].viewport =
                            cur.zoomed(1.0 / cur.zoom.max(0.1), center);
                        cx.notify();
                    })),
            )
            .child(
                IconButton::new("mb-zoom-in", IconName::ZoomIn)
                    .size(ControlSize::Sm)
                    .tooltip("Zoom in")
                    .on_click(cx.listener(move |view, _, _, cx| {
                        let b = *view.moodboard_panes[slot].canvas_bounds.borrow();
                        let center = (
                            f32::from(b.size.width) * 0.5,
                            f32::from(b.size.height) * 0.5,
                        );
                        view.moodboard_panes[slot].viewport =
                            clamp_zoom(view.moodboard_panes[slot].viewport, 1.25, center);
                        cx.notify();
                    })),
            )
            .child(
                IconButton::new("mb-zoom-fit", IconName::Maximize2)
                    .size(ControlSize::Sm)
                    .tooltip("Fit to content (0)")
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.moodboard_fit_content(slot, &bp_fit, cx);
                    })),
            );
        stop_mouse_down(div().occlude().absolute().right_3().bottom_3())
            .child(Cutout::floating(("mb-zoom-cutout", slot), pill))
    }

    fn moodboard_rail(&self, slot: usize, board_path: &Path, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let state = &self.moodboard_panes[slot];
        let bp_asset = board_path.to_owned();

        let palette_tile = |kind: PaletteItemKind, selector: &'static str, tip: &'static str| {
            let bp = board_path.to_owned();
            let drag = PaletteDrag { kind };
            div()
                .id(SharedString::from(selector))
                .debug_selector(move || selector.into())
                .size(px(34.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(corner_radius(cx))
                .cursor_grab()
                .hover(|s| s.bg(colors.hover))
                .tooltip(Tooltip::text(tip))
                .on_drag(drag, |drag, _, _, cx| {
                    let label = drag.kind.label();
                    let glyph = drag.kind.glyph();
                    cx.new(move |_| PaletteDragView { label, glyph })
                })
                .on_click(cx.listener(move |view, _, window, cx| {
                    let center = view.moodboard_panes[slot].viewport_center();
                    view.place_palette_item(slot, bp.clone(), kind, center, window, cx);
                }))
                .child(icon(kind.glyph(), colors.fg))
        };

        let mode_tile =
            |tool: MoodboardTool, glyph: IconName, tip: &'static str, sel: &'static str| {
                let active = state.tool == tool;
                div()
                    .id(SharedString::from(sel))
                    .debug_selector(move || sel.into())
                    .size(px(34.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(corner_radius(cx))
                    .cursor_pointer()
                    .tooltip(Tooltip::text(tip))
                    .when(active, |d| d.bg(colors.active))
                    .hover(|s| s.bg(if active { colors.active } else { colors.hover }))
                    .on_click(cx.listener(move |view, _, window, cx| {
                        if !view.flush_moodboard_edit(slot, cx) {
                            return;
                        }
                        view.moodboard_panes[slot].tool = if tool == MoodboardTool::Pointer
                            || view.moodboard_panes[slot].tool == tool
                        {
                            MoodboardTool::Pointer
                        } else {
                            tool
                        };
                    view.focus_moodboard(slot, window, cx);
                    cx.notify();
                }))
                .child(icon(glyph, if active { colors.accent } else { colors.fg }))
        };

        let rail_content = column()
            .debug_selector(|| "moodboard-rail".into())
            .gap_0p5()
            .p_1()
            .child(palette_tile(
                PaletteItemKind::Note,
                "moodboard-add-note",
                "Note — drag or click (N)",
            ))
            .child(palette_tile(
                PaletteItemKind::Checklist,
                "moodboard-add-checklist",
                "To-do list — drag or click",
            ))
            .child(palette_tile(
                PaletteItemKind::Column,
                "moodboard-add-column",
                "Column — drag or click",
            ))
            .child(palette_tile(
                PaletteItemKind::SubBoard,
                "moodboard-add-board",
                "Sub-board — drag or click",
            ))
            .child(
                div()
                    .id("moodboard-add-asset")
                    .debug_selector(|| "moodboard-add-asset".into())
                    .size(px(34.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(corner_radius(cx))
                    .cursor_pointer()
                    .tooltip(Tooltip::text("Add image"))
                    .hover(|s| s.bg(colors.hover))
                    .on_click(cx.listener(move |view, _, window, cx| {
                        let bp = bp_asset.clone();
                        let (x, y) = view.moodboard_panes[slot].viewport_center();
                        view.pick_image(
                            "Choose image for moodboard",
                            window,
                            cx,
                            move |view, image, _, cx| {
                                view.insert_moodboard_asset(
                                    slot,
                                    &bp,
                                    Some("reference"),
                                    image.format.extension(),
                                    &image.bytes,
                                    (x, y),
                                    cx,
                                )
                            },
                        );
                    }))
                    .child(icon(IconName::Image, colors.fg)),
            )
            .child(palette_tile(
                PaletteItemKind::Swatch,
                "moodboard-add-swatch",
                "Color swatch — drag or click",
            ))
            .child(contwr::display::divider(cx))
            .child(mode_tile(
                MoodboardTool::Pointer,
                IconName::MousePointer2,
                "Select / Pan (V)",
                "moodboard-tool-pointer",
            ))
            .child(mode_tile(
                MoodboardTool::Connect,
                IconName::MoveUpRight,
                "Connect arrow (A)",
                "moodboard-tool-connect",
            ))
            .child(mode_tile(
                MoodboardTool::Draw,
                IconName::PenLine,
                "Freehand draw (P)",
                "moodboard-tool-draw",
            ));

        row()
            .absolute()
            .left_3()
            .top_3()
            .gap_2()
            .items_start()
            .child(
                stop_mouse_down(div().occlude())
                    .child(Cutout::floating(("mb-rail-cutout", slot), rail_content)),
            )
            .when(state.tool == MoodboardTool::Draw, |wrap| {
                let draw_bar = column()
                    .gap_1p5()
                    .p_2()
                    .child(row().gap_1().children(HUE_NAMES.iter().enumerate().map(
                        |(i, name)| {
                            let c = colors.hue(i, "moodboard-draw-hue");
                            let active = state.draw_hue == i;
                            div()
                                .id(format!("mb-draw-hue-{i}"))
                                .cursor_pointer()
                                .tooltip(Tooltip::text(*name))
                                .child(
                                    ColorSwatch::new(format!("mb-draw-sw-{i}"), c)
                                        .size(ControlSize::Sm)
                                        .selected(active),
                                )
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.moodboard_panes[slot].draw_hue = i;
                                    cx.notify();
                                }))
                        },
                    )))
                    .child(row().gap_1().children(DRAW_WIDTHS.into_iter().map(|w| {
                        let active = (state.draw_width - w).abs() < 0.1;
                        Button::new(format!("mb-draw-w-{}", w as u32), format!("{}px", w as u32))
                            .size(ControlSize::Sm)
                            .variant(if active {
                                ButtonVariant::Subtle
                            } else {
                                ButtonVariant::Ghost
                            })
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.moodboard_panes[slot].draw_width = w;
                                cx.notify();
                            }))
                    })));
                wrap.child(
                    stop_mouse_down(div().occlude())
                        .child(Cutout::floating(("mb-draw-cutout", slot), draw_bar)),
                )
            })
    }

    pub(super) fn moodboard_subboard_prompt(
        &self,
        slot: usize,
        edit: &InlineMoodboardEdit,
        cx: &Context<Self>,
    ) -> Div {
        let colors = &cx.theme().colors;
        let prompt = column()
            .debug_selector(|| "moodboard-subboard-prompt".into())
            .w(px(260.))
            .gap_2()
            .p_3()
            .capture_key_down(cx.listener(move |view, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" {
                    cx.stop_propagation();
                    view.moodboard_panes[slot].inline_edit = None;
                    window.focus(&view.focus, cx);
                    cx.notify();
                }
            }))
            .child(small_label("New sub-board", colors.fg_muted))
            .child(Field::new(&edit.primary).compact())
            .child(
                row()
                    .justify_end()
                    .gap_1()
                    .child(
                        Button::new("mb-sub-cancel", "Cancel")
                            .size(ControlSize::Sm)
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.moodboard_panes[slot].inline_edit = None;
                                window.focus(&view.focus, cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("mb-sub-create", "Create")
                            .size(ControlSize::Sm)
                            .variant(ButtonVariant::Primary)
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.commit_moodboard_inline_edit(slot, window, cx);
                            })),
                    ),
            );
        stop_mouse_down(div().occlude().absolute().top_3().left(px(88.)))
            .child(Cutout::floating(("mb-subboard-cutout", slot), prompt))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn moodboard_canvas(
        &self,
        slot: usize,
        board_path: &Path,
        board: &Moodboard,
        vp: Viewport,
        vault: &Vault,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let colors = &cx.theme().colors;
        let state = &self.moodboard_panes[slot];
        let bounds_ref = state.canvas_bounds.clone();
        let visible = |(x, y, w, h): (f32, f32, f32, f32)| {
            let bounds = state.canvas_bounds.borrow();
            let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            if width <= 0. || height <= 0. {
                return true;
            }
            let (left, top) = vp.to_view((x, y));
            left < width + 64.
                && top < height + 64.
                && left + w * vp.zoom > -64.
                && top + h * vp.zoom > -64.
        };
        let dot_color = colors.fg_muted.opacity(0.2);
        let grid_layer = canvas(
            move |bounds, window, _| {
                // Culling uses the last frame's bounds. Repaint on rotation or resize.
                if bounds_ref.replace(bounds).size != bounds.size {
                    window.refresh();
                }
            },
            move |bounds, _, window, _| {
                let step = 32.0 * vp.zoom;
                if step < 8.0 {
                    return;
                }
                let start_x = ((-vp.x * vp.zoom) % step + step) % step;
                let start_y = ((-vp.y * vp.zoom) % step + step) % step;
                let dot = px((2.0 * vp.zoom).clamp(1.2, 3.0));
                let mut y = start_y;
                while y < f32::from(bounds.size.height) {
                    let mut x = start_x;
                    while x < f32::from(bounds.size.width) {
                        window.paint_quad(fill(
                            Bounds::new(
                                point(bounds.origin.x + px(x), bounds.origin.y + px(y)),
                                size(dot, dot),
                            ),
                            dot_color,
                        ));
                        x += step;
                    }
                    y += step;
                }
            },
        )
        .absolute()
        .inset_0();

        let dragged_item_id = match &state.gesture {
            Some(CanvasGesture::MoveItem {
                id, moved: true, ..
            }) => Some(id.as_str()),
            _ => None,
        };
        let hovered_col = match &state.gesture {
            Some(CanvasGesture::MoveItem {
                id,
                last_canvas,
                moved: true,
                ..
            }) => board
                .column_drop_target(id, *last_canvas)
                .map(|(cid, _)| cid),
            _ => None,
        };

        let drawn_links: Vec<_> = board
            .links
            .iter()
            .filter_map(|link| {
                let (a, b) = board.connector_points(link)?;
                let selected =
                    matches!(&state.selected, Some(BoardSelection::Connector(id)) if id == &link.id);
                let color = if selected {
                    colors.accent
                } else if let Some(raw) = &link.color {
                    parse_board_color(raw, colors)
                } else {
                    colors.fg_muted
                };
                Some((vp.to_view(a), vp.to_view(b), color, selected))
            })
            .collect();
        let link_labels: Vec<((f32, f32), String, String)> = board
            .links
            .iter()
            .filter_map(|link| {
                let editing = matches!(
                    state.inline_edit.as_ref().map(|e| &e.target),
                    Some(InlineEditTarget::ConnectorLabel(id)) if id == &link.id
                );
                let label = link.label.as_deref().unwrap_or("");
                if !editing && label.trim().is_empty() {
                    return None;
                }
                let (a, b) = board.connector_points(link)?;
                let mid = vp.to_view(((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5));
                Some((mid, link.id.clone(), label.to_owned()))
            })
            .collect();
        let drawn_strokes: Vec<_> = board
            .strokes
            .iter()
            .map(|stroke| {
                let selected =
                    matches!(&state.selected, Some(BoardSelection::Stroke(id)) if id == &stroke.id);
                let color = if selected {
                    colors.accent
                } else {
                    parse_board_color(&stroke.color, colors)
                };
                let pts: Vec<_> = stroke.points.iter().map(|&p| vp.to_view(p)).collect();
                (pts, (stroke.width * vp.zoom).max(1.2), color)
            })
            .collect();
        let live_connect = match &state.gesture {
            Some(CanvasGesture::Connect {
                from,
                current_canvas,
                snapped_to,
            }) => board.resolve_endpoint(from).map(|a| {
                let target = snapped_to
                    .as_ref()
                    .and_then(|e| board.resolve_endpoint(e))
                    .unwrap_or(*current_canvas);
                (vp.to_view(a), vp.to_view(target), snapped_to.is_some())
            }),
            _ => None,
        };
        let live_stroke = match &state.gesture {
            Some(CanvasGesture::Draw {
                color,
                width,
                points,
            }) => Some((
                points.iter().map(|&p| vp.to_view(p)).collect::<Vec<_>>(),
                (*width * vp.zoom).max(1.2),
                parse_board_color(color, colors),
            )),
            _ => None,
        };
        let selected_stroke_box = match &state.selected {
            Some(BoardSelection::Stroke(id)) => board.stroke_bounds(id).map(|(x, y, w, h)| {
                let tl = vp.to_view((x, y));
                let br = vp.to_view((x + w, y + h));
                (id.clone(), (tl.0 - 8.0, tl.1 - 8.0), (br.0 + 8.0, br.1 + 8.0))
            }),
            _ => None,
        };
        let selected_connector_overlay = match &state.selected {
                Some(BoardSelection::Connector(id)) => board
                    .links
                    .iter()
                    .find(|l| &l.id == id)
                    .and_then(|l| board.connector_points(l))
                    .map(|(a, b)| (id.clone(), vp.to_view(a), vp.to_view(b))),
                _ => None,
            };
        let stroke_box_paint = selected_stroke_box.as_ref().map(|(_, tl, br)| (*tl, *br));
        let conn_endpoints_paint = selected_connector_overlay
            .as_ref()
            .map(|(_, a, b)| (*a, *b));
        let accent = colors.accent;

        let vector_layer = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let origin = bounds.origin;
                for (a, b, color, selected) in &drawn_links {
                    let w = px(if *selected { 2.8 } else { 2.0 });
                    paint_segment(*a, *b, origin, w, *color, window);
                    paint_arrow_head(*a, *b, origin, w, *color, window);
                }
                for (pts, w, color) in &drawn_strokes {
                    paint_polyline(pts, origin, px(*w), *color, window);
                }
                if let Some((tl, br)) = stroke_box_paint {
                    let rect = Bounds::new(
                        at(origin, tl),
                        size(px((br.0 - tl.0).max(16.0)), px((br.1 - tl.1).max(16.0))),
                    );
                    window.paint_quad(gpui::outline(rect, accent.opacity(0.85), gpui::BorderStyle::Dashed));
                }
                if let Some((a, b)) = conn_endpoints_paint {
                    let r = 5.0;
                    for pt in [a, b] {
                        window.paint_quad(
                            fill(
                                Bounds::new(
                                    point(origin.x + px(pt.0 - r), origin.y + px(pt.1 - r)),
                                    size(px(r * 2.0), px(r * 2.0)),
                                ),
                                accent,
                            )
                            .corner_radii(px(r)),
                        );
                    }
                }
                if let Some((a, b, snapped)) = live_connect {
                    let w = px(2.2);
                    paint_segment(a, b, origin, w, accent, window);
                    paint_arrow_head(a, b, origin, w, accent, window);
                    if snapped {
                        let r = 8.0;
                        window.paint_quad(
                            fill(
                                Bounds::new(
                                    point(origin.x + px(b.0 - r), origin.y + px(b.1 - r)),
                                    size(px(r * 2.0), px(r * 2.0)),
                                ),
                                accent.opacity(0.28),
                            )
                            .corner_radii(px(r)),
                        );
                    }
                }
                if let Some((pts, w, color)) = &live_stroke {
                    paint_polyline(pts, origin, px(*w), *color, window);
                }
            },
        )
        .absolute()
        .inset_0();

        let ws = cx.weak_entity();
        let bp_up = board_path.to_owned();
        let bp_move = board_path.to_owned();
        let mobile = self.mobile.is_some();
        let capture_layer = canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                if mobile {
                    let touch = ws.clone();
                    let path = bp_up.clone();
                    window.on_mouse_event(move |ev: &TouchDragEvent, phase, win, cx| {
                        if phase != DispatchPhase::Capture || win.default_prevented() {
                            return;
                        }
                        let _ = touch.update(cx, |view, cx| {
                            if ev.phase == TouchPhase::Started {
                                if !view.start_board_touch(slot, &path, ev.position) {
                                    return;
                                }
                            } else if !view.moodboard_panes[slot].touch_active {
                                return;
                            } else if ev.phase == TouchPhase::Cancelled
                                || (ev.phase == TouchPhase::Ended
                                    && !screen_dist_exceeded(ev.position, ev.start_position, 3.)
                                    && matches!(
                                        view.moodboard_panes[slot].gesture,
                                        Some(CanvasGesture::Connect { .. })
                                    ))
                            {
                                let pane = &mut view.moodboard_panes[slot];
                                pane.touch_active = false;
                                pane.gesture = None;
                                pane.working_board = None;
                                cx.notify();
                            } else {
                                view.handle_canvas_pointer_move(slot, ev.position, cx);
                                if ev.phase == TouchPhase::Ended {
                                    view.moodboard_panes[slot].touch_active = false;
                                    view.handle_canvas_pointer_up(
                                        slot,
                                        &path,
                                        ev.position,
                                        win,
                                        cx,
                                    );
                                }
                            }
                            win.prevent_default();
                            cx.stop_propagation();
                        });
                    });
                }
                let w1 = ws.clone();
                let bp_m = bp_move.clone();
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, win, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let _ = w1.update(cx, |view, cx| {
                        if view.moodboard_panes[slot].gesture.is_none() {
                            return;
                        }
                        if ev.pressed_button.is_none() {
                            // Button was released outside or stolen by another drag; settle cleanly.
                            view.handle_canvas_pointer_up(slot, &bp_m, ev.position, win, cx);
                            return;
                        }
                        view.handle_canvas_pointer_move(slot, ev.position, cx);
                    });
                });
                let w2 = ws.clone();
                let bp = bp_up.clone();
                window.on_mouse_event(move |ev: &MouseUpEvent, phase, win, cx| {
                    if phase != DispatchPhase::Capture
                        || !matches!(ev.button, MouseButton::Left | MouseButton::Middle)
                    {
                        return;
                    }
                    let _ = w2.update(cx, |view, cx| {
                        if view.handle_canvas_pointer_up(slot, &bp, ev.position, win, cx) {
                            cx.stop_propagation();
                        }
                    });
                });
            },
        )
        .absolute()
        .inset_0();

        let bp_key = board_path.to_owned();
        let bp_down = board_path.to_owned();
        let bp_ctx = board_path.to_owned();
        let bp_ext = board_path.to_owned();
        let bp_vault = board_path.to_owned();
        let bp_pal = board_path.to_owned();

        let canvas_cursor = match state.tool {
            MoodboardTool::Connect | MoodboardTool::Draw => CursorStyle::Crosshair,
            MoodboardTool::Pointer => {
                if matches!(state.gesture, Some(CanvasGesture::Pan { moved: true, .. })) {
                    CursorStyle::ClosedHand
                } else {
                    CursorStyle::Arrow
                }
            }
        };

        div()
            .id(("moodboard-canvas", slot))
            .debug_selector(|| "moodboard-canvas".into())
            .relative()
            .size_full()
            .bg(colors.bg)
            .overflow_hidden()
            .cursor(canvas_cursor)
            .when_some(state.focus.as_ref(), |d, handle| d.track_focus(handle))
            .tab_index(0)
            .drag_over::<VaultItemDrag>(|s, _, _, cx| {
                s.border_2().border_color(cx.theme().colors.accent.opacity(0.6))
            })
            .drag_over::<PaletteDrag>(|s, _, _, cx| {
                s.border_2().border_color(cx.theme().colors.accent.opacity(0.4))
            })
            .on_key_down(cx.listener(move |view, ev: &KeyDownEvent, window, cx| {
                view.handle_moodboard_key(slot, bp_key.clone(), ev, window, cx);
            }))
            .on_pinch(cx.listener(move |view, ev: &PinchEvent, window, cx| {
                let pane = &mut view.moodboard_panes[slot];
                let b = *pane.canvas_bounds.borrow();
                if pane.touch_active {
                    pane.touch_active = false;
                    pane.gesture = None;
                    pane.working_board = None;
                }
                pane.viewport = pane
                    .pinch
                    .apply(pane.viewport, ev, b.origin, ZOOM_LIMITS, window);
                cx.stop_propagation();
                cx.notify();
            }))
            .on_scroll(cx.listener(move |view, ev: &ScrollEvent, _, cx| {
                let b = *view.moodboard_panes[slot].canvas_bounds.borrow();
                let pixel = match ev.delta {
                    ScrollDelta::Lines(lines) => point(px(lines.x * 24.0), px(lines.y * 24.0)),
                    ScrollDelta::Pixels(d) => d,
                };
                if ev.modifiers.control || ev.modifiers.platform {
                    let about = ev.position - b.origin;
                    let factor = (1.0 + f32::from(pixel.y) * 0.005).clamp(0.5, 2.0);
                    view.moodboard_panes[slot].viewport = clamp_zoom(
                        view.moodboard_panes[slot].viewport,
                        factor,
                        (f32::from(about.x), f32::from(about.y)),
                    );
                } else {
                    view.moodboard_panes[slot].viewport = view.moodboard_panes[slot]
                        .viewport
                        .panned((f32::from(pixel.x), f32::from(pixel.y)));
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .on_drop(cx.listener(move |view, drag: &PaletteDrag, window, cx| {
                let pt = view.moodboard_panes[slot].screen_to_canvas(window.mouse_position());
                view.place_palette_item(slot, bp_pal.clone(), drag.kind, pt, window, cx);
            }))
            .on_drop(cx.listener(move |view, drag: &VaultItemDrag, window, cx| {
                let pt = view.moodboard_panes[slot].screen_to_canvas(window.mouse_position());
                view.drop_vault_item_on_moodboard(slot, bp_vault.clone(), drag, pt, window, cx);
            }))
            .on_drop(cx.listener(move |view, paths: &ExternalPaths, window, cx| {
                let (x, y) = view.moodboard_panes[slot].screen_to_canvas(window.mouse_position());
                for (i, abs) in paths.paths().iter().enumerate() {
                    if classify_asset(abs).is_none() {
                        continue;
                    }
                    let Ok(bytes) = std::fs::read(abs) else {
                        continue;
                    };
                    let stem = abs.file_stem().and_then(|s| s.to_str());
                    let ext = abs.extension().and_then(|s| s.to_str()).unwrap_or("bin");
                    let offset = i as f32 * 28.0;
                    match view.insert_moodboard_asset(
                        slot,
                        &bp_ext,
                        stem,
                        ext,
                        &bytes,
                        (x + offset, y + offset),
                        cx,
                    ) {
                        Ok(()) => view.set_notice("Asset added to board", cx),
                        Err(err) => view.set_status(err, cx),
                    }
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |view, ev: &MouseDownEvent, window, cx| {
                    if !view.flush_moodboard_edit(slot, cx) {
                        return;
                    }
                    let pt = view.moodboard_panes[slot].screen_to_canvas(ev.position);
                    let tol = 12.0 / view.moodboard_panes[slot].viewport.zoom.max(0.2);
                    let hit_stroke = view
                        .current_moodboard(slot, &bp_ctx)
                        .and_then(|b| b.hit_test_stroke(pt, tol));
                    let hit_conn = if hit_stroke.is_none() {
                        view.current_moodboard(slot, &bp_ctx)
                            .and_then(|b| b.hit_test_connector(pt, tol))
                    } else {
                        None
                    };
                    let bp1 = bp_ctx.clone();
                    let bp2 = bp_ctx.clone();
                    let bp3 = bp_ctx.clone();
                    let bp4 = bp_ctx.clone();
                    let mut actions = Vec::new();
                    if let Some(stroke_id) = hit_stroke {
                        view.moodboard_panes[slot].selected =
                            Some(BoardSelection::Stroke(stroke_id.clone()));
                        let bp_s = bp_ctx.clone();
                        actions.push(
                            Action::new("Delete drawing", IconName::Trash, move |v, w, cx| {
                                v.moodboard_panes[slot].selected =
                                    Some(BoardSelection::Stroke(stroke_id.clone()));
                                v.delete_moodboard_selection(slot, bp_s.clone(), w, cx);
                            })
                            .danger(),
                        );
                    } else if let Some(conn_id) = hit_conn {
                        view.moodboard_panes[slot].selected =
                            Some(BoardSelection::Connector(conn_id.clone()));
                        let cid_lbl = conn_id.clone();
                        let bp_c = bp_ctx.clone();
                        actions.push(Action::new(
                            "Edit arrow label",
                            IconName::PenLine,
                            move |v, w, cx| {
                                v.begin_moodboard_inline_edit(
                                    slot,
                                    InlineEditTarget::ConnectorLabel(cid_lbl.clone()),
                                    w,
                                    cx,
                                );
                            },
                        ));
                        actions.push(
                            Action::new("Delete arrow", IconName::Trash, move |v, w, cx| {
                                v.moodboard_panes[slot].selected =
                                    Some(BoardSelection::Connector(conn_id.clone()));
                                v.delete_moodboard_selection(slot, bp_c.clone(), w, cx);
                            })
                            .danger(),
                        );
                    }
                    actions.extend([
                        Action::new("New note here", IconName::StickyNote, move |v, w, cx| {
                            v.place_palette_item(slot, bp1.clone(), PaletteItemKind::Note, pt, w, cx);
                        }),
                        Action::new("Add column here", IconName::Columns2, move |v, w, cx| {
                            v.place_palette_item(slot, bp2.clone(), PaletteItemKind::Column, pt, w, cx);
                        }),
                        Action::new("Paste image", IconName::Image, move |v, w, cx| {
                            v.paste_moodboard_image(slot, bp3.clone(), Some(pt), w, cx);
                        }),
                        Action::new("Fit board to view", IconName::Maximize2, move |v, _, cx| {
                            v.moodboard_fit_content(slot, &bp4, cx);
                        }),
                    ]);
                    if view.moodboard_panes[slot].history.borrow().can_undo() {
                        actions.push(Action::new("Undo", IconName::Undo2, move |v, w, cx| {
                            v.moodboard_undo(slot, w, cx);
                        }));
                    }
                    if view.moodboard_panes[slot].history.borrow().can_redo() {
                        actions.push(Action::new("Redo", IconName::Redo2, move |v, w, cx| {
                            v.moodboard_redo(slot, w, cx);
                        }));
                    }
                    view.show_context_actions(ev, window, actions, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |view, ev: &MouseDownEvent, _, _| {
                    view.moodboard_panes[slot].gesture = Some(CanvasGesture::Pan {
                        start_screen: ev.position,
                        last: ev.position,
                        moved: false,
                    });
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, ev: &MouseDownEvent, window, cx| {
                    if !view.flush_moodboard_edit(slot, cx) {
                        return;
                    }
                    view.focus_moodboard(slot, window, cx);
                    let canvas_pt = view.moodboard_panes[slot].screen_to_canvas(ev.position);
                    let tool = view.moodboard_panes[slot].tool;
                    let tol = 12.0 / view.moodboard_panes[slot].viewport.zoom.max(0.2);
                    match tool {
                        MoodboardTool::Draw => {
                            if let Some(saved) = view.current_moodboard(slot, &bp_down) {
                                let color = hue_hex(view.moodboard_panes[slot].draw_hue).to_owned();
                                let width = view.moodboard_panes[slot].draw_width;
                                view.moodboard_panes[slot].working_board = Some(saved);
                                view.moodboard_panes[slot].gesture = Some(CanvasGesture::Draw {
                                    color,
                                    width,
                                    points: vec![canvas_pt],
                                });
                            }
                        }
                        MoodboardTool::Connect => {
                            if let Some(saved) = view.current_moodboard(slot, &bp_down) {
                                let from = snap_endpoint(
                                    canvas_pt,
                                    &saved.items,
                                    18.0 / view.moodboard_panes[slot].viewport.zoom.max(0.2),
                                );
                                view.moodboard_panes[slot].working_board = Some(saved);
                                view.moodboard_panes[slot].gesture = Some(CanvasGesture::Connect {
                                    from,
                                    current_canvas: canvas_pt,
                                    snapped_to: None,
                                });
                            }
                        }
                        MoodboardTool::Pointer => {
                            if view.try_select_stroke_at(slot, &bp_down, ev.position, 12.0, window, cx)
                            {
                                return;
                            }
                            if let Some(saved) = view.current_moodboard(slot, &bp_down)
                                && let Some(id) = saved.hit_test_connector(canvas_pt, tol)
                            {
                                view.moodboard_panes[slot].selected =
                                    Some(BoardSelection::Connector(id.clone()));
                                if let Some(link) = saved.links.iter().find(|l| l.id == id)
                                    && (matches!(link.from, ConnectorEndpoint::Free { .. })
                                        || matches!(link.to, ConnectorEndpoint::Free { .. }))
                                {
                                    let orig_from = link.from.clone();
                                    let orig_to = link.to.clone();
                                    view.moodboard_panes[slot].working_board = Some(saved.clone());
                                    view.moodboard_panes[slot].gesture =
                                        Some(CanvasGesture::MoveConnector {
                                            id,
                                            start_screen: ev.position,
                                            start_canvas: canvas_pt,
                                            orig_from,
                                            orig_to,
                                            moved: false,
                                            snapshot: saved,
                                        });
                                }
                                cx.notify();
                                return;
                            }
                            let now = Instant::now();
                            let is_dbl = view.moodboard_panes[slot]
                                .last_empty_click
                                .is_some_and(|(t, p)| {
                                    now.duration_since(t) <= DOUBLE_CLICK_WINDOW
                                        && (ev.position.x - p.x).abs() < px(10.)
                                        && (ev.position.y - p.y).abs() < px(10.)
                                });
                            if is_dbl {
                                view.moodboard_panes[slot].last_empty_click = None;
                                view.place_palette_item(
                                    slot,
                                    bp_down.clone(),
                                    PaletteItemKind::Note,
                                    canvas_pt,
                                    window,
                                    cx,
                                );
                            } else {
                                view.moodboard_panes[slot].last_empty_click =
                                    Some((now, ev.position));
                                view.moodboard_panes[slot].selected = None;
                                view.moodboard_panes[slot].gesture = Some(CanvasGesture::Pan {
                                    start_screen: ev.position,
                                    last: ev.position,
                                    moved: false,
                                });
                                cx.notify();
                            }
                        }
                    }
                }),
            )
            .child(grid_layer)
            .children(
                (0..board.columns.len())
                    .filter(|&idx| visible(board.column_rect(idx)))
                    .map(|idx| {
                        let highlight =
                            hovered_col.as_deref() == Some(board.columns[idx].id.as_str());
                        self.moodboard_column_view(slot, board_path, board, idx, vp, highlight, cx)
                    }),
            )
            .children(
                board
                    .items
                    .iter()
                    .filter(|item| dragged_item_id != Some(item.id.as_str()))
                    .chain(
                        board
                            .items
                            .iter()
                            .filter(|item| dragged_item_id == Some(item.id.as_str())),
                    )
                    .filter(|item| visible((item.x, item.y, item.w, item.h)))
                    .map(|item| self.moodboard_item_view(slot, board_path, board, item, vp, vault, cx)),
            )
            .child(vector_layer)
            .when_some(selected_stroke_box, |canvas_el, (stroke_id, tl, br)| {
                let bp_s = board_path.to_owned();
                let sid_drag = stroke_id.clone();
                let sid_del = stroke_id.clone();
                let bp_s_drag = board_path.to_owned();
                canvas_el
                    .child(
                        div()
                            .id(SharedString::from(format!("mb-str-hit-{stroke_id}")))
                            .debug_selector(|| "moodboard-selected-stroke".into())
                            .absolute()
                            .left(px(tl.0))
                            .top(px(tl.1))
                            .w(px((br.0 - tl.0).max(16.0)))
                            .h(px((br.1 - tl.1).max(16.0)))
                            .cursor_move()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |view, ev: &MouseDownEvent, window, cx| {
                                    if view.moodboard_panes[slot].tool != MoodboardTool::Pointer {
                                        return;
                                    }
                                    cx.stop_propagation();
                                    view.focus_moodboard(slot, window, cx);
                                    if let Some(saved) = view.current_moodboard(slot, &bp_s_drag)
                                        && let Some(orig_points) = saved
                                            .strokes
                                            .iter()
                                            .find(|s| s.id == sid_drag)
                                            .map(|s| s.points.clone())
                                    {
                                        let start_canvas = view.moodboard_panes[slot]
                                            .screen_to_canvas(ev.position);
                                        view.moodboard_panes[slot].working_board =
                                            Some(saved.clone());
                                        view.moodboard_panes[slot].gesture =
                                            Some(CanvasGesture::MoveStroke {
                                                id: sid_drag.clone(),
                                                start_screen: ev.position,
                                                start_canvas,
                                                orig_points,
                                                moved: false,
                                                snapshot: saved,
                                            });
                                    }
                                    cx.notify();
                                }),
                            ),
                    )
                    .child(
                        stop_mouse_down(
                            div()
                                .occlude()
                                .absolute()
                                .left(px(br.0 - 12.0))
                                .top(px(tl.1 - 14.0)),
                        )
                        .child(Cutout::floating(
                            ("mb-stroke-actions", slot),
                            div()
                                .debug_selector(|| "moodboard-stroke-delete".into())
                                .p_0p5()
                                .child(
                                    IconButton::new(
                                        format!("mb-str-del-{sid_del}"),
                                        IconName::X,
                                    )
                                    .size(ControlSize::Sm)
                                    .tooltip("Delete drawing (Del)")
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        view.moodboard_panes[slot].selected =
                                            Some(BoardSelection::Stroke(sid_del.clone()));
                                        view.delete_moodboard_selection(
                                            slot,
                                            bp_s.clone(),
                                            window,
                                            cx,
                                        );
                                    })),
                                ),
                        )),
                    )
            })
            .when_some(selected_connector_overlay, |canvas_el, (conn_id, a, b)| {
                let mid = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
                let cid_lbl = conn_id.clone();
                let cid_del = conn_id.clone();
                let bp_c = board_path.to_owned();
                let bar = row()
                    .p_0p5()
                    .gap_0p5()
                    .child(
                        IconButton::new(format!("mb-conn-lbl-{cid_lbl}"), IconName::PenLine)
                            .size(ControlSize::Sm)
                            .tooltip("Edit arrow label")
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.begin_moodboard_inline_edit(
                                    slot,
                                    InlineEditTarget::ConnectorLabel(cid_lbl.clone()),
                                    window,
                                    cx,
                                );
                            })),
                    )
                    .child(
                        div()
                            .debug_selector(|| "moodboard-connector-delete".into())
                            .child(
                                IconButton::new(
                                    format!("mb-conn-del-{cid_del}"),
                                    IconName::X,
                                )
                                .size(ControlSize::Sm)
                                .tooltip("Delete arrow (Del)")
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.moodboard_panes[slot].selected =
                                        Some(BoardSelection::Connector(cid_del.clone()));
                                    view.delete_moodboard_selection(
                                        slot,
                                        bp_c.clone(),
                                        window,
                                        cx,
                                    );
                                })),
                            ),
                    );
                canvas_el.child(
                    stop_mouse_down(
                        div()
                            .occlude()
                            .absolute()
                            .left(px(mid.0 - 28.0))
                            .top(px(mid.1 - 36.0)),
                    )
                    .child(Cutout::floating(("mb-conn-actions", slot), bar)),
                )
            })
            .children(link_labels.into_iter().map(|(mid, link_id, label)| {
                let editing = state.inline_edit.as_ref().filter(|e| {
                    matches!(&e.target, InlineEditTarget::ConnectorLabel(id) if id == &link_id)
                });
                let lid = link_id.clone();
                if let Some(edit) = editing {
                    stop_mouse_down(
                        div()
                            .id(SharedString::from(format!("mb-lnk-edit-{link_id}")))
                            .occlude()
                            .absolute()
                            .left(px(mid.0 - 70.0))
                            .top(px(mid.1 - 16.0))
                            .w(px(140.)),
                    )
                    .child(Field::new(&edit.primary).compact())
                } else {
                    let lbl_px = px((11.0 * vp.zoom).clamp(6.0, 18.0));
                    stop_mouse_down(
                        div()
                            .id(SharedString::from(format!("mb-lnk-lbl-{link_id}")))
                            .absolute()
                            .left(px(mid.0 - 36.0 * vp.zoom.clamp(0.5, 1.3)))
                            .top(px(mid.1 - 12.0 * vp.zoom.clamp(0.5, 1.3)))
                            .px(px((6.0 * vp.zoom).clamp(2.5, 10.0)))
                            .py(px((2.0 * vp.zoom).clamp(1.0, 4.0)))
                            .rounded_full()
                            .bg(colors.surface)
                            .shadow(paper_shadows(cx))
                            .text_size(lbl_px)
                            .cursor_pointer()
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.begin_moodboard_inline_edit(
                                    slot,
                                    InlineEditTarget::ConnectorLabel(lid.clone()),
                                    window,
                                    cx,
                                );
                            })),
                    )
                    .child(label)
                }
            }))
            .child(capture_layer)
    }

    #[allow(clippy::too_many_arguments)]
    fn moodboard_column_view(
        &self,
        slot: usize,
        board_path: &Path,
        board: &Moodboard,
        col_idx: usize,
        vp: Viewport,
        drop_highlight: bool,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let colors = &cx.theme().colors;
        let state = &self.moodboard_panes[slot];
        let col = &board.columns[col_idx];
        let (x, y, w, h) = board.column_rect(col_idx);
        let (vx, vy) = vp.to_view((x, y));
        let zoom = vp.zoom;
        let selected =
            matches!(&state.selected, Some(BoardSelection::Column(id)) if id == &col.id);
        let editing_title = state.inline_edit.as_ref().filter(|e| {
            matches!(&e.target, InlineEditTarget::ColumnTitle(id) if id == &col.id)
        });
        let col_id_sel = col.id.clone();
        let col_id_drag = col.id.clone();
        let col_id_resize = col.id.clone();
        let col_id_edit = col.id.clone();
        let col_id_add = col.id.clone();
        let col_id_del = col.id.clone();
        let col_id_ctx = col.id.clone();
        let bp_add = board_path.to_owned();
        let bp_del = board_path.to_owned();
        let bp_ctx = board_path.to_owned();
        let bp_drag = board_path.to_owned();
        let bp_resize = board_path.to_owned();
        let screen_w = w * zoom;
        let show_col_actions = screen_w >= 120.0;
        let show_col_count = screen_w >= 170.0 && !col.items.is_empty();
        let col_count = col.items.len();
        let col_radius = corner_radius(cx) * 1.15 * zoom.clamp(0.45, 1.35);
        let resize_grip = if self.mobile.is_some() {
            px(20.)
        } else {
            px((12.0 * zoom).clamp(7.0, 14.0))
        };

        column()
            .id(SharedString::from(format!("mb-col-{}", col.id)))
            .debug_selector(move || format!("moodboard-col/{col_id_sel}"))
            .absolute()
            .left(px(vx))
            .top(px(vy))
            .w(px(screen_w))
            .h(px(h * zoom))
            .rounded(col_radius)
            .bg(colors.surface.opacity(0.72))
            .shadow(paper_shadows(cx))
            .border_1()
            .border_color(if drop_highlight || selected {
                colors.accent
            } else {
                colors.border.opacity(0.45)
            })
            .cursor_move()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |view, ev: &MouseDownEvent, window, cx| {
                    let bp = bp_ctx.clone();
                    let cid1 = col_id_ctx.clone();
                    let cid2 = col_id_ctx.clone();
                    let actions = vec![
                        Action::new("Rename column", IconName::PenLine, move |v, w, cx| {
                            v.begin_moodboard_inline_edit(
                                slot,
                                InlineEditTarget::ColumnTitle(cid1.clone()),
                                w,
                                cx,
                            );
                        }),
                        Action::new("Remove column", IconName::Trash, move |v, w, cx| {
                            if let Some(before) = v.current_moodboard(slot, &bp) {
                                let mut next = before.clone();
                                next.delete_column(&cid2);
                                v.commit_moodboard_change(slot, bp.clone(), before, next, w, cx);
                            }
                        })
                        .danger(),
                    ];
                    view.show_context_actions(ev, window, actions, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, ev: &MouseDownEvent, window, cx| {
                    if view.moodboard_panes[slot].tool != MoodboardTool::Pointer {
                        return;
                    }
                    cx.stop_propagation();
                    if !view.flush_moodboard_edit(slot, cx) {
                        return;
                    }
                    if view.try_select_stroke_at(slot, &bp_drag, ev.position, 8.0, window, cx) {
                        return;
                    }
                    view.focus_moodboard(slot, window, cx);
                    view.moodboard_panes[slot].selected =
                        Some(BoardSelection::Column(col_id_drag.clone()));
                    if let Some(saved) = view.current_moodboard(slot, &bp_drag)
                        && let Some(orig) = saved.columns.iter().find(|c| c.id == col_id_drag)
                    {
                        let start_canvas =
                            view.moodboard_panes[slot].screen_to_canvas(ev.position);
                        let orig_pos = (orig.x, orig.y);
                        view.moodboard_panes[slot].working_board = Some(saved.clone());
                        view.moodboard_panes[slot].gesture = Some(CanvasGesture::MoveColumn {
                            id: col_id_drag.clone(),
                            start_screen: ev.position,
                            start_canvas,
                            orig_pos,
                            moved: false,
                            snapshot: saved,
                        });
                    }
                    cx.notify();
                }),
            )
            .child(
                row()
                    .id(SharedString::from(format!("mb-col-hdr-{}", col.id)))
                    .h(px(COLUMN_HEADER_H * zoom))
                    .px(px((12.0 * zoom).clamp(3.0, 18.0)))
                    .gap(px((4.0 * zoom).clamp(1.0, 8.0)))
                    .items_center()
                    .overflow_hidden()
                    .child(if let Some(edit) = editing_title {
                        stop_mouse_down(div().flex_1().min_w_0())
                            .child(Field::new(&edit.primary).compact())
                            .into_any_element()
                    } else {
                        div()
                            .id(SharedString::from(format!("mb-col-title-{}", col.id)))
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px((13.0 * zoom).clamp(5.0, 24.0)))
                            .cursor_move()
                            .on_click(cx.listener(move |view, ev: &ClickEvent, window, cx| {
                                if ev.click_count() >= 2 {
                                    cx.stop_propagation();
                                    view.begin_moodboard_inline_edit(
                                        slot,
                                        InlineEditTarget::ColumnTitle(col_id_edit.clone()),
                                        window,
                                        cx,
                                    );
                                }
                            }))
                            .child(col.title.clone())
                            .into_any_element()
                    })
                    .when(show_col_count && editing_title.is_none(), |hdr| {
                        hdr.child(
                            div()
                                .flex_shrink_0()
                                .text_size(px((11.0 * zoom).clamp(5.0, 18.0)))
                                .text_color(colors.fg_muted)
                                .child(col_count.to_string()),
                        )
                    })
                    .when(show_col_actions, |hdr| {
                        hdr.child(
                            stop_mouse_down(div().flex_shrink_0()).child(
                                IconButton::new(format!("mb-col-add-{}", col.id), IconName::Plus)
                                    .size(ControlSize::Sm)
                                    .tooltip("Add note to column")
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        let Some(before) = view.current_moodboard(slot, &bp_add)
                                        else {
                                            return;
                                        };
                                        let mut next = before.clone();
                                        let item_id = next.add_item(BoardItem {
                                            kind: BoardItemKind::Note,
                                            w: 272.0,
                                            h: 112.0,
                                            ..Default::default()
                                        });
                                        next.attach_item_to_column(&item_id, &col_id_add, None);
                                        view.moodboard_panes[slot].working_board =
                                            Some(next.clone());
                                        let bp = bp_add.clone();
                                        view.mutate_board(
                                            window,
                                            cx,
                                            move |vault| vault.save_moodboard(&bp, next),
                                            move |view, (), window, cx| {
                                                view.record_moodboard_change(slot, before);
                                                view.moodboard_panes[slot].working_board = None;
                                                view.begin_moodboard_inline_edit(
                                                    slot,
                                                    InlineEditTarget::Note(item_id),
                                                    window,
                                                    cx,
                                                );
                                            },
                                        );
                                    })),
                            ),
                        )
                        .when(selected, |hdr| {
                            hdr.child(
                                stop_mouse_down(div().flex_shrink_0()).child(
                                    IconButton::new(
                                        format!("mb-col-del-{}", col_id_del),
                                        IconName::X,
                                    )
                                    .size(ControlSize::Sm)
                                    .tooltip("Remove column")
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        view.moodboard_panes[slot].selected =
                                            Some(BoardSelection::Column(col_id_del.clone()));
                                        view.delete_moodboard_selection(
                                            slot,
                                            bp_del.clone(),
                                            window,
                                            cx,
                                        );
                                    })),
                                ),
                            )
                        })
                    }),
            )
            // Right-edge resize handle straddling the right border so child cards
            // never cover it even at low zoom, plus a visible corner grip when selected.
            .child(
                div()
                    .id(SharedString::from(format!("mb-col-resize-{}", col_id_resize)))
                    .debug_selector({
                        let id = col_id_resize.clone();
                        move || format!("moodboard-col-resize/{id}")
                    })
                    .absolute()
                    .top_1()
                    .bottom_0()
                    .right(-px(4.))
                    .w(px(10.))
                    .cursor_ew_resize()
                    .hover(|s| s.bg(colors.accent.opacity(0.3)))
                    .rounded_r(col_radius)
                    .when(selected, |handle| {
                        handle.child(
                            div()
                                .absolute()
                                .right(px(4.))
                                .bottom_0()
                                .size(resize_grip)
                                .bg(colors.accent.opacity(0.85))
                                .rounded_tl(px(4.)),
                        )
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |view, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            if !view.flush_moodboard_edit(slot, cx) {
                                return;
                            }
                            view.moodboard_panes[slot].selected =
                                Some(BoardSelection::Column(col_id_resize.clone()));
                            if let Some(saved) = view.current_moodboard(slot, &bp_resize)
                                && let Some(orig) =
                                    saved.columns.iter().find(|c| c.id == col_id_resize)
                            {
                                let start_canvas =
                                    view.moodboard_panes[slot].screen_to_canvas(ev.position);
                                let orig_width = orig.width;
                                view.moodboard_panes[slot].working_board = Some(saved.clone());
                                view.moodboard_panes[slot].gesture =
                                    Some(CanvasGesture::ResizeColumn {
                                        id: col_id_resize.clone(),
                                        start_screen: ev.position,
                                        start_canvas,
                                        orig_width,
                                        moved: false,
                                        snapshot: saved,
                                    });
                            }
                            cx.notify();
                        }),
                    ),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn moodboard_item_view(
        &self,
        slot: usize,
        board_path: &Path,
        _board: &Moodboard,
        item: &BoardItem,
        vp: Viewport,
        vault: &Vault,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let colors = &cx.theme().colors;
        let state = &self.moodboard_panes[slot];
        let (vx, vy) = vp.to_view((item.x, item.y));
        let zoom = vp.zoom;
        let selected =
            matches!(&state.selected, Some(BoardSelection::Item(id)) if id == &item.id);
        let editing_this = state.inline_edit.as_ref().filter(|e| match &e.target {
            InlineEditTarget::Note(id)
            | InlineEditTarget::Swatch(id)
            | InlineEditTarget::Link(id)
            | InlineEditTarget::ChecklistAdd(id) => id == &item.id,
            _ => false,
        });
        let selector = item.id.clone();
        let item_id = item.id.clone();
        let item_id_resize = item.id.clone();
        let item_id_del = item.id.clone();
        let item_id_ctx = item.id.clone();
        let bp_down = board_path.to_owned();
        let bp_resize = board_path.to_owned();
        let bp_del = board_path.to_owned();
        let bp_ctx = board_path.to_owned();
        let bp_check = board_path.to_owned();
        let bp_sub = board_path.to_owned();
        let bp_swatch = board_path.to_owned();

        let resolved_rel = item
            .path
            .as_deref()
            .and_then(|p| normalized_join(board_path.parent().unwrap_or(Path::new("")), Path::new(p)));

        let screen_w = item.w * zoom;
        let card_pad = px((12.0 * zoom).clamp(3.0, 20.0));
        let card_gap = px((6.0 * zoom).clamp(1.5, 12.0));
        let title_px = px((13.0 * zoom).clamp(5.5, 24.0));
        let meta_px = px((11.5 * zoom).clamp(5.0, 20.0));
        let md_px = (12.5 * zoom).clamp(5.0, 24.0);
        let show_badge = screen_w >= 175.0;
        let show_actions = screen_w >= 115.0;
        let show_icon = screen_w >= 95.0;
        let show_body = zoom >= 0.24;

        let content: AnyElement = match item.kind {
            BoardItemKind::Note => {
                if let Some(edit) = editing_this {
                    stop_mouse_down(
                        column()
                            .debug_selector(|| "moodboard-inline-editor".into())
                            .size_full()
                            .p_2()
                            .gap_1p5()
                            .capture_key_down(cx.listener(
                                move |view, ev: &KeyDownEvent, window, cx| {
                                    if ev.keystroke.key == "escape"
                                        || (ev.keystroke.key == "enter"
                                            && ev.keystroke.modifiers.secondary(cx))
                                    {
                                        cx.stop_propagation();
                                        view.commit_moodboard_inline_edit(slot, window, cx);
                                    }
                                },
                            )),
                    )
                    .child(Field::new(&edit.primary).compact())
                    .when_some(edit.secondary.as_ref(), |c, body| {
                        c.child(div().flex_1().min_h_0().child(Field::new(body)))
                    })
                    .into_any_element()
                } else {
                    let title = item.title.as_deref().unwrap_or("").trim();
                    let body = item.text.as_deref().unwrap_or("").trim();
                    let note_path = board_path
                        .parent()
                        .unwrap_or(Path::new(""))
                        .join(format!(".note-{}.md", item.id));
                    column()
                        .p(card_pad)
                        .gap(card_gap)
                        .size_full()
                        .overflow_hidden()
                        .when(!title.is_empty(), |c| {
                            c.child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(title_px)
                                    .truncate()
                                    .child(title.to_owned()),
                            )
                        })
                        .child(if body.is_empty() && title.is_empty() {
                            div()
                                .flex_1()
                                .min_h_0()
                                .text_size(meta_px)
                                .text_color(colors.fg_muted)
                                .child("Double-click to write…")
                                .into_any_element()
                        } else if !body.is_empty() && show_body {
                            div()
                                .relative()
                                .flex_1()
                                .min_h_0()
                                .overflow_hidden()
                                .child(self.reading_view_scaled(
                                    slot,
                                    &note_path,
                                    body,
                                    ReadingMode::ReadOnly,
                                    templates::builtin(Kind::Text)
                                        .style
                                        .markdown(&DEFAULT_STYLE),
                                    Some(md_px),
                                    cx,
                                ))
                                .child(card_bottom_fade(colors.surface, zoom))
                                .into_any_element()
                        } else {
                            div().into_any_element()
                        })
                        .into_any_element()
                }
            }
            BoardItemKind::Asset => {
                let abs = resolved_rel
                    .as_deref()
                    .and_then(|path| self.board_image_path(vault, path));
                let is_img = abs
                    .as_deref()
                    .is_some_and(|p| classify_asset(p) == Some(AssetKind::Image));
                column()
                    .size_full()
                    .overflow_hidden()
                    .when_else(
                        is_img && abs.is_some(),
                        |c| {
                            c.child(
                                div()
                                    .w_full()
                                    .flex_1()
                                    .min_h_0()
                                    .child(super::markdown_images::BoardPicture(abs.unwrap())),
                            )
                        },
                        |c| {
                            c.p(card_pad)
                                .justify_center()
                                .items_center()
                                .gap(card_gap)
                                .when(show_icon, |c| {
                                    c.child(icon(IconName::Image, colors.fg_muted).size(IconSize::Lg))
                                })
                                .child(
                                    div()
                                        .text_size(meta_px)
                                        .text_color(colors.fg_muted)
                                        .truncate()
                                        .child(
                                            item.path
                                                .clone()
                                                .unwrap_or_else(|| "Missing asset".into()),
                                        ),
                                )
                        },
                    )
                    .when_some(
                        item.caption
                            .as_ref()
                            .filter(|s| !s.is_empty() && show_body),
                        |c, cap| {
                            c.child(
                                div()
                                    .px(px((8.0 * zoom).clamp(3.0, 14.0)))
                                    .py(px((4.0 * zoom).clamp(1.5, 8.0)))
                                    .text_size(meta_px)
                                    .text_color(colors.fg_muted)
                                    .truncate()
                                    .child(cap.clone()),
                            )
                        },
                    )
                    .into_any_element()
            }
            BoardItemKind::Doc => {
                let entry = resolved_rel.as_ref().and_then(|p| vault.entries.get(p));
                let kanban_ref = resolved_rel.as_ref().and_then(|p| vault.kanbans.get(p));
                let title = entry
                    .map(|e| e.title.clone())
                    .or_else(|| {
                        kanban_ref.and_then(|(b, _)| {
                            resolved_rel
                                .as_ref()
                                .map(|p| super::kanban_view::board_title(p, b))
                        })
                    })
                    .or_else(|| item.title.clone())
                    .or_else(|| item.path.clone())
                    .unwrap_or_else(|| "Document".into());
                let (glyph, kind_label) = if kanban_ref.is_some() {
                    (IconName::Columns2, "Kanban")
                } else {
                    (IconName::FileText, entry.map_or("File", |e| e.kind.label()))
                };
                let open_target = resolved_rel.clone();
                let rendered_body: Option<AnyElement> = if !show_body {
                    None
                } else if let Some((kb, _)) = kanban_ref {
                    Some(
                        div()
                            .text_size(meta_px)
                            .text_color(colors.fg_muted)
                            .child(format!(
                                "{} cols · {} cards",
                                kb.columns.len(),
                                kb.total_cards()
                            ))
                            .into_any_element(),
                    )
                } else {
                    match (resolved_rel.as_ref(), entry) {
                        (Some(doc_path), Some(entry)) if entry.kind == Kind::Manuscript => {
                            let chapters = vault.chapters(doc_path);
                            let count = chapters.len();
                            let names: Vec<String> =
                                chapters.into_iter().take(4).map(|ch| ch.title).collect();
                            Some(
                                column()
                                    .gap(px((4.0 * zoom).clamp(1.0, 8.0)))
                                    .child(
                                        div()
                                            .text_size(meta_px)
                                            .text_color(colors.fg_muted)
                                            .child(format!(
                                                "{count} {}",
                                                if count == 1 { "chapter" } else { "chapters" }
                                            )),
                                    )
                                    .children(names.into_iter().map(|ch_title| {
                                        div()
                                            .truncate()
                                            .text_size(meta_px)
                                            .text_color(colors.fg_muted)
                                            .child(format!("• {ch_title}"))
                                    }))
                                    .into_any_element(),
                            )
                        }
                        (Some(doc_path), Some(entry)) => {
                            let (preview_md, start_offset): (String, usize) = match entry.kind {
                                Kind::Wiki => {
                                    let body = vault.editor_text(doc_path, &entry.text);
                                    if has_meaningful_markdown(&body) {
                                        (body, 0)
                                    } else {
                                        (String::new(), 0)
                                    }
                                }
                                Kind::Card => {
                                    let raw = templates::without_binding(&entry.text);
                                    let cid = doc_path
                                        .file_stem()
                                        .and_then(|s| s.to_str())
                                        .unwrap_or_default();
                                    let body = KanbanCard::parse(&entry.text, cid)
                                        .map(|c| c.body)
                                        .unwrap_or_default();
                                    let start = if body.is_empty() {
                                        raw.len()
                                    } else {
                                        raw.rfind(&body).unwrap_or(0)
                                    };
                                    (body, start)
                                }
                                _ => {
                                    let raw = templates::without_binding(&entry.text);
                                    let stripped = body_without_title(raw, &[&entry.title]);
                                    let start = stripped.as_ptr() as usize - raw.as_ptr() as usize;
                                    (stripped.to_owned(), start)
                                }
                            };
                            (!preview_md.trim().is_empty()).then(|| {
                                div()
                                    .relative()
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_hidden()
                                    .child(self.reading_view_scaled(
                                        slot,
                                        doc_path,
                                        &preview_md,
                                        ReadingMode::Plain {
                                            start: start_offset,
                                        },
                                        templates::builtin(entry.kind)
                                            .style
                                            .markdown(&DEFAULT_STYLE),
                                        Some(md_px),
                                        cx,
                                    ))
                                    .child(card_bottom_fade(colors.surface, zoom))
                                    .into_any_element()
                            })
                        }
                        _ => None,
                    }
                };
                let doc_del_id = item.id.clone();
                let doc_del_bp = board_path.to_owned();
                column()
                    .p(card_pad)
                    .gap(card_gap)
                    .size_full()
                    .overflow_hidden()
                    .child(
                        row()
                            .gap(px((4.0 * zoom).clamp(1.5, 8.0)))
                            .items_center()
                            .when(show_icon, |r| {
                                r.child(icon(glyph, colors.accent).size(IconSize::Sm))
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(title_px)
                                    .child(title),
                            )
                            .when(show_badge, |r| {
                                r.child(badge(kind_label, Tone::Neutral, cx))
                            })
                            .when(show_actions, |r| {
                                r.when_some(open_target, |r, target| {
                                    r.child(
                                        stop_mouse_down(div().flex_shrink_0()).child(
                                            IconButton::new(
                                                format!("mb-doc-open-{}", item.id),
                                                IconName::ArrowUpRight,
                                            )
                                            .size(ControlSize::Sm)
                                            .tooltip("Open document")
                                            .on_click(cx.listener(move |view, _, window, cx| {
                                                let page = view
                                                    .vault
                                                    .as_ref()
                                                    .and_then(|v| Self::page_for_path(v, &target));
                                                match page {
                                                    Some(Page::Document(d)) => view.open_link(
                                                        slot,
                                                        d,
                                                        window.modifiers().secondary(cx),
                                                        window,
                                                        cx,
                                                    ),
                                                    Some(other) => view.open_project_page(
                                                        slot,
                                                        other,
                                                        window.modifiers().secondary(cx),
                                                        window,
                                                        cx,
                                                    ),
                                                    None => {}
                                                }
                                            })),
                                        ),
                                    )
                                })
                                .when(selected && editing_this.is_none(), |r| {
                                    r.child(
                                        stop_mouse_down(div().flex_shrink_0()).child(
                                            IconButton::new(
                                                format!("mb-doc-del-{}", doc_del_id),
                                                IconName::X,
                                            )
                                            .size(ControlSize::Sm)
                                            .tooltip("Remove from board")
                                            .on_click(cx.listener(move |view, _, window, cx| {
                                                view.moodboard_panes[slot].selected =
                                                    Some(BoardSelection::Item(doc_del_id.clone()));
                                                view.delete_moodboard_selection(
                                                    slot,
                                                    doc_del_bp.clone(),
                                                    window,
                                                    cx,
                                                );
                                            })),
                                        ),
                                    )
                                })
                            }),
                    )
                    .when_some(rendered_body, |c, body| c.child(body))
                    .into_any_element()
            }
            BoardItemKind::Board => {
                let sub = resolved_rel
                    .as_ref()
                    .and_then(|p| vault.moodboards.get(p).map(|(b, _)| (p.clone(), b)));
                let title = sub
                    .as_ref()
                    .map(|(p, b)| board_display_title(p, b))
                    .or_else(|| item.title.clone())
                    .unwrap_or_else(|| "Sub-board".into());
                let meta = sub
                    .as_ref()
                    .map(|(_, b)| format!("{} items · {} cols", b.items.len(), b.columns.len()))
                    .unwrap_or_else(|| "Missing board".into());
                let open_sub = sub.map(|(p, _)| p);
                column()
                    .p(card_pad)
                    .gap(card_gap)
                    .size_full()
                    .overflow_hidden()
                    .justify_center()
                    .child(
                        row()
                            .gap(card_gap)
                            .items_center()
                            .when(show_icon, |r| {
                                r.child(icon(IconName::LayoutGrid, colors.accent).size(IconSize::Md))
                            })
                            .child(
                                column()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_size(title_px)
                                            .child(title),
                                    )
                                    .when(show_body, |c| {
                                        c.child(
                                            div()
                                                .truncate()
                                                .text_size(meta_px)
                                                .text_color(colors.fg_muted)
                                                .child(meta),
                                        )
                                    }),
                            ),
                    )
                    .when_some(open_sub.filter(|_| show_actions && zoom >= 0.6), |c, sub_path| {
                        c.child(
                            stop_mouse_down(div().self_start()).child(
                                Button::new(format!("mb-sub-open-{}", item.id), "Open")
                                    .size(ControlSize::Sm)
                                    .variant(ButtonVariant::Subtle)
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        view.open_sub_moodboard(
                                            slot,
                                            &bp_sub,
                                            sub_path.clone(),
                                            window,
                                            cx,
                                        );
                                    })),
                            ),
                        )
                    })
                    .into_any_element()
            }
            BoardItemKind::Checklist => {
                let title = item.title.as_deref().unwrap_or("To-do");
                let add_id = item.id.clone();
                let done = item.checklist.iter().filter(|e| e.checked).count();
                let total = item.checklist.len();
                let compact_rows = zoom < 0.72;
                column()
                    .p(card_pad)
                    .gap(px((4.0 * zoom).clamp(1.5, 8.0)))
                    .size_full()
                    .overflow_hidden()
                    .child(
                        row()
                            .justify_between()
                            .items_center()
                            .gap(card_gap)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(title_px)
                                    .child(title.to_owned()),
                            )
                            .when(show_actions, |r| {
                                r.child(
                                    stop_mouse_down(div().flex_shrink_0()).child(
                                        IconButton::new(
                                            format!("mb-chk-add-{}", item.id),
                                            IconName::Plus,
                                        )
                                        .size(ControlSize::Sm)
                                        .tooltip("Add item")
                                        .on_click(cx.listener(move |view, _, window, cx| {
                                            view.begin_moodboard_inline_edit(
                                                slot,
                                                InlineEditTarget::ChecklistAdd(add_id.clone()),
                                                window,
                                                cx,
                                            );
                                        })),
                                    ),
                                )
                            }),
                    )
                    .when(total > 0 && show_body && !compact_rows, |c| {
                        c.child(progress_bar(
                            done as f32,
                            total as f32,
                            Some(SharedString::from(format!("{done}/{total}"))),
                            if done == total {
                                Tone::Success
                            } else {
                                Tone::Accent
                            },
                            cx,
                        ))
                    })
                    .when(show_body, |c| {
                        c.children(item.checklist.iter().enumerate().map(|(idx, entry)| {
                            let cid = item.id.clone();
                            let bp = bp_check.clone();
                            let ws = cx.weak_entity();
                            let label = clean_checklist_label(&entry.text);
                            if compact_rows {
                                let box_sz = px((11.0 * zoom).clamp(4.5, 11.0));
                                row()
                                    .gap(px((5.0 * zoom).clamp(2.0, 8.0)))
                                    .items_center()
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .size(box_sz)
                                            .rounded((box_sz * 0.25).max(px(1.)))
                                            .border_1()
                                            .border_color(if entry.checked {
                                                colors.accent
                                            } else {
                                                colors.border_strong
                                            })
                                            .bg(if entry.checked {
                                                colors.accent
                                            } else {
                                                colors.surface
                                            }),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(meta_px)
                                            .text_color(if entry.checked {
                                                colors.fg_muted
                                            } else {
                                                colors.fg
                                            })
                                            .child(label),
                                    )
                                    .into_any_element()
                            } else {
                                stop_mouse_down(div())
                                    .child(
                                        Checkbox::new(
                                            format!("mb-chk-{}-{idx}", item.id),
                                            entry.checked,
                                        )
                                        .label(label)
                                        .on_change(move |_, window, cx| {
                                            let cid = cid.clone();
                                            let bp = bp.clone();
                                            let _ = ws.update(cx, |view, cx| {
                                                if let Some(before) =
                                                    view.current_moodboard(slot, &bp)
                                                {
                                                    let mut next = before.clone();
                                                    next.toggle_checklist_entry(&cid, idx);
                                                    view.commit_moodboard_change(
                                                        slot, bp, before, next, window, cx,
                                                    );
                                                }
                                            });
                                        }),
                                    )
                                    .into_any_element()
                            }
                        }))
                    })
                    .when_some(editing_this, |c, edit| {
                        c.child(
                            stop_mouse_down(div().pt_1().capture_key_down(cx.listener(
                                move |view, ev: &KeyDownEvent, window, cx| {
                                    if ev.keystroke.key == "escape" {
                                        cx.stop_propagation();
                                        if !view.flush_moodboard_edit(slot, cx) {
                                            return;
                                        }
                                        window.focus(&view.focus, cx);
                                        cx.notify();
                                    }
                                },
                            )))
                            .child(Field::new(&edit.primary).compact()),
                        )
                    })
                    .into_any_element()
            }
            BoardItemKind::Swatch => {
                let raw_color = item.color.as_deref().unwrap_or("#d46a7e");
                let swatch = parse_board_color(raw_color, colors);
                let label = item.title.as_deref().unwrap_or("Swatch");
                if let Some(edit) = editing_this {
                    let sw_id = item.id.clone();
                    stop_mouse_down(
                        column()
                            .size_full()
                            .p_2()
                            .gap_1()
                            .capture_key_down(cx.listener(
                                move |view, ev: &KeyDownEvent, window, cx| {
                                    if ev.keystroke.key == "escape" {
                                        cx.stop_propagation();
                                        view.commit_moodboard_inline_edit(slot, window, cx);
                                    }
                                },
                            )),
                    )
                    .child(row().flex_wrap().gap_1().children(HUE_NAMES.iter().enumerate().map(
                        |(i, _)| {
                            let hex = hue_hex(i);
                            let c = parse_board_color(hex, colors);
                            let bp = bp_swatch.clone();
                            let sid = sw_id.clone();
                            let sec = edit.secondary.clone();
                            div()
                                .id(SharedString::from(format!("mb-sw-hue-{sw_id}-{i}")))
                                .cursor_pointer()
                                .child(
                                    ColorSwatch::new(
                                        SharedString::from(format!("mb-sw-swatch-{sw_id}-{i}")),
                                        c,
                                    )
                                    .size(ControlSize::Sm),
                                )
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    if let Some(input) = &sec {
                                        input.update(cx, |inp, cx| inp.set_text(hex, window, cx));
                                    }
                                    if let Some(before) = view.current_moodboard(slot, &bp) {
                                        let mut next = before.clone();
                                        if let Some(it) = next.items.iter_mut().find(|it| it.id == sid) {
                                            it.color = Some(hex.to_owned());
                                        }
                                        view.commit_moodboard_change(
                                            slot,
                                            bp.clone(),
                                            before,
                                            next,
                                            window,
                                            cx,
                                        );
                                    }
                                }))
                        },
                    )))
                    .child(Field::new(&edit.primary).compact())
                    .when_some(edit.secondary.as_ref(), |c, col_in| {
                        c.child(Field::new(col_in).compact())
                    })
                    .into_any_element()
                } else {
                    column()
                        .size_full()
                        .overflow_hidden()
                        .child(
                            div()
                                .flex_1()
                                .min_h(px((40.0 * zoom).max(12.0)))
                                .w_full()
                                .bg(swatch),
                        )
                        .child(
                            column()
                                .p(px((8.0 * zoom).clamp(2.5, 14.0)))
                                .child(
                                    div()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_size(title_px)
                                        .truncate()
                                        .child(label.to_owned()),
                                )
                                .when(show_body, |c| {
                                    c.child(
                                        div()
                                            .text_size(meta_px)
                                            .text_color(colors.fg_muted)
                                            .truncate()
                                            .child(raw_color.to_owned()),
                                    )
                                }),
                        )
                        .into_any_element()
                }
            }
            BoardItemKind::Link => {
                if let Some(edit) = editing_this {
                    stop_mouse_down(column().size_full().p_2().gap_1p5())
                        .child(Field::new(&edit.primary).compact())
                        .when_some(edit.secondary.as_ref(), |c, url| {
                            c.child(Field::new(url).compact())
                        })
                        .into_any_element()
                } else {
                    let title = item.title.as_deref().unwrap_or("Link");
                    let url = item.url.as_deref().unwrap_or("");
                    let open_url = url.to_owned();
                    column()
                        .p(card_pad)
                        .gap(card_gap)
                        .size_full()
                        .overflow_hidden()
                        .child(
                            row()
                                .gap(px((4.0 * zoom).clamp(1.5, 8.0)))
                                .items_center()
                                .when(show_icon, |r| {
                                    r.child(icon(IconName::ExternalLink, colors.accent).size(IconSize::Sm))
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_size(title_px)
                                        .child(title.to_owned()),
                                ),
                        )
                        .when(show_body, |c| {
                            c.child(
                                div()
                                    .text_size(meta_px)
                                    .text_color(colors.fg_muted)
                                    .truncate()
                                    .child(url.to_owned()),
                            )
                        })
                        .when(!open_url.is_empty() && show_actions && zoom >= 0.6, |c| {
                            c.child(
                                stop_mouse_down(div().self_start()).child(
                                    Button::new(format!("mb-lnk-open-{}", item.id), "Open URL")
                                        .size(ControlSize::Sm)
                                        .variant(ButtonVariant::Ghost)
                                        .on_click(cx.listener(move |_, _, _, cx| {
                                            cx.open_url(&open_url);
                                        })),
                                ),
                            )
                        })
                        .into_any_element()
                }
            }
        };

        let edit_target = match item.kind {
            BoardItemKind::Note => Some(InlineEditTarget::Note(item.id.clone())),
            BoardItemKind::Swatch => Some(InlineEditTarget::Swatch(item.id.clone())),
            BoardItemKind::Link => Some(InlineEditTarget::Link(item.id.clone())),
            BoardItemKind::Checklist => Some(InlineEditTarget::ChecklistAdd(item.id.clone())),
            _ => None,
        };
        let edit_target_ctx = edit_target.clone();
        let is_note = item.kind == BoardItemKind::Note;
        let dbl_sub_path = (item.kind == BoardItemKind::Board)
            .then(|| resolved_rel.clone())
            .flatten();
        let dbl_doc_path = (item.kind == BoardItemKind::Doc)
            .then(|| resolved_rel.clone())
            .flatten();
        let dbl_bp = board_path.to_owned();
        let is_editing_this = editing_this.is_some();

        let card_radius = corner_radius(cx) * zoom.clamp(0.45, 1.35);
        let resize_grip = if self.mobile.is_some() {
            px(20.)
        } else {
            px((12.0 * zoom).clamp(7.0, 14.0))
        };

        div()
            .id(SharedString::from(format!("mb-item-{}", item.id)))
            .debug_selector(move || format!("moodboard-item/{selector}"))
            .absolute()
            .left(px(vx))
            .top(px(vy))
            .w(px(item.w * zoom))
            .h(px(item.h * zoom))
            .rounded(card_radius)
            .bg(colors.surface)
            .when(selected || is_editing_this, |card| {
                card.border_1().border_color(colors.accent)
            })
            .shadow(paper_shadows(cx))
            .overflow_hidden()
            .when(!is_editing_this, |card| card.cursor_move())
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |view, ev: &MouseDownEvent, window, cx| {
                    let mut actions = Vec::new();
                    if let Some(target) = &edit_target_ctx {
                        let target = target.clone();
                        actions.push(Action::new("Edit", IconName::PenLine, move |v, w, cx| {
                            v.begin_moodboard_inline_edit(slot, target.clone(), w, cx);
                        }));
                    }
                    if is_note {
                        let bp = bp_ctx.clone();
                        let id = item_id_ctx.clone();
                        actions.push(Action::new(
                            "Promote to Markdown file",
                            IconName::FilePlus,
                            move |v, w, cx| {
                                let bp = bp.clone();
                                let id = id.clone();
                                v.mutate_board(
                                    w,
                                    cx,
                                    move |vault| vault.promote_moodboard_note_to_doc(&bp, &id),
                                    |view, doc, _, cx| {
                                        view.set_notice(
                                            format!("Promoted to {}", doc.display()),
                                            cx,
                                        );
                                    },
                                );
                            },
                        ));
                    }
                    let bp_d = bp_ctx.clone();
                    let id_d = item_id_ctx.clone();
                    actions.push(
                        Action::new("Delete", IconName::Trash, move |v, w, cx| {
                            v.moodboard_panes[slot].selected =
                                Some(BoardSelection::Item(id_d.clone()));
                            v.delete_moodboard_selection(slot, bp_d.clone(), w, cx);
                        })
                        .danger(),
                    );
                    view.show_context_actions(ev, window, actions, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, ev: &MouseDownEvent, window, cx| {
                    let tool = view.moodboard_panes[slot].tool;
                    if tool == MoodboardTool::Draw {
                        return;
                    }
                    cx.stop_propagation();
                    let canvas_pt = view.moodboard_panes[slot].screen_to_canvas(ev.position);
                    if tool == MoodboardTool::Connect {
                        if let Some(saved) = view.current_moodboard(slot, &bp_down) {
                            let from = snap_endpoint(
                                canvas_pt,
                                &saved.items,
                                24.0 / view.moodboard_panes[slot].viewport.zoom.max(0.2),
                            );
                            view.moodboard_panes[slot].working_board = Some(saved);
                            view.moodboard_panes[slot].gesture = Some(CanvasGesture::Connect {
                                from,
                                current_canvas: canvas_pt,
                                snapped_to: None,
                            });
                        }
                        cx.notify();
                        return;
                    }
                    if !is_editing_this {
                        if !view.flush_moodboard_edit(slot, cx) {
                            return;
                        }
                        if view.try_select_stroke_at(slot, &bp_down, ev.position, 7.0, window, cx)
                        {
                            return;
                        }
                        view.focus_moodboard(slot, window, cx);
                    }
                    view.moodboard_panes[slot].selected =
                        Some(BoardSelection::Item(item_id.clone()));
                    if !is_editing_this
                        && let Some(saved) = view.current_moodboard(slot, &bp_down)
                        && let Some(orig) = saved.items.iter().find(|i| i.id == item_id)
                        && !orig.locked
                    {
                        let orig_pos = (orig.x, orig.y);
                        view.moodboard_panes[slot].working_board = Some(saved.clone());
                        view.moodboard_panes[slot].gesture = Some(CanvasGesture::MoveItem {
                            id: item_id.clone(),
                            start_screen: ev.position,
                            start_canvas: canvas_pt,
                            last_canvas: canvas_pt,
                            orig_pos,
                            moved: false,
                            snapshot: saved,
                        });
                    }
                    cx.notify();
                }),
            )
            .on_click(cx.listener(move |view, ev: &ClickEvent, window, cx| {
                if ev.click_count() < 2 || is_editing_this {
                    return;
                }
                cx.stop_propagation();
                if let Some(sub) = &dbl_sub_path {
                    view.open_sub_moodboard(slot, &dbl_bp, sub.clone(), window, cx);
                } else if let Some(doc) = &dbl_doc_path {
                    let page = view
                        .vault
                        .as_ref()
                        .and_then(|v| Self::page_for_path(v, doc));
                    match page {
                        Some(Page::Document(d)) => view.open_link(slot, d, false, window, cx),
                        Some(other) => view.open_project_page(slot, other, false, window, cx),
                        None => {}
                    }
                } else if let Some(target) = &edit_target {
                    view.begin_moodboard_inline_edit(slot, target.clone(), window, cx);
                }
            }))
            .child(content)
            .when(selected && !is_editing_this, |card| {
                let resize_id = item_id_resize.clone();
                let is_doc = item.kind == BoardItemKind::Doc;
                card.when(!is_doc && self.mobile.is_none(), |card| {
                    card.child(
                        stop_mouse_down(
                            div()
                                .absolute()
                                .top_1()
                                .right_1()
                                .rounded(corner_radius(cx))
                                .bg(colors.bg.opacity(0.9)),
                        )
                        .child(
                            IconButton::new(format!("mb-del-{}", item_id_del), IconName::X)
                                .size(ControlSize::Sm)
                                .tooltip("Delete")
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.moodboard_panes[slot].selected =
                                        Some(BoardSelection::Item(item_id_del.clone()));
                                    view.delete_moodboard_selection(
                                        slot,
                                        bp_del.clone(),
                                        window,
                                        cx,
                                    );
                                })),
                        ),
                    )
                })
                .child(
                    div()
                        .id(SharedString::from(format!("mb-resize-{resize_id}")))
                        .absolute()
                        .right_0()
                        .bottom_0()
                        .size(resize_grip)
                        .bg(colors.accent.opacity(0.85))
                        .rounded_tl(px(4.))
                        .cursor_nwse_resize()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |view, ev: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                if let Some(saved) = view.current_moodboard(slot, &bp_resize)
                                    && let Some(orig) =
                                        saved.items.iter().find(|i| i.id == resize_id)
                                {
                                    let start_canvas =
                                        view.moodboard_panes[slot].screen_to_canvas(ev.position);
                                    let orig_size = (orig.w, orig.h);
                                    view.moodboard_panes[slot].working_board = Some(saved.clone());
                                    view.moodboard_panes[slot].gesture =
                                        Some(CanvasGesture::ResizeItem {
                                            id: resize_id.clone(),
                                            start_screen: ev.position,
                                            start_canvas,
                                            orig_size,
                                            moved: false,
                                            snapshot: saved,
                                        });
                                }
                                cx.notify();
                            }),
                        ),
                )
            })
    }
}

#[cfg(test)]
mod board_regressions {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn undo_in_split_panes_uses_one_board_history(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let config = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();
        let board = vault
            .create_moodboard(Path::new("Boards"), "Alpha")
            .unwrap();
        cx.update(contwr::init_for_tests);
        let handle = cx.open_window(size(px(1680.), px(820.)), |window, cx| {
            Workspace::with_config_dir(
                Some(dir.path().to_owned()),
                config.path().to_owned(),
                window,
                cx,
            )
        });
        cx.run_until_parked();
        handle
            .update(cx, |view, window, cx| {
                view.split = true;
                for slot in 0..2 {
                    view.navigate(slot, Page::Moodboard(board.clone()), window, cx);
                    assert_eq!(
                        view.moodboard_panes[slot].board_path.as_deref(),
                        Some(board.as_path())
                    );
                    let before = view.vault.as_ref().unwrap().moodboards[&board].0.clone();
                    let mut next = before.clone();
                    next.add_item(crate::moodboard::BoardItem {
                        x: 200. * slot as f32,
                        ..Default::default()
                    });
                    view.commit_moodboard_change(slot, board.clone(), before, next, window, cx);
                }
                assert_eq!(
                    view.vault.as_ref().unwrap().moodboards[&board]
                        .0
                        .items
                        .len(),
                    2
                );
                view.moodboard_undo(0, window, cx);
            })
            .unwrap();
        let reopened = Vault::open(dir.path()).unwrap();
        assert_eq!(reopened.moodboards[&board].0.items.len(), 1);
    }
}
