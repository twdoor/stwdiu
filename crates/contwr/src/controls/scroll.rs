use gpui::{
    AnyElement, App, Axis, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels,
    RenderOnce, ScrollHandle, StatefulInteractiveElement, StyleRefinement, Styled, Window, div,
    prelude::*, px,
};
use gpui_base::{Scrollbar as BaseScrollbar, ScrollbarAxis, ScrollbarHandle, ScrollbarMode};

use crate::surfaces::ScrollEdges;
use crate::theme::{ActiveTheme, IntoPx};

/// Overlay scrollbar wrapping `gpui_base::Scrollbar` with Contwr theme tokens.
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
        div().id(self.id).absolute().inset_0().child(bar)
    }
}

#[derive(Clone, Copy, Debug)]
enum EdgeFade {
    None,
    Theme,
    Custom(Pixels),
}

/// Vertical or horizontal scrollable region with an integrated `gpui_base::Scrollbar`
/// and optional configurable `ScrollEdges` fade shadows.
#[derive(IntoElement)]
pub struct ScrollArea {
    id: ElementId,
    axis: Axis,
    scroll: Option<ScrollHandle>,
    edge_fade: EdgeFade,
    edge_fade_color: Option<Hsla>,
    edge_fade_insets: (Pixels, Pixels),
    scrollbar_mode: Option<ScrollbarMode>,
    style: StyleRefinement,
    children: Vec<AnyElement>,
}

impl ScrollArea {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            axis: Axis::Vertical,
            scroll: None,
            edge_fade: EdgeFade::None,
            edge_fade_color: None,
            edge_fade_insets: (px(0.), px(0.)),
            scrollbar_mode: Some(ScrollbarMode::Scrolling),
            style: StyleRefinement::default(),
            children: Vec::new(),
        }
    }

    pub fn vertical(self) -> Self {
        self.axis(Axis::Vertical)
    }

    pub fn horizontal(self) -> Self {
        self.axis(Axis::Horizontal)
    }

    pub fn axis(mut self, axis: Axis) -> Self {
        self.axis = axis;
        self
    }

    pub fn track_scroll(mut self, handle: &ScrollHandle) -> Self {
        self.scroll = Some(handle.clone());
        self
    }

    /// Enables edge fade shadows using `Theme::scroll_edge_fade`.
    pub fn shadows(mut self) -> Self {
        self.edge_fade = EdgeFade::Theme;
        self
    }

    /// Enables edge fade shadows with an explicit pixel reach (accepts ints, floats, or `Pixels`).
    /// Values `<= 0` disable the fade.
    pub fn edge_fade(mut self, extent: impl IntoPx) -> Self {
        let px_val = extent.into_px();
        self.edge_fade = if px_val > px(0.) {
            EdgeFade::Custom(px_val)
        } else {
            EdgeFade::None
        };
        self
    }

    pub fn edge_fade_color(mut self, color: Hsla) -> Self {
        self.edge_fade_color = Some(color);
        self
    }

    pub fn edge_fade_insets(mut self, start: impl IntoPx, end: impl IntoPx) -> Self {
        self.edge_fade_insets = (start.into_px(), end.into_px());
        self
    }

    pub fn scrollbar_mode(mut self, mode: ScrollbarMode) -> Self {
        self.scrollbar_mode = Some(mode);
        self
    }

    pub fn hide_scrollbar(mut self) -> Self {
        self.scrollbar_mode = None;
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
        let vertical = self.axis == Axis::Vertical;
        let mut inner = div()
            .id((self.id.clone(), "viewport"))
            .flex_1()
            .min_h_0()
            .min_w_0()
            .track_scroll(&handle)
            .when(vertical, |d| d.overflow_y_scroll())
            .when(!vertical, |d| d.overflow_x_scroll())
            .children(self.children);

        let fade_element = match self.edge_fade {
            EdgeFade::None => None,
            EdgeFade::Theme => Some(
                ScrollEdges::new(&handle, self.edge_fade_color.unwrap_or(cx.theme().colors.bg))
                    .axis(self.axis)
                    .insets(self.edge_fade_insets.0, self.edge_fade_insets.1),
            ),
            EdgeFade::Custom(extent) => Some(
                ScrollEdges::new(&handle, self.edge_fade_color.unwrap_or(cx.theme().colors.bg))
                    .axis(self.axis)
                    .extent(extent)
                    .insets(self.edge_fade_insets.0, self.edge_fade_insets.1),
            ),
        };

        let mut wrapper = div()
            .id(self.id)
            .relative()
            .flex()
            .flex_col()
            .min_h_0()
            .min_w_0();
        wrapper.style().refine(&self.style);
        inner.style().restrict_scroll_to_axis = Some(true);
        wrapper
            .child(inner)
            .when_some(fade_element, |w, edges| w.child(edges))
            .when_some(self.scrollbar_mode, |w, mode| {
                w.child(
                    BaseScrollbar::new(&handle)
                        .axis(if vertical {
                            ScrollbarAxis::Vertical
                        } else {
                            ScrollbarAxis::Horizontal
                        })
                        .mode(mode),
                )
            })
    }
}
