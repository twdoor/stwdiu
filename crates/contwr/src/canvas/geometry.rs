//! Selection, snapping and line geometry in canvas coordinates.
use super::Frame;
use gpui::CursorStyle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizeHandle {
    Nw,
    N,
    Ne,
    E,
    Se,
    S,
    Sw,
    W,
}

impl ResizeHandle {
    pub const ALL: [Self; 8] = [
        Self::Nw,
        Self::N,
        Self::Ne,
        Self::E,
        Self::Se,
        Self::S,
        Self::Sw,
        Self::W,
    ];

    pub fn anchor(self) -> (f32, f32) {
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

    pub fn cursor(self) -> CursorStyle {
        match self {
            Self::Nw | Self::Se => CursorStyle::ResizeUpLeftDownRight,
            Self::Ne | Self::Sw => CursorStyle::ResizeUpRightDownLeft,
            Self::N | Self::S => CursorStyle::ResizeUpDown,
            Self::E | Self::W => CursorStyle::ResizeLeftRight,
        }
    }

    pub fn resize(self, orig: Frame, dx: f32, dy: f32, lock_aspect: bool, minimum: f32) -> Frame {
        let (sx, sy) = self.anchor();
        let mut left = orig.x;
        let mut top = orig.y;
        let mut right = orig.right();
        let mut bottom = orig.bottom();
        if sx == 0.0 {
            left = (left + dx).min(right - minimum);
        } else if sx == 1.0 {
            right = (right + dx).max(left + minimum);
        }
        if sy == 0.0 {
            top = (top + dy).min(bottom - minimum);
        } else if sy == 1.0 {
            bottom = (bottom + dy).max(top + minimum);
        }
        let mut next = Frame::new(left, top, right - left, bottom - top);
        if lock_aspect && sx != 0.5 && sy != 0.5 {
            let ratio = orig.w.max(minimum) / orig.h.max(minimum);
            let h = (next.w / ratio).max(minimum);
            if sy == 0.0 {
                next.y = next.bottom() - h;
            }
            next.h = h;
        }
        next
    }
}

#[derive(Clone, Debug)]
pub enum Guide {
    Vertical(f32),
    Horizontal(f32),
}

pub fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
}

pub fn dist_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len2 = dx * dx + dy * dy;
    if len2 <= 1e-6 {
        return dist(p, a);
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0);
    dist(p, (a.0 + dx * t, a.1 + dy * t))
}

pub fn hit_handle(vr: &Frame, view_pt: (f32, f32), radius: f32) -> Option<ResizeHandle> {
    ResizeHandle::ALL.into_iter().find(|h| {
        let (sx, sy) = h.anchor();
        let hp = (vr.x + vr.w * sx, vr.y + vr.h * sy);
        (view_pt.0 - hp.0).abs() <= radius && (view_pt.1 - hp.1).abs() <= radius
    })
}

pub fn route_link(from: &Frame, to: &Frame, elbow: bool) -> Vec<(f32, f32)> {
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

pub fn polyline_midpoint(pts: &[(f32, f32)]) -> (f32, f32) {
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

pub fn snap_rect(moving: &Frame, others: &[Frame], reach: f32) -> ((f32, f32), Vec<Guide>) {
    let lines = |r: &Frame| {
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

pub fn constrain_square(from: (f32, f32), to: (f32, f32)) -> (f32, f32) {
    let side = (to.0 - from.0).abs().max((to.1 - from.1).abs());
    (
        from.0 + side.copysign(to.0 - from.0),
        from.1 + side.copysign(to.1 - from.1),
    )
}

pub fn snap_45(from: (f32, f32), to: (f32, f32)) -> (f32, f32) {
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

pub fn simplify_path(points: &[(f32, f32)], epsilon: f32) -> Vec<(f32, f32)> {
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
    if best_dist > epsilon.max(0.0) {
        let mut left = simplify_path(&points[..=best_ix], epsilon);
        let right = simplify_path(&points[best_ix..], epsilon);
        left.pop();
        left.extend(right);
        left
    } else {
        vec![first, last]
    }
}
