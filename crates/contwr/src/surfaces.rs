use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Axis, Bounds, BoxShadow, ContentMask, Div, Element, ElementId,
    GlobalElementId, HitboxBehavior, Hsla, InspectorElementId, IntoElement, LayoutId,
    MouseDownEvent, Pixels, Point, ScrollHandle, StyleRefinement, Styled, Window, anchored, canvas,
    div, fill, linear_color_stop, linear_gradient, point, prelude::*, px, size,
};

use crate::layout::column;
use crate::theme::{ActiveTheme, IntoPx, Theme};
pub use crate::theme::page_radius;

const ENTER: Duration = Duration::from_millis(140);
const EXIT: Duration = Duration::from_millis(105);

fn progress_for(start: Instant, now: Instant, duration: Duration) -> f32 {
    let secs = duration.as_secs_f32();
    if secs <= 0. {
        return 1.;
    }
    (now.saturating_duration_since(start).as_secs_f32() / secs).min(1.)
}

fn exit_fraction_for(start: Instant, now: Instant, duration: Duration) -> f32 {
    let t = progress_for(start, now, duration);
    t * t * (3. - 2. * t)
}

pub fn progress(start: Instant, now: Instant) -> f32 {
    progress_for(start, now, ENTER)
}

pub fn exit_fraction(start: Instant, now: Instant) -> f32 {
    exit_fraction_for(start, now, EXIT)
}

pub fn ease(t: f32) -> f32 {
    // Respond to the first frame of input, then settle without overshooting.
    1. - (1. - t).powi(3)
}

/// Retarget from the current frame when a gesture reverses in flight.
#[derive(Default)]
pub struct Reveal {
    pub open: bool,
    transition: Option<(Instant, f32)>,
    enter: Option<Duration>,
    exit: Option<Duration>,
}

impl Reveal {
    pub fn with_durations(enter: Duration, exit: Duration) -> Self {
        Self {
            open: false,
            transition: None,
            enter: Some(enter),
            exit: Some(exit),
        }
    }

    pub fn position(&self, cx: &App) -> (f32, bool) {
        let target = if self.open { 1. } else { 0. };
        let Some((started, from)) = self.transition else {
            return (target, false);
        };
        let now = cx.background_executor().now();
        let motion = cx
            .try_global::<Theme>()
            .map(|t| t.motion)
            .unwrap_or_default();
        let fraction = if self.open {
            ease(progress_for(started, now, self.enter.unwrap_or(motion.enter)))
        } else {
            exit_fraction_for(started, now, self.exit.unwrap_or(motion.exit))
        };
        if fraction >= 1. || cx.reduce_motion() || from == target {
            return (target, false);
        }
        (from + (target - from) * fraction, true)
    }

    pub fn set(&mut self, open: bool, cx: &App) -> bool {
        if self.open == open {
            return false;
        }
        self.transition =
            (!cx.reduce_motion()).then(|| (cx.background_executor().now(), self.position(cx).0));
        self.open = open;
        true
    }

    pub fn animate(&mut self, open: bool, window: &mut Window, cx: &App) -> f32 {
        self.set(open, cx);
        let (amount, moving) = self.position(cx);
        if moving {
            window.request_animation_frame();
        }
        amount
    }
}

pub fn content_opacity(amount: f32) -> f32 {
    // Let the paper open before lettering comes into focus.
    ((amount - 0.32) / 0.68).clamp(0., 1.)
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum PanelOrigin {
    Left,
    #[default]
    Right,
    Bottom,
    Top,
    Center,
    Pointer(Point<Pixels>),
    Toolbar {
        inset: Pixels,
    },
}

impl PanelOrigin {
    // Animate the outline, leaving the measured text and the control positions alone.
    fn reveal(self, bounds: Bounds<Pixels>, amount: f32) -> Bounds<Pixels> {
        let w = bounds.size.width;
        let h = bounds.size.height;
        let remaining = 1. - amount;
        let dx = w * remaining;
        let dy = h * remaining;
        let offset = match self {
            Self::Left => point(px(0.), dy / 2.),
            Self::Right => point(dx, dy / 2.),
            Self::Top => point(dx / 2., px(0.)),
            Self::Bottom => point(dx / 2., dy),
            Self::Center => point(dx / 2., dy / 2.),
            Self::Pointer(pointer) => (pointer - bounds.origin) * remaining,
            Self::Toolbar { inset } => {
                return Bounds::new(bounds.origin, size(w, inset + (h - inset) * amount));
            }
        };
        Bounds::new(bounds.origin + offset, size(w - dx, h - dy))
    }
}

pub fn toolbar_panel(cx: &App) -> Div {
    column().relative().min_h_0().px(page_radius(cx)).pb_2()
}

pub fn paper(cx: &App) -> Div {
    paper_with(cx.theme().edge_shadow, cx)
}

pub fn paper_with(extent: impl IntoPx, cx: &App) -> Div {
    let shadows = paper_shadows_with(extent, cx);
    div()
        .absolute()
        .inset_0()
        .rounded(page_radius(cx))
        .bg(cx.theme().colors.sunken)
        .when(!shadows.is_empty(), |d| d.shadow(shadows))
}

pub fn pane_surface(background: Div, content: impl IntoElement, dim: f32, cx: &App) -> Div {
    column()
        .relative()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .child(background)
        .child(content)
        .when(dim > 0., |page| {
            page.child(
                div().absolute().inset_0().rounded(page_radius(cx)).bg(cx
                    .theme()
                    .colors
                    .sunken
                    .opacity(0.65 * dim)),
            )
        })
}

/// Configurable gradient fade painted along scrolled edges where more content lies ahead.
#[derive(IntoElement)]
pub struct ScrollEdges {
    scroll: ScrollHandle,
    color: Hsla,
    extent: Option<Pixels>,
    start_inset: Pixels,
    end_inset: Pixels,
    axis: Axis,
    opacity: f32,
    style: StyleRefinement,
}

impl ScrollEdges {
    pub fn new(scroll: &ScrollHandle, color: Hsla) -> Self {
        Self {
            scroll: scroll.clone(),
            color,
            extent: None,
            start_inset: px(0.),
            end_inset: px(0.),
            axis: Axis::Vertical,
            opacity: 1.,
            style: StyleRefinement::default(),
        }
    }

    /// Sets how far the edge shadow fades inward (accepts ints, floats, or `Pixels`).
    pub fn extent(mut self, extent: impl IntoPx) -> Self {
        self.extent = Some(extent.into_px());
        self
    }

    pub fn top_inset(self, inset: impl IntoPx) -> Self {
        self.start_inset(inset)
    }

    pub fn start_inset(mut self, inset: impl IntoPx) -> Self {
        self.start_inset = inset.into_px();
        self
    }

    pub fn bottom_inset(self, inset: impl IntoPx) -> Self {
        self.end_inset(inset)
    }

    pub fn end_inset(mut self, inset: impl IntoPx) -> Self {
        self.end_inset = inset.into_px();
        self
    }

    pub fn insets(mut self, start: impl IntoPx, end: impl IntoPx) -> Self {
        self.start_inset = start.into_px();
        self.end_inset = end.into_px();
        self
    }

    pub fn axis(mut self, axis: Axis) -> Self {
        self.axis = axis;
        self
    }

    pub fn vertical(self) -> Self {
        self.axis(Axis::Vertical)
    }

    pub fn horizontal(self) -> Self {
        self.axis(Axis::Horizontal)
    }

    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity.clamp(0., 1.);
        self
    }
}

impl Styled for ScrollEdges {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ScrollEdges {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let reach = self
            .extent
            .unwrap_or_else(|| px(cx.theme().scroll_edge_fade));
        if reach <= px(0.) || self.opacity <= 0. {
            return div().into_any_element();
        }
        let scroll = self.scroll;
        let color = self.color;
        let start_inset = self.start_inset;
        let end_inset = self.end_inset;
        let axis = self.axis;
        let max_opacity = self.opacity;
        let mut el = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| match axis {
                Axis::Vertical => {
                    let available = (bounds.size.height - start_inset - end_inset).max(px(0.));
                    let fade = reach.min(available / 2.);
                    if fade <= px(0.) || bounds.size.width <= px(0.) {
                        return;
                    }
                    let offset = -scroll.offset().y;
                    let remaining = scroll.max_offset().y - offset;
                    let mut edge = |y, angle, opacity: f32| {
                        let alpha = opacity.clamp(0., 1.) * max_opacity;
                        if alpha <= 0. {
                            return;
                        }
                        let band =
                            Bounds::new(point(bounds.left(), y), size(bounds.size.width, fade));
                        let ink = linear_gradient(
                            angle,
                            linear_color_stop(color.opacity(alpha), 0.),
                            linear_color_stop(color.alpha(0.), 1.),
                        );
                        window.paint_quad(fill(band, ink));
                    };
                    edge(bounds.top() + start_inset, 180., offset / fade);
                    edge(bounds.bottom() - end_inset - fade, 0., remaining / fade);
                }
                Axis::Horizontal => {
                    let available = (bounds.size.width - start_inset - end_inset).max(px(0.));
                    let fade = reach.min(available / 2.);
                    if fade <= px(0.) || bounds.size.height <= px(0.) {
                        return;
                    }
                    let offset = -scroll.offset().x;
                    let remaining = scroll.max_offset().x - offset;
                    let mut edge = |x, angle, opacity: f32| {
                        let alpha = opacity.clamp(0., 1.) * max_opacity;
                        if alpha <= 0. {
                            return;
                        }
                        let band =
                            Bounds::new(point(x, bounds.top()), size(fade, bounds.size.height));
                        let ink = linear_gradient(
                            angle,
                            linear_color_stop(color.opacity(alpha), 0.),
                            linear_color_stop(color.alpha(0.), 1.),
                        );
                        window.paint_quad(fill(band, ink));
                    };
                    edge(bounds.left() + start_inset, 90., offset / fade);
                    edge(bounds.right() - end_inset - fade, 270., remaining / fade);
                }
            },
        )
        .absolute()
        .inset_0();
        el.style().refine(&self.style);
        el.into_any_element()
    }
}

/// Paints edge shadows where more content follows in `scroll`.
pub fn scroll_edges(scroll: &ScrollHandle, color: Hsla) -> ScrollEdges {
    ScrollEdges::new(scroll, color)
}

pub fn side_panel(cx: &App) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .min_h_0()
        .py(page_radius(cx))
        .occlude()
}

/// A cutout owns its background and reveals its contents without resizing the child.
/// An existing hover or toolbar transition can also drive it in reverse.
pub struct Cutout {
    origin: PanelOrigin,
    id: Option<ElementId>,
    amount: f32,
    closing: bool,
    shared_gutter: bool,
    shadow_extent: Option<Pixels>,
    bg: Option<Hsla>,
    sheet_bg: Option<Hsla>,
    radius: Option<Pixels>,
    gutter: Option<Pixels>,
    content: AnyElement,
}

impl Cutout {
    pub fn new(id: impl Into<ElementId>, origin: PanelOrigin, content: impl IntoElement) -> Self {
        Self {
            id: Some(id.into()),
            ..Self::tracked(origin, 1., false, content)
        }
    }

    pub fn in_pane(mut self, slot: usize, split: bool) -> Self {
        self.shared_gutter = split
            && matches!(
                (slot, self.origin),
                (0, PanelOrigin::Right) | (1, PanelOrigin::Left)
            );
        self
    }

    /// Overrides how far the cutout's edge shadow spreads (`0` disables it).
    pub fn shadow_extent(mut self, extent: impl IntoPx) -> Self {
        self.shadow_extent = Some(extent.into_px());
        self
    }

    pub fn bg(mut self, color: Hsla) -> Self {
        self.bg = Some(color);
        self
    }

    pub fn sheet_bg(mut self, color: Hsla) -> Self {
        self.sheet_bg = Some(color);
        self
    }

    pub fn radius(mut self, radius: impl IntoPx) -> Self {
        self.radius = Some(radius.into_px());
        self
    }

    pub fn gutter(mut self, gutter: impl IntoPx) -> Self {
        self.gutter = Some(gutter.into_px());
        self
    }

    pub fn floating(id: impl Into<ElementId>, content: impl IntoElement) -> Self {
        Self::new(id, PanelOrigin::Center, content)
    }

    pub fn anchored(
        window: &Window,
        id: &'static str,
        position: Point<Pixels>,
        content: impl IntoElement + Styled,
    ) -> gpui::Anchored {
        // Include the safe area in the anchored box so snapping keeps the
        // actual menu clear of system bars and the on-screen keyboard.
        let margin = window.insets().effective().map(|edge| *edge + px(8.));
        let viewport = window.viewport_size();
        let content = content
            .max_w((viewport.width - margin.left - margin.right).max(px(0.)))
            .max_h((viewport.height - margin.top - margin.bottom).max(px(0.)));
        anchored()
            .position(position - point(margin.left, margin.top))
            .snap_to_window()
            .child(
                div()
                    .pl(margin.left)
                    .pr(margin.right)
                    .pt(margin.top)
                    .pb(margin.bottom)
                    .child(Self::floating(id, content)),
            )
    }

    pub fn popup(
        window: &Window,
        id: &'static str,
        position: Point<Pixels>,
        content: impl IntoElement + Styled,
        dismiss: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> AnyElement {
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_any_mouse_down(dismiss),
            )
            .child(Self::anchored(window, id, position, content))
            .into_any_element()
    }

    pub fn tracked(
        origin: PanelOrigin,
        amount: f32,
        closing: bool,
        content: impl IntoElement,
    ) -> Self {
        Self {
            origin,
            id: None,
            amount,
            closing,
            shared_gutter: false,
            shadow_extent: None,
            bg: None,
            sheet_bg: None,
            radius: None,
            gutter: None,
            content: content.into_any_element(),
        }
    }
}

impl Element for Cutout {
    type RequestLayoutState = ();
    type PrepaintState = Bounds<Pixels>;

    fn id(&self) -> Option<ElementId> {
        self.id.clone()
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.content.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Bounds<Pixels> {
        if let Some(id) = id
            && !cx.reduce_motion()
        {
            let now = cx.background_executor().now();
            let start = window.with_element_state(id, |start: Option<Instant>, _| {
                let start = start.unwrap_or(now);
                (start, start)
            });
            self.amount = ease(progress(start, now));
        }
        let visible = self.origin.reveal(bounds, self.amount);
        self.content.prepaint(window, cx);
        if self.closing {
            window.insert_hitbox(bounds, HitboxBehavior::BlockMouse);
        }
        visible
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        visible: &mut Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        // Tracked panels schedule frames on the view that owns the transition.
        if self.amount < 1. && self.id.is_some() {
            window.request_animation_frame();
        }
        // The toolbar already paints the desk and each sheet. Clip them together
        // without dimming the paper or moving the controls' hitboxes.
        if matches!(self.origin, PanelOrigin::Toolbar { .. }) {
            window.with_content_mask(Some(ContentMask { bounds: *visible }), |window| {
                self.content.paint(window, cx)
            });
            return;
        }
        let radius = self
            .radius
            .unwrap_or_else(|| page_radius(cx).to_pixels(window.rem_size()));
        let mask = if self.amount < 1. {
            let inset = (radius * (1. - self.amount))
                .min(visible.size.width / 2.)
                .min(visible.size.height / 2.);
            Some(ContentMask {
                bounds: visible.dilate(-inset),
            })
        } else {
            None
        };
        if visible.size.width > px(0.) && visible.size.height > px(0.) {
            paint_cutout(
                self.origin,
                *visible,
                radius,
                self.shared_gutter,
                self.shadow_extent.unwrap_or_else(|| px(cx.theme().edge_shadow)),
                self.bg.unwrap_or(cx.theme().colors.bg),
                self.sheet_bg.unwrap_or(cx.theme().colors.sunken),
                self.gutter.unwrap_or(px(10.)),
                window,
                cx,
            );
        }
        window.with_content_mask(mask, |window| self.content.paint(window, cx));
    }
}

/// Default edge shadows cast by a page onto the desk and into cutout openings.
pub fn paper_shadows(cx: &App) -> Vec<BoxShadow> {
    paper_shadows_with(cx.theme().edge_shadow, cx)
}

/// Scaled edge shadows for a given blur reach (`0` disables shadows).
pub fn paper_shadows_with(extent: impl IntoPx, cx: &App) -> Vec<BoxShadow> {
    let reach = f32::from(extent.into_px()).max(0.0);
    if reach <= 0.0 {
        return Vec::new();
    }
    let scale = reach / 5.5;
    let theme = cx.theme();
    let strength = (if theme.is_dark() { 1.0 } else { 0.46 }) * theme.edge_shadow_opacity.max(0.0);
    if strength <= 0.0 {
        return Vec::new();
    }
    vec![
        BoxShadow::new(
            px(0.),
            px(2.0 * scale),
            gpui::black().opacity((0.40 * strength).min(1.0)),
        )
        .blur_radius(px(reach)),
        BoxShadow::new(
            px(0.),
            px(0.75 * scale),
            gpui::black().opacity((0.24 * strength).min(1.0)),
        )
        .blur_radius(px(2.0 * scale)),
    ]
}

fn shade(bounds: Bounds<Pixels>, radius: Pixels, shadows: &[BoxShadow], window: &mut Window) {
    if shadows.is_empty() {
        return;
    }
    let inset: Vec<BoxShadow> = shadows.iter().cloned().map(BoxShadow::inset).collect();
    window.paint_inset_shadows(bounds, radius.into(), &inset);
}

#[allow(clippy::too_many_arguments)]
fn paint_cutout(
    origin: PanelOrigin,
    bounds: Bounds<Pixels>,
    radius: Pixels,
    shared_gutter: bool,
    shadow_extent: Pixels,
    color: Hsla,
    sheet_color: Hsla,
    gutter: Pixels,
    window: &mut Window,
    cx: &App,
) {
    let shadows = paper_shadows_with(shadow_extent, cx);
    if matches!(origin, PanelOrigin::Center | PanelOrigin::Pointer(_)) {
        let radius = (radius * 1.35)
            .min(bounds.size.height / 2.)
            .min(bounds.size.width / 2.);
        window.paint_quad(fill(bounds, color).corner_radii(radius));
        shade(bounds, radius, &shadows, window);
        return;
    }
    let (width, height) = if matches!(origin, PanelOrigin::Left | PanelOrigin::Right) {
        (bounds.size.width, bounds.size.height)
    } else {
        (bounds.size.height, bounds.size.width)
    };
    let r = radius.min(height / 4.).min(width / 3.);
    let at = |x, y| {
        bounds.origin
            + match origin {
                PanelOrigin::Left => point(x, y),
                PanelOrigin::Right => point(width - x, y),
                PanelOrigin::Bottom => point(y, width - x),
                PanelOrigin::Top => point(y, x),
                PanelOrigin::Center | PanelOrigin::Pointer(_) | PanelOrigin::Toolbar { .. } => {
                    unreachable!()
                }
            }
    };
    let rect = |x1, y1, x2, y2| {
        let a = at(x1, y1);
        let b = at(x2, y2);
        Bounds::from_corners(
            point(a.x.min(b.x), a.y.min(b.y)),
            point(a.x.max(b.x), a.y.max(b.y)),
        )
    };

    // Work in local coordinates: x runs into the page, y along its edge.
    // Meet on a straight stretch, away from either set of rounded corners.
    let seam = (r * 2.).max(px(8.)).min(width - r);
    let overscan = r * 2. + (shadow_extent * 3.5).max(px(18.));
    let opening = rect(-gutter, px(0.), seam, height);
    window.with_content_mask(Some(ContentMask { bounds: opening }), |window| {
        // Replace the straight outer shadow here with the two exposed paper
        // corners. Their shadows turn with them into the opening.
        if shared_gutter {
            // The neighboring sheet still casts a shadow in this gap. Clear
            // our half of the gutter before painting the two new corners.
            let angle = if origin == PanelOrigin::Right {
                270.
            } else {
                90.
            };
            let background = linear_gradient(
                angle,
                linear_color_stop(color.alpha(0.), 0.),
                linear_color_stop(color, px(8.) / (gutter + seam)),
            );
            window.paint_quad(fill(opening, background));
        } else {
            window.paint_quad(fill(opening, color));
        }
        for paper in [
            rect(px(0.), -overscan, seam + overscan, r),
            rect(px(0.), height - r, seam + overscan, height + overscan),
        ] {
            if !shadows.is_empty() {
                window.paint_drop_shadows(paper, r.into(), &shadows);
            }
            window.paint_quad(fill(paper, sheet_color).corner_radii(r));
        }
    });
    let inside = rect(seam, r, width, height - r);
    window.with_content_mask(Some(ContentMask { bounds: inside }), |window| {
        let hole = rect(-overscan, r, width, height - r);
        window.paint_quad(fill(hole, color).corner_radii(r));
        shade(hole, r, &shadows, window);
    });
}
