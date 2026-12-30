//! Layout and interaction for reorderable card lanes. The host owns card data
//! and decides how to apply a drop, including any filtering or sorting policy.
use crate::{controls::Scrollbar, layout::column, surfaces::scroll_edges, theme::ActiveTheme};
use gpui::{
    AnyElement, App, Axis, Bounds, Pixels, Point, ScrollHandle, SharedString, Window, div, point,
    prelude::*, px, size,
};
use std::{cell::RefCell, rc::Rc};

type Rect = Bounds<Pixels>;

pub struct Card<T> {
    pub data: T,
    pub lane: String,
    pub index: usize,
    pub bounds: Rect,
    pub visible: Rect,
}

pub struct Layout<T> {
    pub lanes: Vec<(String, Rect)>,
    pub cards: Vec<Rc<Card<T>>>,
    stacks: Vec<ScrollHandle>,
    header_height: Pixels,
    scroll_step: Pixels,
}

impl<T> Layout<T> {
    pub fn new(header_height: Pixels, scroll_step: Pixels) -> Self {
        Self {
            lanes: Vec::new(),
            cards: Vec::new(),
            stacks: Vec::new(),
            header_height,
            scroll_step,
        }
    }
}

/// A press becomes a drag once it clears the click threshold. Touch hosts
/// can begin directly in the dragging state after a long press.
#[derive(Clone, Copy)]
pub struct DragMotion {
    start: Point<Pixels>,
    pub position: Point<Pixels>,
    pub moving: bool,
}

impl DragMotion {
    pub fn pressed(start: Point<Pixels>) -> Self {
        Self {
            start,
            position: start,
            moving: false,
        }
    }

    pub fn dragging(start: Point<Pixels>, position: Point<Pixels>) -> Self {
        Self {
            start,
            position,
            moving: true,
        }
    }

    pub fn delta(&self) -> Point<Pixels> {
        self.position - self.start
    }

    /// Returns whether the current position is outside the click threshold.
    pub fn update(&mut self, position: Point<Pixels>) -> bool {
        self.position = position;
        let delta = self.delta();
        let moved = delta.x.abs().max(delta.y.abs()) >= px(5.);
        self.moving |= moved;
        moved
    }
}

#[derive(Clone, Copy)]
pub struct Drag<'a> {
    pub lane: &'a str,
    pub index: usize,
    pub position: Point<Pixels>,
}

pub struct EdgeScroll {
    scroll: ScrollHandle,
    delta: Point<Pixels>,
}

impl EdgeScroll {
    /// Apply on the next frame if the drag is still active.
    pub fn apply(self) -> bool {
        let max = self.scroll.max_offset();
        let mut offset = self.scroll.offset() + self.delta;
        offset.x = offset.x.clamp(-max.x, px(0.));
        offset.y = offset.y.clamp(-max.y, px(0.));
        if offset == self.scroll.offset() {
            return false;
        }
        self.scroll.set_offset(offset);
        true
    }
}

pub fn trash_bounds(view: Rect) -> Rect {
    Bounds::new(
        point(view.right() - px(68.), view.bottom() - px(68.)),
        size(px(56.), px(56.)),
    )
}

pub struct DropTarget<'a> {
    pub lane: &'a str,
    pub index: usize,
    pub marker: Rect,
}

impl<T> Layout<T> {
    // The marker and the action always use the same insertion point. Indices
    // are relative to the list after removing the moving card.
    pub fn destination(&self, drag: Drag<'_>, view: Rect) -> Option<DropTarget<'_>> {
        let pos = drag.position;
        if !view.contains(&pos) || trash_bounds(view).contains(&pos) {
            return None;
        }
        let (lane, bounds) = self
            .lanes
            .iter()
            .find(|(_, b)| pos.x >= b.left() && pos.x < b.right())?;
        let mut y = bounds.top() + self.header_height;
        let mut index = 0;
        for card in self
            .cards
            .iter()
            .filter(|c| &c.lane == lane && !(c.lane == drag.lane && c.index == drag.index))
        {
            let removed = usize::from(drag.lane == lane && drag.index < card.index);
            if pos.y < card.bounds.center().y {
                index = card.index - removed;
                y = card.bounds.top() - px(4.);
                break;
            }
            index = card.index + 1 - removed;
            y = card.bounds.bottom() + px(4.);
        }
        if let Some(stack) = self
            .stacks
            .iter()
            .map(|s| s.bounds())
            .find(|b| b.left() >= bounds.left() && b.right() <= bounds.right())
        {
            y = y.clamp(stack.top(), stack.bottom());
        }
        let marker = Bounds::new(
            point(bounds.left() + px(10.), y - px(1.5)),
            size(bounds.size.width - px(20.), px(3.)),
        );
        Some(DropTarget {
            lane,
            index,
            marker,
        })
    }

    pub fn edge_scroll(&self, board: &ScrollHandle, pos: Point<Pixels>) -> Option<EdgeScroll> {
        let edge = |position: Pixels, start: Pixels, end: Pixels| {
            if position < start + px(32.) {
                self.scroll_step
            } else if position > end - px(32.) {
                -self.scroll_step
            } else {
                px(0.)
            }
        };
        let view = board.bounds();
        if !view.contains(&pos) || trash_bounds(view).contains(&pos) {
            return None;
        }
        let dx = edge(pos.x, view.left(), view.right());
        if dx != px(0.) {
            return Some(EdgeScroll {
                scroll: board.clone(),
                delta: point(dx, px(0.)),
            });
        }
        let stack = self
            .stacks
            .iter()
            .find(|s| pos.x >= s.bounds().left() && pos.x < s.bounds().right())?;
        let dy = edge(pos.y, stack.bounds().top(), stack.bounds().bottom());
        (dy != px(0.)).then(|| EdgeScroll {
            scroll: stack.clone(),
            delta: point(px(0.), dy),
        })
    }
}

// Keep the heading and add button in place while the cards scroll. A new
// card is appended at the bottom, which can be outside the visible stack.
#[derive(IntoElement)]
pub struct CardStack<T: 'static> {
    pub layout: Rc<RefCell<Layout<T>>>,
    pub id: SharedString,
    pub cards: Vec<AnyElement>,
    pub editing: Option<usize>,
}

impl<T: 'static> RenderOnce for CardStack<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let count = self.cards.len();
        let state = window.use_keyed_state(self.id, cx, |_, _| (ScrollHandle::new(), count, None));
        let scroll = state.update(cx, |(scroll, previous, editing), _| {
            if let Some(index) = self.editing
                && *editing != self.editing
            {
                scroll.scroll_to_item(index);
            } else if count > *previous {
                scroll.scroll_to_bottom();
            }
            *previous = count;
            *editing = self.editing;
            scroll.clone()
        });
        self.layout.borrow_mut().stacks.push(scroll.clone());
        column()
            .relative()
            .min_h_0()
            .child(
                column()
                    .id("cards")
                    .min_h_0()
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&scroll)
                    .on_scroll({
                        let scroll = scroll.clone();
                        move |event, window, cx| {
                            let delta = event.delta.pixel_delta(window.line_height());
                            if delta.y.abs() > delta.x.abs() && scroll.max_offset().y > Pixels::ZERO
                            {
                                cx.stop_propagation();
                            }
                        }
                    })
                    .gap_2()
                    .children(
                        self.cards
                            .into_iter()
                            .map(|card| div().flex_none().child(card)),
                    ),
            )
            .child(scroll_edges(&scroll, cx.theme().colors.sunken))
            .child(Scrollbar::new("card-scrollbar", &scroll, Axis::Vertical).auto())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_movements_allow_clicks_and_returning_to_origin_keeps_drag_active() {
        let start = point(px(40.), px(40.));
        let mut motion = DragMotion::pressed(start);
        assert!(!motion.update(point(px(41.), px(42.))));
        assert!(!motion.moving);
        assert!(motion.update(point(px(45.), px(40.))));
        assert!(!motion.update(start));
        assert!(motion.moving);
    }

    #[test]
    fn insertion_excludes_the_source_and_handles_empty_lanes() {
        let view = Bounds::new(point(px(0.), px(0.)), size(px(500.), px(400.)));
        let mut layout = Layout::new(px(48.), px(8.));
        for (lane, x) in [("a", 0.), ("b", 250.)] {
            layout.lanes.push((
                lane.into(),
                Bounds::new(point(px(x), px(0.)), size(px(240.), px(400.))),
            ));
        }
        for index in 0..3 {
            let bounds = Bounds::new(
                point(px(0.), px(50. + index as f32 * 60.)),
                size(px(240.), px(50.)),
            );
            layout.cards.push(Rc::new(Card {
                data: (),
                lane: "a".into(),
                index,
                bounds,
                visible: bounds,
            }));
        }
        let drop_at = |x, y| {
            layout.destination(
                Drag {
                    lane: "a",
                    index: 1,
                    position: point(px(x), px(y)),
                },
                view,
            )
        };
        assert_eq!(drop_at(10., 60.).unwrap().index, 0);
        assert_eq!(drop_at(10., 165.).unwrap().index, 1);
        assert_eq!(drop_at(10., 250.).unwrap().index, 2);
        let empty = drop_at(300., 90.).unwrap();
        assert_eq!((empty.lane, empty.index), ("b", 0));
        assert_eq!(empty.marker.center().y, px(48.));
        assert!(drop_at(450., 350.).is_none());
        assert!(drop_at(100., 410.).is_none());
    }
}
