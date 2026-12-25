use gpui::{Hsla, PathBuilder, Pixels, Point, SharedString, Window, point};

/// A box on the canvas, in canvas units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Frame {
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

impl Viewport {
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
        let (least, most) = Self::ZOOMS;
        let zoom = (self.zoom * factor).clamp(least, most);
        let (x, y) = self.to_canvas(about);
        Viewport::new(x - about.0 / zoom, y - about.1 / zoom, zoom)
    }

    pub fn panned(self, (dx, dy): (f32, f32)) -> Viewport {
        Viewport::new(self.x - dx / self.zoom, self.y - dy / self.zoom, self.zoom)
    }

    pub fn fitting(frame: Frame, (w, h): (f32, f32), margin: f32) -> Viewport {
        let (least, _) = Self::ZOOMS;
        let room = ((w - margin * 2.0).max(1.0), (h - margin * 2.0).max(1.0));
        let zoom = (room.0 / frame.w.max(1.0))
            .min(room.1 / frame.h.max(1.0))
            .clamp(least, 1.0);
        let (cx, cy) = frame.center();
        Viewport::new(cx - w / 2.0 / zoom, cy - h / 2.0 / zoom, zoom)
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
