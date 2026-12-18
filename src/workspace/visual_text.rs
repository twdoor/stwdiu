use std::{
    cell::{Cell, RefCell},
    collections::{BTreeSet, HashMap},
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
};

use gpui::{Bounds, Pixels, Point, TextLayout, point, px, size};

use super::live::Document;
use crate::vault::Vault;

#[derive(Default)]
pub(super) struct VisualText {
    runs: RefCell<Vec<Run>>,
    regions: RefCell<Vec<Region>>,
    editing_offset: Cell<Option<usize>>,
    pub(super) anchor: Cell<Option<usize>>,
    pub(super) column: Cell<Option<Pixels>>,
}

struct Run {
    layout: TextLayout,
    offsets: Vec<(usize, usize)>,
}

// Keep parsed Markdown for the visible page, including inactive chapters.
// Scroll frames and focus changes reuse it until content or references change.
#[derive(Default)]
pub(super) struct DocumentCache(RefCell<HashMap<PathBuf, CachedDocument>>);

struct CachedDocument {
    text: String,
    revision: Rc<()>,
    plugin_revision: Rc<()>,
    document: Rc<Document>,
}

struct Region {
    bounds: Bounds<Pixels>,
    positions: Vec<(Pixels, usize)>,
}

impl DocumentCache {
    pub(super) fn get(
        &self,
        vault: &Vault,
        path: &Path,
        text: &str,
        plugin_revision: &Rc<()>,
        plugin_blocks: &BTreeSet<String>,
    ) -> Rc<Document> {
        let mut cache = self.0.borrow_mut();
        if let Some(old) = cache.get(path)
            && old.text == text
            && Rc::ptr_eq(&old.revision, &vault.reference_revision)
            && Rc::ptr_eq(&old.plugin_revision, plugin_revision)
        {
            return old.document.clone();
        }
        let document = Rc::new(Document::read_with_blocks(vault, path, text, plugin_blocks));
        cache.insert(
            path.to_owned(),
            CachedDocument {
                text: text.to_owned(),
                revision: vault.reference_revision.clone(),
                plugin_revision: plugin_revision.clone(),
                document: document.clone(),
            },
        );
        document
    }
}

impl VisualText {
    pub(super) fn editing_offset(&self, caret: usize, selection: &Range<usize>) -> usize {
        if selection.is_empty() {
            self.editing_offset.set(Some(caret));
            caret
        } else {
            // Moving the selection head must not reveal a different source block.
            self.editing_offset.get().unwrap_or(selection.start)
        }
    }

    pub(super) fn clear(&self) {
        self.runs.borrow_mut().clear();
        self.regions.borrow_mut().clear();
    }

    /// Register source positions for an element without a text layout.
    pub(super) fn add_region(&self, bounds: Bounds<Pixels>, positions: Vec<(Pixels, usize)>) {
        self.regions.borrow_mut().push(Region { bounds, positions });
    }

    pub(super) fn reset_navigation(&self) {
        self.anchor.set(None);
        self.column.set(None);
    }

    pub(super) fn add(&self, layout: TextLayout, offsets: Vec<(usize, usize)>) {
        if !offsets.is_empty() {
            self.runs.borrow_mut().push(Run { layout, offsets });
        }
    }

    pub(super) fn offset(&self, at: Point<Pixels>) -> Option<usize> {
        let distance = |bounds: Bounds<Pixels>| {
            let dy = (bounds.top() - at.y)
                .max(at.y - bounds.bottom())
                .max(px(0.));
            let dx = (bounds.left() - at.x)
                .max(at.x - bounds.right())
                .max(px(0.));
            (dy, dx)
        };
        let runs = self.runs.borrow();
        let best = runs.iter().min_by_key(|run| distance(run.layout.bounds()));
        if let Some(region) = self
            .regions
            .borrow()
            .iter()
            .min_by_key(|region| distance(region.bounds))
            && best.is_none_or(|run| distance(region.bounds) < distance(run.layout.bounds()))
        {
            return region
                .positions
                .iter()
                .min_by_key(|(x, _)| (region.bounds.left() + *x - at.x).abs())
                .map(|(_, source)| *source);
        }
        let run = best?;
        let index = run
            .layout
            .index_for_position(at)
            .unwrap_or_else(|near| near);
        run.offsets
            .iter()
            .min_by_key(|(display, _)| display.abs_diff(index))
            .map(|(_, source)| *source)
    }

    pub(super) fn caret(&self, offset: usize) -> Option<Bounds<Pixels>> {
        for region in self.regions.borrow().iter() {
            if let Some((x, _)) = region
                .positions
                .iter()
                .find(|(_, source)| *source == offset)
            {
                return Some(Bounds::new(
                    region.bounds.origin + point(*x, px(0.)),
                    size(px(1.5), region.bounds.size.height),
                ));
            }
        }
        let runs = self.runs.borrow();
        let (run, display) = runs
            .iter()
            .flat_map(|run| {
                run.offsets
                    .iter()
                    .map(move |(display, source)| (run, *display, *source))
            })
            .min_by_key(|(_, _, source)| source.abs_diff(offset))
            .map(|(run, display, _)| (run, display))?;
        let at = run.layout.position_for_index(display)?;
        Some(Bounds::new(at, size(px(1.5), run.layout.line_height())))
    }

    pub(super) fn vertical(&self, offset: usize, down: bool) -> Option<usize> {
        let caret = self.caret(offset)?;
        let x = self.column.get().unwrap_or(caret.left());
        self.column.set(Some(x));
        let y = self
            .runs
            .borrow()
            .iter()
            .flat_map(|run| {
                let height = run.layout.line_height();
                let top = run.layout.bounds().top();
                let rows: usize = run
                    .layout
                    .line_layouts()
                    .iter()
                    .map(|line| line.wrap_boundaries().len() + 1)
                    .sum();
                (0..rows).map(move |row| top + height * (row as f32 + 0.5))
            })
            .chain(
                self.regions
                    .borrow()
                    .iter()
                    .map(|region| region.bounds.center().y),
            )
            .filter(|y| {
                if down {
                    *y > caret.center().y + px(1.)
                } else {
                    *y < caret.center().y - px(1.)
                }
            })
            .min_by_key(|y| (*y - caret.center().y).abs())?;
        self.offset(point(x, y))
    }
}

pub(super) fn display_range(offsets: &[(usize, usize)], selection: &Range<usize>) -> Range<usize> {
    let edge = |source| {
        offsets
            .iter()
            .find(|(_, at)| *at >= source)
            .or_else(|| offsets.last())
            .map_or(0, |(display, _)| *display)
    };
    edge(selection.start)..edge(selection.end)
}
