use std::ops::Range;

use gpui::{
    App, Asset, ElementId, FocusHandle, Global, InteractiveElement, IntoElement,
    ParentElement, Pixels, RenderImage, RenderOnce, SharedString, StyleRefinement, Styled, Window,
    actions, div,
};
use std::{
    any::TypeId,
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
};

use crate::theme::ActiveTheme;

actions!(contwr, [FocusNext, FocusPrev]);

/// Extension trait adding Contwr's calm focus-visible ring to elements.
pub trait FocusRing: InteractiveElement + Sized {
    fn focus_ring(self, cx: &App) -> Self {
        let theme = cx.theme();
        let color = theme.colors.focus;
        let width = gpui::px(theme.focus_ring_width);
        self.focus_visible(move |style| {
            style.shadow(vec![gpui::BoxShadow {
                color,
                offset: gpui::point(gpui::px(0.0), gpui::px(0.0)),
                blur_radius: gpui::px(0.0),
                spread_radius: width,
                inset: false,
            }])
        })
    }
}

impl<T: InteractiveElement> FocusRing for T {}

fn advance_focus(window: &mut Window, cx: &mut App, advance: fn(&mut Window, &mut App)) {
    let Some(container) = gpui_base::active_focus_trap(window, cx) else {
        advance(window, cx);
        return;
    };
    advance(window, cx);
    let mut visited = Vec::new();
    while !container.contains_focused(window, cx) {
        let focused = window.focused(cx);
        if visited.contains(&focused) {
            container.focus(window, cx);
            break;
        }
        visited.push(focused);
        advance(window, cx);
    }
}

/// Moves focus to the next tab stop, respecting any active `FocusScope::trap()`.
pub fn focus_next(window: &mut Window, cx: &mut App) {
    advance_focus(window, cx, Window::focus_next);
}

/// Moves focus to the previous tab stop, respecting any active `FocusScope::trap()`.
pub fn focus_prev(window: &mut Window, cx: &mut App) {
    advance_focus(window, cx, Window::focus_prev);
}

/// Focus scope wrapper that optionally traps Tab/Shift+Tab via `gpui_base::FocusTrapElement`.
#[derive(IntoElement)]
pub struct FocusScope {
    focus: FocusHandle,
    trap: bool,
    style: StyleRefinement,
    children: Vec<gpui::AnyElement>,
}

impl FocusScope {
    pub fn new(handle: &FocusHandle) -> Self {
        Self {
            focus: handle.clone(),
            trap: false,
            style: StyleRefinement::default(),
            children: Vec::new(),
        }
    }

    pub fn trap(mut self) -> Self {
        self.trap = true;
        self
    }
}

impl ParentElement for FocusScope {
    fn extend(&mut self, elements: impl IntoIterator<Item = gpui::AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for FocusScope {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for FocusScope {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        use gpui_base::FocusTrapElement;
        let mut inner = div()
            .track_focus(&self.focus)
            .on_action(|_: &FocusNext, window, cx| focus_next(window, cx))
            .on_action(|_: &FocusPrev, window, cx| focus_prev(window, cx));
        *inner.style() = self.style;
        let inner = inner.children(self.children);
        if self.trap {
            let trap_id: SharedString = format!("focus-trap-{:?}", self.focus).into();
            inner
                .focus_trap(trap_id, &self.focus)
                .into_any_element()
        } else {
            inner.into_any_element()
        }
    }
}

/// Returns a keyed `FocusHandle` kept alive for the lifetime of the view element.
pub fn tab_stop(
    id: ElementId,
    enabled: bool,
    window: &mut Window,
    cx: &mut App,
) -> FocusHandle {
    let state = window.use_keyed_state(id, cx, |_, cx| cx.focus_handle().tab_stop(enabled));
    let handle = state.read(cx).clone();
    handle.tab_stop(enabled)
}

/// Number of grid columns fitting across `width`, each at least `min`, `gap` apart.
pub fn columns_for(width: Pixels, min: Pixels, gap: Pixels) -> u16 {
    let fit = ((width + gap) / (min + gap)).floor();
    fit.clamp(1.0, f32::from(u16::MAX)) as u16
}

/// A fuzzy match score and byte ranges of matched characters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fit {
    pub score: i32,
    pub hits: Vec<Range<usize>>,
}

fn fold(c: char) -> char {
    c.to_lowercase()
        .next()
        .expect("a char lowercases to at least one char")
}

/// Matches `query`'s non-whitespace characters in order inside `text`, case-insensitively.
pub fn fuzzy(query: &str, text: &str) -> Option<Fit> {
    let query: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(fold)
        .collect();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut next = 0;
    let end = match query.len() {
        0 => {
            return Some(Fit {
                score: 0,
                hits: Vec::new(),
            });
        }
        len => chars.iter().position(|&(_, c)| {
            next += usize::from(fold(c) == query[next]);
            next == len
        })?,
    };
    let mut at = Vec::with_capacity(query.len());
    for ix in (0..=end).rev() {
        if at.len() < query.len() && fold(chars[ix].1) == query[query.len() - 1 - at.len()] {
            at.push(ix);
        }
    }
    at.reverse();
    let starts_word = |ix: usize| {
        ix == 0 || {
            let (before, here) = (chars[ix - 1].1, chars[ix].1);
            !before.is_alphanumeric() || (before.is_lowercase() && here.is_uppercase())
        }
    };
    let mut score = 0;
    let mut hits: Vec<Range<usize>> = Vec::new();
    for (k, &ix) in at.iter().enumerate() {
        let bonus = if starts_word(ix) { 8 } else { 0 };
        score += 16 + if k == 0 { bonus * 2 } else { bonus };
        if k > 0 {
            let gap = (ix - at[k - 1] - 1) as i32;
            score += if gap == 0 { 4 } else { -2 - gap };
        }
        let (from, c) = chars[ix];
        match hits.last_mut() {
            Some(last) if last.end == from => last.end = from + c.len_utf8(),
            _ => hits.push(from..from + c.len_utf8()),
        }
    }
    Some(Fit { score, hits })
}

type AssetKey = (TypeId, u64);

#[derive(Default)]
struct Holders(HashMap<AssetKey, (usize, Option<Arc<RenderImage>>)>);

impl Global for Holders {}

impl Holders {
    fn join(&mut self, key: AssetKey) {
        self.0.entry(key).or_default().0 += 1;
    }

    fn loaded(&mut self, key: AssetKey, image: Option<Arc<RenderImage>>) {
        let record = self.0.get_mut(&key).expect("a loaded asset is held");
        if image.is_some() {
            record.1 = image;
        }
    }

    fn leave(&mut self, key: AssetKey) -> Option<Option<Arc<RenderImage>>> {
        let record = self.0.get_mut(&key).expect("a held asset is counted");
        record.0 -= 1;
        if record.0 > 0 {
            return None;
        }
        self.0.remove(&key).map(|(_, image)| image)
    }
}

fn asset_key<A: Asset>(source: &A::Source) -> AssetKey {
    let mut hasher = DefaultHasher::new();
    source.hash(&mut hasher);
    (TypeId::of::<A>(), hasher.finish())
}

struct Held<A: Asset> {
    source: Option<A::Source>,
}

impl<A: Asset> Held<A> {
    fn take(&mut self, source: &A::Source, cx: &mut App) {
        cx.default_global::<Holders>().join(asset_key::<A>(source));
        self.source = Some(source.clone());
    }

    fn free(&mut self, cx: &mut App) {
        let Some(source) = self.source.take() else {
            return;
        };
        let Some(image) = cx
            .default_global::<Holders>()
            .leave(asset_key::<A>(&source))
        else {
            return;
        };
        cx.remove_asset::<A>(&source);
        if let Some(image) = image {
            cx.defer(move |cx| cx.drop_image(image, None));
        }
    }
}

/// Retains an async asset for element `id` and frees the previous one when the last holder drops.
pub fn hold<A: Asset>(
    id: impl Into<ElementId>,
    source: &A::Source,
    image: impl Fn(&A::Output) -> Option<Arc<RenderImage>>,
    window: &mut Window,
    cx: &mut App,
) -> Option<A::Output>
where
    A::Source: PartialEq,
{
    let held = window.use_keyed_state(id, cx, |_, cx| {
        cx.on_release(|held: &mut Held<A>, cx| held.free(cx))
            .detach();
        Held { source: None }
    });
    let loaded = window.use_asset::<A>(source, cx);
    held.update(cx, |held, cx| {
        if held.source.as_ref() != Some(source) {
            held.free(cx);
            held.take(source, cx);
        }
    });
    if let Some(loaded) = &loaded {
        cx.default_global::<Holders>()
            .loaded(asset_key::<A>(source), image(loaded));
    }
    loaded
}
