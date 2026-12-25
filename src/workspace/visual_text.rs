use std::{
    cell::{Cell, RefCell},
    collections::{BTreeSet, HashMap},
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use gpui::{Bounds, Pixels, Point, TextLayout, WrappedLineLayout, point, px, size};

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

struct VisualRow {
    top: Pixels,
    bottom: Pixels,
    left: Pixels,
    right: Pixels,
    source: RowSource,
}

impl VisualRow {
    fn center_y(&self) -> Pixels {
        (self.top + self.bottom) / 2.
    }
}

enum RowSource {
    Run {
        run_ix: usize,
        line: Arc<WrappedLineLayout>,
        hard_line_start: usize,
        display_start: usize,
        display_end: usize,
        soft_wrapped: bool,
        continues_on_next_line: bool,
    },
    Region {
        region_ix: usize,
    },
}

fn run_rows(runs: &[Run], run_ix: usize) -> Vec<VisualRow> {
    let run = &runs[run_ix];
    let bounds = run.layout.bounds();
    let line_height = run.layout.line_height();
    let mut rows = Vec::new();
    let mut y = bounds.top();
    let mut hard_line_start = 0;
    for line in run.layout.line_layouts() {
        let wraps = line.wrap_boundaries();
        for wrap_ix in 0..(wraps.len() + 1) {
            let local_start = if wrap_ix == 0 {
                0
            } else {
                let boundary = wraps[wrap_ix - 1];
                line.unwrapped_layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix].index
            };
            let local_end = if wrap_ix < wraps.len() {
                let boundary = wraps[wrap_ix];
                line.unwrapped_layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix].index
            } else {
                line.len()
            };
            rows.push(VisualRow {
                top: y,
                bottom: y + line_height,
                left: bounds.left(),
                right: bounds.right(),
                source: RowSource::Run {
                    run_ix,
                    line: line.clone(),
                    hard_line_start,
                    display_start: hard_line_start + local_start,
                    display_end: hard_line_start + local_end,
                    soft_wrapped: wrap_ix < wraps.len(),
                    continues_on_next_line: false,
                },
            });
            y += line_height;
        }
        hard_line_start += line.len() + 1;
    }
    if let Some(last_row) = rows.last_mut()
        && let Some(next) = runs.get(run_ix + 1)
        && run.offsets.last().map(|(_, s)| *s) == next.offsets.first().map(|(_, s)| *s)
        && next.layout.bounds().top() >= last_row.bottom - px(1.)
        && let RowSource::Run {
            continues_on_next_line,
            ..
        } = &mut last_row.source
    {
        *continues_on_next_line = true;
    }
    rows
}

fn all_rows(runs: &[Run], regions: &[Region]) -> Vec<VisualRow> {
    let mut rows = Vec::new();
    for run_ix in 0..runs.len() {
        rows.extend(run_rows(runs, run_ix));
    }
    for (region_ix, region) in regions.iter().enumerate() {
        if !region.positions.is_empty() {
            rows.push(VisualRow {
                top: region.bounds.top(),
                bottom: region.bounds.bottom(),
                left: region.bounds.left(),
                right: region.bounds.right(),
                source: RowSource::Region { region_ix },
            });
        }
    }
    rows
}

fn row_source_for_x(runs: &[Run], regions: &[Region], row: &VisualRow, x: Pixels) -> Option<usize> {
    match &row.source {
        RowSource::Region { region_ix } => {
            let region = &regions[*region_ix];
            region
                .positions
                .iter()
                .min_by_key(|(rx, _)| (region.bounds.left() + *rx - x).abs())
                .map(|(_, source)| *source)
        }
        RowSource::Run {
            run_ix,
            line,
            hard_line_start,
            display_start,
            display_end,
            soft_wrapped,
            continues_on_next_line,
        } => {
            let run = &runs[*run_ix];
            let local_start = display_start - hard_line_start;
            let local_end = (display_end - hard_line_start).min(line.len());
            let start_x = line.unwrapped_layout.x_for_index(local_start);
            let end_x = if *soft_wrapped {
                line.unwrapped_layout.x_for_index(local_end)
            } else {
                line.unwrapped_layout.width
            };
            let exclusive_end =
                (*soft_wrapped || *continues_on_next_line) && display_start < display_end;
            let in_row = |display: usize| {
                if exclusive_end {
                    display >= *display_start && display < *display_end
                } else {
                    display >= *display_start && display <= *display_end
                }
            };
            let target_display = if x <= row.left {
                *display_start
            } else {
                let unwrapped_x = start_x + (x - row.left);
                if unwrapped_x >= end_x {
                    if exclusive_end {
                        return run
                            .offsets
                            .iter()
                            .rev()
                            .find(|(d, _)| in_row(*d))
                            .or_else(|| {
                                run.offsets
                                    .iter()
                                    .min_by_key(|(d, _)| d.abs_diff(*display_end))
                            })
                            .map(|(_, source)| *source);
                    }
                    *display_end
                } else {
                    (hard_line_start + line.unwrapped_layout.closest_index_for_x(unwrapped_x))
                        .clamp(*display_start, *display_end)
                }
            };
            run.offsets
                .iter()
                .filter(|(d, _)| in_row(*d))
                .min_by_key(|(d, _)| d.abs_diff(target_display))
                .or_else(|| {
                    run.offsets
                        .iter()
                        .min_by_key(|(d, _)| d.abs_diff(target_display))
                })
                .map(|(_, source)| *source)
        }
    }
}

fn caret_in(runs: &[Run], regions: &[Region], offset: usize) -> Option<Bounds<Pixels>> {
    for region in regions {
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
    let (run_ix, display) = runs
        .iter()
        .enumerate()
        .flat_map(|(run_ix, run)| {
            let len = run.offsets.len();
            run.offsets
                .iter()
                .enumerate()
                .map(move |(idx, &(display, source))| (run_ix, idx, len, display, source))
        })
        .min_by_key(|&(_, idx, len, _, source)| {
            (
                source.abs_diff(offset),
                usize::from(idx + 1 == len && len > 1),
            )
        })
        .map(|(run_ix, _, _, display, _)| (run_ix, display))?;
    let rows = run_rows(runs, run_ix);
    let row = rows
        .iter()
        .find(|row| match &row.source {
            RowSource::Run {
                display_start,
                display_end,
                soft_wrapped,
                ..
            } => {
                if *soft_wrapped {
                    display >= *display_start && display < *display_end
                } else {
                    display >= *display_start && display <= *display_end
                }
            }
            RowSource::Region { .. } => false,
        })
        .or_else(|| {
            rows.iter().rev().find(|row| match &row.source {
                RowSource::Run { display_start, .. } => *display_start <= display,
                RowSource::Region { .. } => false,
            })
        })
        .or_else(|| rows.first())?;
    let RowSource::Run {
        line,
        hard_line_start,
        display_start,
        ..
    } = &row.source
    else {
        return None;
    };
    let x = row.left
        + line
            .unwrapped_layout
            .x_for_index((display - hard_line_start).min(line.len()))
        - line
            .unwrapped_layout
            .x_for_index(display_start - hard_line_start);
    Some(Bounds::new(
        point(x, row.top),
        size(px(1.5), row.bottom - row.top),
    ))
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
        let runs = self.runs.borrow();
        let regions = self.regions.borrow();
        let rows = all_rows(&runs, &regions);
        let best = rows.iter().min_by_key(|row| {
            let dy = (row.top - at.y).max(at.y - row.bottom).max(px(0.));
            let dx = (row.left - at.x).max(at.x - row.right).max(px(0.));
            (dy, dx)
        })?;
        row_source_for_x(&runs, &regions, best, at.x)
    }

    pub(super) fn caret(&self, offset: usize) -> Option<Bounds<Pixels>> {
        let runs = self.runs.borrow();
        let regions = self.regions.borrow();
        caret_in(&runs, &regions, offset)
    }

    pub(super) fn vertical(&self, offset: usize, down: bool) -> Option<usize> {
        let caret = self.caret(offset)?;
        let x = self.column.get().unwrap_or(caret.left());
        self.column.set(Some(x));
        self.step_vertical(offset, caret, x, down, None)
    }

    pub(super) fn page(&self, offset: usize, step: Pixels, down: bool) -> Option<usize> {
        let caret = self.caret(offset)?;
        let x = self.column.get().unwrap_or(caret.left());
        self.column.set(Some(x));
        let target_y = if down {
            caret.center().y + step
        } else {
            caret.center().y - step
        };
        self.step_vertical(offset, caret, x, down, Some(target_y))
    }

    pub(super) fn first_line_offset(&self, x: Pixels) -> Option<usize> {
        let runs = self.runs.borrow();
        let regions = self.regions.borrow();
        let rows = all_rows(&runs, &regions);
        let min_top = rows.iter().map(|row| row.top).min()?;
        let row = rows
            .iter()
            .filter(|row| row.top <= min_top + px(2.))
            .min_by_key(|row| (row.left - x).max(x - row.right).max(px(0.)))?;
        row_source_for_x(&runs, &regions, row, x)
    }

    pub(super) fn last_line_offset(&self, x: Pixels) -> Option<usize> {
        let runs = self.runs.borrow();
        let regions = self.regions.borrow();
        let rows = all_rows(&runs, &regions);
        let max_bottom = rows.iter().map(|row| row.bottom).max()?;
        let row = rows
            .iter()
            .filter(|row| row.bottom >= max_bottom - px(2.))
            .min_by_key(|row| (row.left - x).max(x - row.right).max(px(0.)))?;
        row_source_for_x(&runs, &regions, row, x)
    }

    pub(super) fn offset_for_y(&self, x: Pixels, target_y: Pixels) -> Option<usize> {
        let runs = self.runs.borrow();
        let regions = self.regions.borrow();
        let rows = all_rows(&runs, &regions);
        let best_y = rows
            .iter()
            .min_by_key(|row| (row.center_y() - target_y).abs())?
            .center_y();
        let row = rows
            .iter()
            .filter(|row| (row.center_y() - best_y).abs() <= px(2.))
            .min_by_key(|row| (row.left - x).max(x - row.right).max(px(0.)))?;
        row_source_for_x(&runs, &regions, row, x)
    }

    pub(super) fn vertical_bounds(&self) -> Option<(Pixels, Pixels)> {
        let runs = self.runs.borrow();
        let regions = self.regions.borrow();
        let rows = all_rows(&runs, &regions);
        let min_top = rows.iter().map(|row| row.top).min()?;
        let max_bottom = rows.iter().map(|row| row.bottom).max()?;
        Some((min_top, max_bottom))
    }

    fn step_vertical(
        &self,
        offset: usize,
        caret: Bounds<Pixels>,
        x: Pixels,
        down: bool,
        target_y: Option<Pixels>,
    ) -> Option<usize> {
        let runs = self.runs.borrow();
        let regions = self.regions.borrow();
        let mut candidates: Vec<VisualRow> = all_rows(&runs, &regions)
            .into_iter()
            .filter(|row| {
                if down {
                    row.top >= caret.bottom() - px(1.)
                } else {
                    row.bottom <= caret.top() + px(1.)
                }
            })
            .collect();
        if let Some(ty) = target_y {
            candidates.sort_by_key(|row| (row.center_y() - ty).abs());
        } else if down {
            candidates.sort_by_key(|row| row.top);
        } else {
            candidates.sort_by_key(|row| std::cmp::Reverse(row.bottom));
        }
        let metric = |row: &VisualRow| {
            if target_y.is_some() {
                row.center_y()
            } else if down {
                row.top
            } else {
                row.bottom
            }
        };
        let mut i = 0;
        while i < candidates.len() {
            let band_ref = metric(&candidates[i]);
            let mut end = i + 1;
            while end < candidates.len() && (metric(&candidates[end]) - band_ref).abs() <= px(2.) {
                end += 1;
            }
            let chosen = candidates[i..end]
                .iter()
                .min_by_key(|row| (row.left - x).max(x - row.right).max(px(0.)))
                .unwrap();
            if let Some(next) = row_source_for_x(&runs, &regions, chosen, x)
                && next != offset
                && let Some(next_caret) = caret_in(&runs, &regions, next)
            {
                let moved = if down {
                    next_caret.center().y > caret.center().y + px(1.)
                } else {
                    next_caret.center().y < caret.center().y - px(1.)
                };
                if moved {
                    return Some(next);
                }
            }
            i = end;
        }
        None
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
