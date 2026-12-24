use std::{ops::Range, path::Path, rc::Rc, sync::Arc};

use gpui::{
    AnyElement, App, ElementId, FontWeight, HighlightStyle, InteractiveText, IntoElement,
    ParentElement, Pixels, RenderOnce, Role, SharedString, Styled, StyledText, TextLayout, Window,
    div, prelude::*,
};

use super::{
    diagram::Diagram,
    math::{Latex, failed},
    tree::{Inline, Node, Style, parse},
};
use crate::{
    primitives::FocusRing as _,
    theme::{ActiveTheme, Radius, TextSize},
};

mod blocks;
mod math_text;
mod style;
mod table;

use style::highlight;

pub(crate) const HEAVY: FontWeight = FontWeight::BOLD;

pub type OnLink = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub type DrawCode = Rc<dyn Fn(ElementId, Option<SharedString>, SharedString) -> AnyElement>;
pub type DrawParagraph = Rc<dyn Fn(ElementId, &Inline) -> AnyElement>;
pub type DrawHeading = Rc<dyn Fn(ElementId, u8, &Inline) -> AnyElement>;
pub type DrawList =
    Rc<dyn Fn(ElementId, Option<u64>, &[(Option<bool>, Vec<Node>)]) -> AnyElement>;
pub type DrawImage = Rc<dyn Fn(ElementId, &Node) -> AnyElement>;

/// Merges overlapping highlight spans so later spans overlay earlier ones cleanly.
pub fn stack(spans: Vec<(Range<usize>, HighlightStyle)>) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut edges: Vec<usize> = spans
        .iter()
        .flat_map(|(range, _)| [range.start, range.end])
        .collect();
    edges.sort_unstable();
    edges.dedup();
    edges
        .windows(2)
        .filter_map(|pair| {
            let (start, end) = (pair[0], pair[1]);
            spans
                .iter()
                .filter(|(range, _)| range.start <= start && end <= range.end)
                .fold(None, |below: Option<HighlightStyle>, (_, style)| {
                    Some(below.map_or(*style, |below| below.highlight(*style)))
                })
                .map(|style| (start..end, style))
        })
        .collect()
}

pub(crate) fn heading_step(level: u8) -> f32 {
    match level {
        1 => 2.25,
        2 => 1.75,
        3 => 1.5,
        4 => 1.25,
        _ => 1.0,
    }
}

pub(crate) fn open_link(on_link: &Option<OnLink>, url: &str, window: &mut Window, cx: &mut App) {
    match on_link {
        Some(on_link) => on_link(url, window, cx),
        None => cx.open_url(url),
    }
}

type DrawnHighlights<'a> = (&'a [Range<usize>], Vec<(Range<usize>, HighlightStyle)>);

pub(crate) fn drawn_text(
    inline: &Inline,
    (hidden, over): DrawnHighlights<'_>,
    links: Option<ElementId>,
    on_link: &Option<OnLink>,
    cx: &App,
) -> (AnyElement, TextLayout) {
    let theme = cx.theme();
    let colors = &theme.colors;
    let rule = theme.underline_thickness();
    let styles: Vec<_> = inline
        .styles
        .iter()
        .filter(|(range, _)| !hidden.contains(range))
        .map(|(range, style)| (range.clone(), highlight(style, colors, rule)))
        .chain(over)
        .collect();
    let styled = StyledText::new(inline.text.clone()).with_highlights(stack(styles));
    let layout = styled.layout().clone();
    let drawn = match links {
        None => styled.into_any_element(),
        Some(id) => {
            let (ranges, urls): (Vec<_>, Vec<_>) = inline.links.iter().cloned().unzip();
            let on_link = on_link.clone();
            InteractiveText::new(id, styled)
                .on_click(ranges, move |ix, window, cx| {
                    open_link(&on_link, &urls[ix], window, cx)
                })
                .into_any_element()
        }
    };
    (drawn, layout)
}

/// Customizable Markdown block renderer with direct hooks for paragraphs, headings, lists,
/// images, and code fences, plus explicit pixel sizing (no synthetic code fences or rem wrappers).
#[derive(IntoElement)]
pub struct MarkdownRenderer {
    id: ElementId,
    source: SharedString,
    blocks: Option<Rc<[Node]>>,
    base: Option<Arc<Path>>,
    size: TextSize,
    body_px: Option<Pixels>,
    line_spacing: f32,
    on_link: Option<OnLink>,
    code: Option<DrawCode>,
    paragraph: Option<DrawParagraph>,
    heading: Option<DrawHeading>,
    list: Option<DrawList>,
    image: Option<DrawImage>,
}

impl MarkdownRenderer {
    pub fn new(id: impl Into<ElementId>, source: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            source: source.into(),
            blocks: None,
            base: None,
            size: TextSize::Base,
            body_px: None,
            line_spacing: 1.6,
            on_link: None,
            code: None,
            paragraph: None,
            heading: None,
            list: None,
            image: None,
        }
    }

    pub fn blocks(id: impl Into<ElementId>, blocks: Rc<[Node]>) -> Self {
        let mut this = Self::new(id, "");
        this.blocks = Some(blocks);
        this
    }

    pub fn base(mut self, folder: impl Into<Arc<Path>>) -> Self {
        self.base = Some(folder.into());
        self
    }

    pub fn text_size(mut self, size: TextSize) -> Self {
        self.size = size;
        self
    }

    /// Overrides the body text size directly in pixels without altering window rem size.
    pub fn body_px(mut self, size: Pixels) -> Self {
        self.body_px = Some(size);
        self
    }

    pub fn line_spacing(mut self, factor: f32) -> Self {
        self.line_spacing = factor;
        self
    }

    pub fn on_link(mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_link = Some(Rc::new(handler));
        self
    }

    pub fn code(
        mut self,
        draw: impl Fn(ElementId, Option<SharedString>, SharedString) -> AnyElement + 'static,
    ) -> Self {
        self.code = Some(Rc::new(draw));
        self
    }

    pub fn paragraph(
        mut self,
        draw: impl Fn(ElementId, &Inline) -> AnyElement + 'static,
    ) -> Self {
        self.paragraph = Some(Rc::new(draw));
        self
    }

    pub fn heading(
        mut self,
        draw: impl Fn(ElementId, u8, &Inline) -> AnyElement + 'static,
    ) -> Self {
        self.heading = Some(Rc::new(draw));
        self
    }

    pub fn list(
        mut self,
        draw: impl Fn(ElementId, Option<u64>, &[(Option<bool>, Vec<Node>)]) -> AnyElement + 'static,
    ) -> Self {
        self.list = Some(Rc::new(draw));
        self
    }

    pub fn image(mut self, draw: impl Fn(ElementId, &Node) -> AnyElement + 'static) -> Self {
        self.image = Some(Rc::new(draw));
        self
    }
}

struct Draw<'a> {
    id: &'a ElementId,
    next: std::cell::Cell<usize>,
    body: TextSize,
    body_px: Option<Pixels>,
    on_link: &'a Option<OnLink>,
    code: &'a Option<DrawCode>,
    paragraph: &'a Option<DrawParagraph>,
    heading: &'a Option<DrawHeading>,
    list: &'a Option<DrawList>,
    image: &'a Option<DrawImage>,
    lists: std::cell::Cell<usize>,
    table: std::cell::Cell<bool>,
}

impl Draw<'_> {
    fn key(&self, what: &str) -> ElementId {
        let at = self.next.get();
        self.next.set(at + 1);
        (self.id.clone(), format!("{what}-{at}")).into()
    }

    fn inline(&self, inline: &Inline, cx: &App) -> AnyElement {
        let links = (!inline.links.is_empty()).then(|| self.key("links"));
        if !inline.styles.iter().any(|(_, style)| *style == Style::Math) {
            let (drawn, _) = drawn_text(inline, (&[], Vec::new()), links, self.on_link, cx);
            return drawn;
        }
        let (drawn, _) =
            math_text::MathText::new(self.key("math"), inline.clone(), links, self.on_link.clone());
        drawn.into_any_element()
    }

    fn nodes(&self, nodes: &[Node], cx: &App) -> Vec<AnyElement> {
        nodes.iter().map(|node| self.node(node, cx)).collect()
    }

    fn node(&self, node: &Node, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        match node {
            Node::Paragraph(inline) => {
                if let Some(draw) = self.paragraph {
                    draw(self.key("paragraph"), inline)
                } else {
                    self.inline(inline, cx)
                }
            }
            Node::Heading(level, inline) => {
                if let Some(draw) = self.heading {
                    return draw(self.key("heading"), *level, inline);
                }
                let heading = div()
                    .font_weight(HEAVY)
                    .line_height(gpui::relative(1.25))
                    .text_color(if *level == 6 {
                        colors.fg_muted
                    } else {
                        colors.fg
                    })
                    .child(self.inline(inline, cx));
                match self.body_px {
                    Some(px_size) => heading.text_size(px_size * heading_step(*level)),
                    None => heading.text_size(theme.text_size(self.body) * heading_step(*level)),
                }
                .into_any_element()
            }
            Node::Quote(inner) => div()
                .flex()
                .flex_col()
                .gap_2()
                .pl_4()
                .border_l_2()
                .border_color(colors.border_strong)
                .text_color(colors.fg_muted)
                .children(self.nodes(inner, cx))
                .into_any_element(),
            Node::Code {
                language, text, ..
            } => {
                if language.as_deref() == Some("mermaid") {
                    return Diagram::new(self.key("diagram"), text.clone()).into_any_element();
                }
                if let Some(draw) = self.code {
                    return draw(
                        self.key("code"),
                        language.clone().map(Into::into),
                        text.clone().into(),
                    );
                }
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_3()
                    .rounded(theme.radius_for(Radius::Md))
                    .bg(colors.sunken)
                    .text_size(theme.text_size(TextSize::Sm))
                    .text_color(colors.fg)
                    .children(language.clone().map(|name| {
                        div()
                            .text_size(theme.text_size(TextSize::Xs))
                            .text_color(colors.fg_subtle)
                            .child(name)
                    }))
                    .child(StyledText::new(text.clone()))
                    .into_any_element()
            }
            Node::List { start, items } => {
                if let Some(draw) = self.list {
                    draw(self.key("list"), *start, items)
                } else {
                    self.list(start, items, cx)
                }
            }
            Node::Table { aligns, head, rows } => self.table(aligns, head, rows, cx),
            Node::Rule => div()
                .debug_selector(|| "markdown-rule".into())
                .my_2()
                .border_t_2()
                .border_color(colors.border_strong)
                .into_any_element(),
            Node::Math(tex) => {
                let row = div().flex().justify_center();
                let row = match self.body_px {
                    Some(px_size) => row.py(px_size * 0.5),
                    None => row.py_2(),
                };
                row.child(match Latex::parse(self.key("math"), tex) {
                    Ok(math) => {
                        let math = match self.body_px {
                            Some(px_size) => math.size_px(px_size),
                            None => math,
                        };
                        math.display().into_any_element()
                    }
                    Err(error) => failed(&error, tex, cx),
                })
                .into_any_element()
            }
            Node::Image { alt, url, link, .. } => {
                if let Some(draw) = self.image {
                    return draw(self.key("image"), node);
                }
                let fallback = div()
                    .id(self.key("image"))
                    .px_3()
                    .py_2()
                    .rounded(theme.radius_for(Radius::Md))
                    .border_1()
                    .border_color(colors.border)
                    .text_color(colors.fg_muted)
                    .child(if alt.is_empty() { url.clone() } else { alt.clone() });
                match link.clone() {
                    None => fallback.into_any_element(),
                    Some(address) => {
                        let on_link = self.on_link.clone();
                        fallback
                            .role(Role::Link)
                            .aria_label(alt.clone())
                            .tab_index(0)
                            .focus_ring(cx)
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                open_link(&on_link, &address, window, cx)
                            })
                            .into_any_element()
                    }
                }
            }
            Node::Footnote { label, body } => div()
                .flex()
                .gap_2()
                .text_size(theme.text_size(TextSize::Sm))
                .text_color(colors.fg_muted)
                .child(div().flex_none().child(format!("[{label}]")))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .children(self.nodes(body, cx)),
                )
                .into_any_element(),
            Node::Alert { kind, body } => self.alert(*kind, body, cx),
            Node::Toc(headings) => self.toc(headings, cx),
            Node::FrontMatter { text, .. } => div()
                .p_2()
                .rounded(theme.radius_for(Radius::Sm))
                .bg(colors.sunken)
                .text_size(theme.text_size(TextSize::Xs))
                .text_color(colors.fg_muted)
                .child(text.clone())
                .into_any_element(),
        }
    }
}

impl RenderOnce for MarkdownRenderer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let parsed;
        let nodes: &[Node] = match &self.blocks {
            Some(blocks) => blocks,
            None => {
                parsed = parse(&self.source);
                &parsed
            }
        };
        let draw = Draw {
            id: &self.id,
            next: std::cell::Cell::new(0),
            body: self.size,
            body_px: self.body_px,
            on_link: &self.on_link,
            code: &self.code,
            paragraph: &self.paragraph,
            heading: &self.heading,
            list: &self.list,
            image: &self.image,
            lists: std::cell::Cell::new(0),
            table: std::cell::Cell::new(false),
        };
        let base_px = self
            .body_px
            .unwrap_or_else(|| theme.text_size(self.size).to_pixels(window.rem_size()));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .text_size(base_px)
            .line_height(base_px * self.line_spacing)
            .children(draw.nodes(nodes, cx))
    }
}
