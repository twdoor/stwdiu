mod geometry;
pub use geometry::*;

use gpui::{Hsla, PathBuilder, PinchEvent, Pixels, Point, SharedString, TouchPhase, Window, point};

/// A box on the canvas, in canvas units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Frame {
    pub fn from_points(a: (f32, f32), b: (f32, f32)) -> Self {
        Self {
            x: a.0.min(b.0),
            y: a.1.min(b.1),
            w: (b.0 - a.0).abs(),
            h: (b.1 - a.1).abs(),
        }
    }

    pub fn pad(&self, by: f32) -> Self {
        Self {
            x: self.x - by,
            y: self.y - by,
            w: self.w + by * 2.0,
            h: self.h + by * 2.0,
        }
    }

    pub fn intersects(&self, other: &Self) -> bool {
        self.x <= other.right()
            && self.right() >= other.x
            && self.y <= other.bottom()
            && self.bottom() >= other.y
    }

    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        assert!(w >= 0.0 && h >= 0.0, "a frame of {w} by {h}");
        Self { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    pub fn union(&self, other: &Frame) -> Frame {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Frame::new(
            x,
            y,
            self.right().max(other.right()) - x,
            self.bottom().max(other.bottom()) - y,
        )
    }

    pub fn contains(&self, (x, y): (f32, f32)) -> bool {
        x >= self.x && x <= self.right() && y >= self.y && y <= self.bottom()
    }
}

/// Where a canvas looks: the canvas point at the view's top left, and its zoom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

impl Default for Viewport {
    fn default() -> Self {
        Self::new(0., 0., 1.)
    }
}

impl Viewport {
    pub fn rect_to_view(self, frame: &Frame) -> Frame {
        let (x, y) = self.to_view((frame.x, frame.y));
        Frame::new(x, y, frame.w * self.zoom, frame.h * self.zoom)
    }

    pub const ZOOMS: (f32, f32) = (0.1, 8.0);

    pub fn new(x: f32, y: f32, zoom: f32) -> Self {
        let (least, most) = Self::ZOOMS;
        assert!(
            (least..=most).contains(&zoom),
            "zoom {zoom} past {least} to {most}"
        );
        Self { x, y, zoom }
    }

    pub fn to_view(&self, (x, y): (f32, f32)) -> (f32, f32) {
        ((x - self.x) * self.zoom, (y - self.y) * self.zoom)
    }

    pub fn to_canvas(&self, (x, y): (f32, f32)) -> (f32, f32) {
        (x / self.zoom + self.x, y / self.zoom + self.y)
    }

    pub fn zoomed(self, factor: f32, about: (f32, f32)) -> Viewport {
        self.zoomed_with_limits(factor, about, Self::ZOOMS)
    }

    pub fn zoomed_with_limits(self, factor: f32, about: (f32, f32), limits: (f32, f32)) -> Self {
        if !factor.is_finite() || !about.0.is_finite() || !about.1.is_finite() {
            return self;
        }
        let zoom = (self.zoom * factor).clamp(limits.0, limits.1);
        let (x, y) = self.to_canvas(about);
        Viewport::new(x - about.0 / zoom, y - about.1 / zoom, zoom)
    }

    pub fn panned(self, (dx, dy): (f32, f32)) -> Viewport {
        Viewport::new(self.x - dx / self.zoom, self.y - dy / self.zoom, self.zoom)
    }

    pub fn fitting(frame: Frame, (w, h): (f32, f32), margin: f32) -> Viewport {
        Self::fit(frame, (w, h), margin, Self::ZOOMS)
    }

    pub fn fit(frame: Frame, (w, h): (f32, f32), margin: f32, limits: (f32, f32)) -> Self {
        let (least, most) = limits;
        let room = ((w - margin * 2.0).max(1.0), (h - margin * 2.0).max(1.0));
        let zoom = (room.0 / frame.w.max(1.0))
            .min(room.1 / frame.h.max(1.0))
            .clamp(least, most.min(1.0).max(least));
        let (cx, cy) = frame.center();
        Viewport::new(cx - w / 2.0 / zoom, cy - h / 2.0 / zoom, zoom)
    }
}

/// Track the midpoint only for touch input. Trackpads can send separate pan events.
#[derive(Default)]
pub struct Pinch {
    midpoint: Option<Point<Pixels>>,
}

impl Pinch {
    pub fn apply(
        &mut self,
        view: Viewport,
        event: &PinchEvent,
        origin: Point<Pixels>,
        limits: (f32, f32),
        window: &mut Window,
    ) -> Viewport {
        let touch = window.last_input_was_touch();
        if touch {
            window.prevent_default();
        }
        let local = event.position - origin;
        let about = (f32::from(local.x), f32::from(local.y));
        if !about.0.is_finite() || !about.1.is_finite() {
            self.midpoint = None;
            return view;
        }
        let previous = self.midpoint.take();
        if touch && matches!(event.phase, TouchPhase::Started | TouchPhase::Moved) {
            self.midpoint = Some(event.position);
        }
        let mut next = view;
        if touch
            && event.phase == TouchPhase::Moved
            && let Some(previous) = previous
        {
            let delta = event.position - previous;
            next = next.panned((delta.x.into(), delta.y.into()));
        }
        next.zoomed_with_limits((1.0 + event.delta).clamp(0.2, 2.0), about, limits)
    }
}

/// A topic node in a mind map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Topic {
    pub key: SharedString,
    pub text: SharedString,
    pub children: Vec<Topic>,
}

impl Topic {
    pub fn new(key: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self {
            key: key.into(),
            text: text.into(),
            children: Vec::new(),
        }
    }

    pub fn child(mut self, topic: Topic) -> Self {
        self.children.push(topic);
        self
    }
}

pub fn at(origin: Point<Pixels>, (x, y): (f32, f32)) -> Point<Pixels> {
    origin + point(Pixels::from(x), Pixels::from(y))
}

pub fn finish(path: PathBuilder, color: Hsla, window: &mut Window) {
    match path.build() {
        Ok(path) => window.paint_path(path, color),
        Err(error) => log::error!("canvas: a path failed to build: {error:#}"),
    }
}

mod plane;
pub use plane::InfiniteCanvas;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_zoom_anchor_survives_limits_and_repeated_pans() {
        let mut view = Viewport::new(-240., 360., 0.6);
        let mut finger = (150., 80.);
        let canvas = view.to_canvas(finger);
        for i in 0..100 {
            let delta = (0.25, -0.5);
            finger = (finger.0 + delta.0, finger.1 + delta.1);
            let scale = if i < 50 { 1.25 } else { 0.8 };
            view = view
                .panned(delta)
                .zoomed_with_limits(scale, finger, (0.2, 3.));
            let current = view.to_view(canvas);
            assert!(dist(current, finger) < 0.01);
            assert!((0.2..=3.).contains(&view.zoom));
        }
        assert_eq!(view.zoomed(f32::NAN, finger), view);
    }

    #[test]
    fn resize_and_snap_use_the_same_frame_as_hit_testing() {
        let frame = Frame::new(0., 0., 100., 50.);
        let handle = hit_handle(&frame, (99., 49.), 4.).unwrap();
        assert_eq!(handle, ResizeHandle::Se);
        let resized = handle.resize(frame, 50., 10., true, 1.);
        assert_eq!((resized.w, resized.h), (150., 75.));
        let (delta, guides) = snap_rect(&resized, &[Frame::new(152., 120., 20., 20.)], 3.);
        assert_eq!(delta, (2., 0.));
        assert_eq!(guides.len(), 1);
        assert_eq!(dist_to_segment((3., 4.), (0., 0.), (0., 0.)), 5.);
    }
}
