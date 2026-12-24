use gpui::{
    AnyElement, App, Axis, ElementId, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, ScrollHandle, StatefulInteractiveElement, StyleRefinement, Styled, Window, div,
    prelude::*,
};
use gpui_base::{Scrollbar as BaseScrollbar, ScrollbarAxis, ScrollbarHandle, ScrollbarMode};

/// Overlay scrollbar wrapping `gpui_base::Scrollbar` with Stwdiu theme tokens.
#[derive(IntoElement)]
pub struct Scrollbar {
    id: ElementId,
    render: Box<dyn FnOnce() -> BaseScrollbar>,
    mode: ScrollbarMode,
}

impl Scrollbar {
    pub fn new<H: ScrollbarHandle + Clone + 'static>(
        id: impl Into<ElementId>,
        source: &H,
        axis: Axis,
    ) -> Self {
        let handle = source.clone();
        let sb_axis = match axis {
            Axis::Vertical => ScrollbarAxis::Vertical,
            Axis::Horizontal => ScrollbarAxis::Horizontal,
        };
        Self {
            id: id.into(),
            render: Box::new(move || BaseScrollbar::new(&handle).axis(sb_axis)),
            mode: ScrollbarMode::Always,
        }
    }

    pub fn auto(mut self) -> Self {
        self.mode = ScrollbarMode::Scrolling;
        self
    }

    pub fn presence(mut self, _presence: f32) -> Self {
        self.mode = ScrollbarMode::Always;
        self
    }
}

impl RenderOnce for Scrollbar {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let bar = (self.render)().mode(self.mode);
        div()
            .id(self.id)
            .absolute()
            .inset_0()
            .child(bar)
    }
}

/// Vertical or horizontal scrollable region with an integrated `gpui_base::Scrollbar`.
#[derive(IntoElement)]
pub struct ScrollArea {
    id: ElementId,
    vertical: bool,
    scroll: Option<ScrollHandle>,
    style: StyleRefinement,
    children: Vec<AnyElement>,
}

impl ScrollArea {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            vertical: true,
            scroll: None,
            style: StyleRefinement::default(),
            children: Vec::new(),
        }
    }

    pub fn vertical(mut self) -> Self {
        self.vertical = true;
        self
    }

    pub fn track_scroll(mut self, handle: &ScrollHandle) -> Self {
        self.scroll = Some(handle.clone());
        self
    }

    pub fn shadows(self) -> Self {
        self
    }
}

impl ParentElement for ScrollArea {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for ScrollArea {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ScrollArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let handle = match self.scroll {
            Some(handle) => handle,
            None => window
                .use_keyed_state((self.id.clone(), "scroll"), cx, |_, _| ScrollHandle::new())
                .read(cx)
                .clone(),
        };
        let mut inner = div()
            .id((self.id.clone(), "viewport"))
            .flex_1()
            .min_h_0()
            .min_w_0()
            .track_scroll(&handle)
            .when(self.vertical, |d| d.overflow_y_scroll())
            .when(!self.vertical, |d| d.overflow_x_scroll())
            .children(self.children);

        let mut wrapper = div()
            .id(self.id)
            .relative()
            .flex()
            .flex_col()
            .min_h_0()
            .min_w_0();
        wrapper.style().refine(&self.style);
        // Transfer padding onto the inner scrollable box if needed; keep layout sizing on wrapper.
        inner.style().restrict_scroll_to_axis = Some(true);
        wrapper
            .child(inner)
            .child(
                BaseScrollbar::new(&handle)
                    .axis(if self.vertical {
                        ScrollbarAxis::Vertical
                    } else {
                        ScrollbarAxis::Horizontal
                    })
                    .mode(ScrollbarMode::Scrolling),
            )
    }
}
