use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    App, DispatchPhase, EntityId, HitboxBehavior, IntoElement, Pixels, ScrollDelta, ScrollEvent,
    ScrollHandle, Styled, Window, canvas, point, px,
};

const RESPONSE: Duration = Duration::from_millis(34);

struct WheelMotion {
    last_frame: Instant,
    to: Pixels,
    position: Pixels,
    applied: Pixels,
}

#[derive(Default)]
struct WheelScroll {
    motion: Option<WheelMotion>,
    frame_pending: bool,
}

#[derive(Default)]
pub struct SmoothScroll(Rc<RefCell<WheelScroll>>);

impl SmoothScroll {
    pub fn capture_wheel(&self, scroll: &ScrollHandle) -> impl IntoElement + use<> {
        let scroll = scroll.clone();
        let state = self.0.clone();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                let view = window.current_view();
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture || !hitbox.should_handle_scroll(window) {
                        return;
                    }
                    let ScrollDelta::Lines(delta) = event.delta else {
                        state.borrow_mut().motion.take();
                        return;
                    };
                    if delta.y == 0. || cx.reduce_motion() || event.modifiers.modified() {
                        state.borrow_mut().motion.take();
                        return;
                    }
                    let from = scroll.offset().y;
                    let mut wheel = state.borrow_mut();
                    let pending = wheel
                        .motion
                        .as_ref()
                        .filter(|motion| (motion.applied - from).abs() <= px(1.));
                    let previous = pending
                        .filter(|motion| (motion.to > from) == (delta.y > 0.))
                        .map_or(from, |motion| motion.to);
                    let step = event.delta.pixel_delta(window.line_height()).y;
                    let to = (previous + step).clamp(-scroll.max_offset().y, px(0.));
                    if to == from && pending.is_none() {
                        return;
                    }
                    wheel.motion = Some(WheelMotion {
                        last_frame: pending.map_or_else(
                            || cx.background_executor().now(),
                            |motion| motion.last_frame,
                        ),
                        to,
                        position: pending.map_or(from, |motion| motion.position),
                        applied: from,
                    });
                    if !wheel.frame_pending {
                        wheel.frame_pending = true;
                        tick(scroll.clone(), state.clone(), view, window);
                    }
                    cx.stop_propagation();
                });
            },
        )
        .absolute()
        .inset_0()
    }
}

fn tick(
    scroll: ScrollHandle,
    state: Rc<RefCell<WheelScroll>>,
    view: EntityId,
    window: &mut Window,
) {
    window.on_next_frame(move |window, cx: &mut App| {
        let mut wheel = state.borrow_mut();
        wheel.frame_pending = false;
        let Some(motion) = wheel.motion.as_mut() else {
            return;
        };
        let offset = scroll.offset();
        if (offset.y - motion.applied).abs() > px(1.) {
            wheel.motion.take();
            return;
        }
        let now = cx.background_executor().now();
        let elapsed = now.saturating_duration_since(motion.last_frame);
        motion.last_frame = now;
        let remaining =
            (motion.to - motion.position) * (-elapsed.as_secs_f32() / RESPONSE.as_secs_f32()).exp();
        let settled = remaining.abs() < px(0.5);
        let y = if settled {
            motion.to
        } else {
            motion.to - remaining
        };
        motion.position = y;
        scroll.set_offset(point(offset.x, y));
        motion.applied = scroll.offset().y;
        cx.notify(view);
        if !settled {
            wheel.frame_pending = true;
            tick(scroll, state.clone(), view, window);
        } else {
            wheel.motion.take();
        }
    });
}
