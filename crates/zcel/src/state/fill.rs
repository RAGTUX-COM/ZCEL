//! Fill Down, Fill Right and the fill handle.
//!
//! Fill Down and Fill Right copy the selection's first row or column into
//! the rest of it. Dragging the fill handle extends the selection along one
//! axis and continues the series the selected cells start (see
//! [`zcel_core::fill`]), or, dragged back inside the selection, clears the
//! cells it leaves out. Formulas shift their relative references as they do
//! when pasted, and each filled cell takes its source cell's number format.
//! Sparklines fill too, joining their group, and so do hyperlinks, while
//! notes stay put, as in Excel.

use std::collections::HashMap;

use zcel_core::fill::{FillKind, FillOffers, Filled, Seed, Series, number_input};
use zcel_core::formula::shift_references;
use zcel_core::{
    CellRange, CellRef, CellStyle, CellValue, DateSystem, MAX_COLS, MAX_ROWS, NumberFormat,
    SheetId, StylePatch,
};

use super::links::LinkStep;
use super::styling::FormatLayers;
use super::{Change, GridState, MAX_TILED_EDITS};

/// What of the cells a fill brings along.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FillParts {
    #[default]
    All,
    /// Fill Formatting Only: what is in the cells stays.
    Formats,
    /// Fill Without Formatting: how the cells look stays.
    Contents,
}

/// How a fill goes on and what it brings: a choice of the AutoFill menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct FillHow {
    pub kind: FillKind,
    pub parts: FillParts,
}

impl FillHow {
    pub const AUTO: Self = Self::of(FillKind::Auto);
    pub const COPY: Self = Self::of(FillKind::Copy);
    pub const FORMATS: Self = Self {
        kind: FillKind::Copy,
        parts: FillParts::Formats,
    };
    pub const CONTENTS: Self = Self {
        kind: FillKind::Auto,
        parts: FillParts::Contents,
    };

    pub const fn of(kind: FillKind) -> Self {
        Self {
            kind,
            parts: FillParts::All,
        }
    }
}

/// How many lanes are looked at for what a fill can offer.
const OFFERING_LANES: usize = 1_000;

/// For each of the lanes `source` is filled in, whether a number by itself
/// in it is copied: Excel counts one beside texts, dates and empty cells,
/// but not beside numbers in other lanes.
fn numbers_alone<'a>(source: CellRange, lanes: impl Iterator<Item = &'a [Seed]>) -> Vec<bool> {
    let number = |lane: &[Seed]| lane.iter().any(|s| matches!(s, Seed::Number(_)));
    let has: Vec<bool> = lanes.map(number).collect();
    let several = has.iter().filter(|has| **has).count();
    let one_cell = source.start == source.end;
    let alone = has.into_iter();
    let alone = alone.map(|has| one_cell || several > usize::from(has));
    alone.collect()
}

/// A fill from `source` into `dest`, which lies beside it along the fill
/// direction and spans the same rows (or columns) across it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Fill {
    pub(super) source: CellRange,
    pub(super) dest: CellRange,
    /// Filling down or up, rather than right or left.
    pub(super) vertical: bool,
    pub(super) how: FillHow,
}

impl Fill {
    /// The cell `along` the fill direction in lane `across`.
    fn at(&self, along: u32, across: u32) -> CellRef {
        if self.vertical {
            CellRef::new(along, across)
        } else {
            CellRef::new(across, along)
        }
    }

    /// The source's first position along the fill direction, and its length.
    fn source_span(&self) -> (u32, u32) {
        if self.vertical {
            (self.source.start.row, self.source.rows())
        } else {
            (self.source.start.col, self.source.cols())
        }
    }

    /// The fill as copies of cells over others, each copy starting at the
    /// first cell of both: filling back, the source repeats from its end.
    fn copies(&self) -> Vec<(CellRange, CellRange)> {
        let (from, len) = self.source_span();
        let (lo, hi) = (*self.dest_span().start(), *self.dest_span().end());
        let lanes = self.lanes();
        let span =
            |a: u32, b: u32| CellRange::new(self.at(a, *lanes.start()), self.at(b, *lanes.end()));
        let part = (hi - lo + 1) % len;
        if hi >= from || part == 0 {
            return vec![(self.source, self.dest)];
        }
        let mut copies = vec![(
            span(from + len - part, from + len - 1),
            span(lo, lo + part - 1),
        )];
        if lo + part <= hi {
            copies.push((self.source, span(lo + part, hi)));
        }
        copies
    }

    fn lanes(&self) -> std::ops::RangeInclusive<u32> {
        if self.vertical {
            self.source.start.col..=self.source.end.col
        } else {
            self.source.start.row..=self.source.end.row
        }
    }

    fn dest_span(&self) -> std::ops::RangeInclusive<u32> {
        if self.vertical {
            self.dest.start.row..=self.dest.end.row
        } else {
            self.dest.start.col..=self.dest.end.col
        }
    }
}

/// `n` typed the way `format` shows it, when that reads back as the same
/// number with the same implied format, so a filled `2026-11-08` looks like
/// the typed `2026-11-07` above it.
fn typed_as(format: &NumberFormat, n: f64, system: DateSystem) -> Option<String> {
    let text = format.format_in(n, system);
    match CellValue::parse_input_in(&text, system)? {
        (CellValue::Number(m), Some(implied))
            if implied == *format && (m - n).abs() <= 1e-9 * n.abs().max(1.) =>
        {
            Some(text)
        }
        _ => None,
    }
}

impl GridState {
    /// Fill Down: copies the selection's top row into the rest of it, or
    /// with a single row selected, the row above into it.
    pub fn fill_down(&mut self) {
        self.fill_selection(true, false);
    }

    /// Fill Right: copies the selection's left column into the rest of it,
    /// or with a single column selected, the column to its left into it.
    pub fn fill_right(&mut self) {
        self.fill_selection(false, false);
    }

    /// Fill Up: copies the selection's bottom row into the rest of it, or
    /// with a single row selected, the row below into it.
    pub fn fill_up(&mut self) {
        self.fill_selection(true, true);
    }

    /// Fill Left: copies the selection's right column into the rest of
    /// it, or with a single column selected, the column to its right.
    pub fn fill_left(&mut self) {
        self.fill_selection(false, true);
    }

    fn fill_selection(&mut self, vertical: bool, back: bool) {
        if !self.commit() {
            return;
        }
        // Each sheet of a group is filled from its own cells, as in Excel.
        if self.over_group(|s| s.fill_selection(vertical, back)) {
            return;
        }
        if self.spreads() || self.shown_areas().is_some() {
            return self.fill_areas(vertical, back);
        }
        let sel = self.selection();
        if back {
            return self.fill_selection_back(sel, vertical);
        }
        let (start, end, max) = if vertical {
            (sel.start.row, sel.end.row, MAX_ROWS)
        } else {
            (sel.start.col, sel.end.col, MAX_COLS)
        };
        let span = |a: u32, b: u32| {
            if vertical {
                CellRange::new(CellRef::new(a, sel.start.col), CellRef::new(b, sel.end.col))
            } else {
                CellRange::new(CellRef::new(sel.start.row, a), CellRef::new(sel.end.row, b))
            }
        };
        let (source, dest) = if start == end {
            if start == 0 {
                return;
            }
            (span(start - 1, start - 1), sel)
        } else {
            // Whole rows or columns fill only as far as the sheet has data.
            let end = if end == max - 1 {
                let used = self
                    .book
                    .used_range(self.sheet)
                    .map_or(0, |u| if vertical { u.end.row } else { u.end.col });
                used.min(end)
            } else {
                end
            };
            if end <= start {
                return;
            }
            (span(start, start), span(start + 1, end))
        };
        self.fill(Fill {
            source,
            dest,
            vertical,
            how: FillHow::COPY,
        });
    }

    /// Fill Down, Right, Up or Left over several areas, as one undoable
    /// step and as Excel's `Range.FillDown` and the rest do it: the areas
    /// that span the same columns (rows, when filling right or left) fill
    /// together, from the first row of the topmost of them into every
    /// other cell of theirs (the last row of the lowest, filling up). An
    /// area alone in its columns fills as it would alone, but that one
    /// row is not filled from the row beside it.
    fn fill_areas(&mut self, vertical: bool, back: bool) {
        let across = |a: &CellRange| {
            if vertical {
                (a.start.col, a.end.col)
            } else {
                (a.start.row, a.end.row)
            }
        };
        let along = |a: &CellRange| {
            if vertical {
                (a.start.row, a.end.row)
            } else {
                (a.start.col, a.end.col)
            }
        };
        let span = |lanes: (u32, u32), (a, b): (u32, u32)| {
            if vertical {
                CellRange::new(CellRef::new(a, lanes.0), CellRef::new(b, lanes.1))
            } else {
                CellRange::new(CellRef::new(lanes.0, a), CellRef::new(lanes.1, b))
            }
        };
        // Whole rows or columns fill only as far as the sheet has data.
        let used = self
            .book
            .used_range(self.sheet)
            .map_or(0, |u| if vertical { u.end.row } else { u.end.col });
        let areas = self.areas_taken();
        let mut groups: Vec<(u32, u32)> = areas.iter().map(across).collect();
        groups.sort_unstable();
        groups.dedup();
        let mut fills = Vec::new();
        for lanes in groups {
            let group = areas.iter().filter(|a| across(a) == lanes);
            let spans: Vec<(u32, u32)> = group.map(along).collect();
            let Some(line) = (if back {
                spans.iter().map(|s| s.1).max()
            } else {
                spans.iter().map(|s| s.0).min()
            }) else {
                continue;
            };
            let source = span(lanes, (line, line));
            for (start, end) in spans {
                let end = end.min(used.max(start));
                let (start, end) = match (back, start <= line && line <= end) {
                    (false, true) => (line + 1, end),
                    (true, true) if line == 0 => continue,
                    (true, true) => (start, line - 1),
                    (_, false) => (start, end),
                };
                if start <= end {
                    fills.push(Fill {
                        source,
                        dest: span(lanes, (start, end)),
                        vertical,
                        how: FillHow::COPY,
                    });
                }
            }
        }
        self.one_step(|s| {
            let refusals = s.refusal_count();
            for fill in fills {
                s.fill(fill);
                if s.refusal_count() != refusals {
                    return false;
                }
            }
            true
        });
    }

    /// Fill Up and Fill Left: the last row (or column) of `sel` copied
    /// into the rest, or the line after a single one into it.
    fn fill_selection_back(&mut self, sel: CellRange, vertical: bool) {
        let (start, end, max) = if vertical {
            (sel.start.row, sel.end.row, MAX_ROWS)
        } else {
            (sel.start.col, sel.end.col, MAX_COLS)
        };
        let span = |a: u32, b: u32| {
            if vertical {
                CellRange::new(CellRef::new(a, sel.start.col), CellRef::new(b, sel.end.col))
            } else {
                CellRange::new(CellRef::new(sel.start.row, a), CellRef::new(sel.end.row, b))
            }
        };
        let (source, dest) = if start == end {
            if end + 1 >= max {
                return;
            }
            (span(end + 1, end + 1), sel)
        } else if end == max - 1 {
            // Whole rows or columns: their last line holds nothing to copy.
            return;
        } else {
            (span(end, end), span(start, end - 1))
        };
        self.fill(Fill {
            source,
            dest,
            vertical,
            how: FillHow::COPY,
        });
    }

    /// Where a fill-handle drag to `cell` leaves the selection: extended
    /// to it along whichever axis it lies further out on, or, when it is
    /// back inside the selection, cut short at it.
    pub fn fill_target(&self, cell: CellRef) -> CellRange {
        let s = self.selection();
        let beyond = |at: u32, lo: u32, hi: u32| {
            i64::from(at.saturating_sub(hi)).max(i64::from(lo.saturating_sub(at)))
        };
        let down = beyond(cell.row, s.start.row, s.end.row);
        let across = beyond(cell.col, s.start.col, s.end.col);
        let (start, end) = (s.start, s.end);
        if down == 0 && across == 0 {
            let (up, back) = (end.row - cell.row, end.col - cell.col);
            return if up == 0 && back == 0 {
                s
            } else if up >= back {
                CellRange::new(start, CellRef::new(cell.row, end.col))
            } else {
                CellRange::new(start, CellRef::new(end.row, cell.col))
            };
        }
        if down >= across {
            let row = cell.row;
            if row > end.row {
                CellRange::new(start, CellRef::new(row, end.col))
            } else {
                CellRange::new(CellRef::new(row, start.col), end)
            }
        } else if cell.col > end.col {
            CellRange::new(start, CellRef::new(end.row, cell.col))
        } else {
            CellRange::new(CellRef::new(start.row, cell.col), end)
        }
    }

    /// The target of a fill-handle drag to `cell`, scrolling to keep the
    /// pointer's cell in view so dragging at the edge moves on.
    pub fn fill_preview(&mut self, cell: CellRef) -> CellRange {
        self.scroll_into_view(cell);
        self.fill_target(cell)
    }

    /// The lists the fill handle steps words through, in place of the
    /// days and months alone (the Custom Lists dialog sets them).
    pub fn set_custom_lists(&mut self, lists: Vec<Vec<String>>) {
        // PivotTables sort their items by them too.
        self.book.set_sort_lists(lists.clone());
        self.custom_lists = lists;
    }

    /// A double-click on the fill handle: the selection extended down as
    /// far as the data in the column beside it (the left neighbour if it
    /// has data at the top row, else the right), or `None` when there is
    /// nowhere to fill.
    pub fn fill_to_adjacent(&self) -> Option<CellRange> {
        let s = self.selection();
        let occupied = |row: u32, col: u32| self.is_occupied(CellRef::new(row, col));
        let beside = if s.start.col > 0 && occupied(s.start.row, s.start.col - 1) {
            s.start.col - 1
        } else if s.end.col + 1 < MAX_COLS && occupied(s.start.row, s.end.col + 1) {
            s.end.col + 1
        } else {
            return None;
        };
        let mut last = s.end.row;
        while last + 1 < MAX_ROWS && occupied(last + 1, beside) {
            last += 1;
        }
        (last > s.end.row).then(|| CellRange::new(s.start, CellRef::new(last, s.end.col)))
    }

    /// Ends a fill-handle drag at `target` (from [`GridState::fill_target`]):
    /// continues the selection's series into the new cells, or clears the
    /// selected cells left outside a smaller target. Either is one undoable
    /// step, and `target` becomes the selection.
    #[cfg(test)]
    pub fn fill_to(&mut self, target: CellRange) {
        self.fill_to_as(target, FillHow::AUTO);
    }

    /// How a drag of the fill handle to `target` fills with Ctrl held: the
    /// other way than without, so series are copied and a number alone
    /// counts.
    pub fn fill_with_ctrl(&self, target: CellRange) -> FillHow {
        let s = self.selection();
        let vertical = target.start.col == s.start.col && target.end.col == s.end.col;
        let offers = self.fill_offers(s, vertical);
        match offers.counts || !offers.series {
            true => FillHow::COPY,
            false => FillHow::of(FillKind::Series),
        }
    }

    /// Which choices of the AutoFill menus make a difference to a fill
    /// from `source`, down or up or (not `vertical`) across.
    pub fn fill_offers(&self, source: CellRange, vertical: bool) -> FillOffers {
        // Whole rows and columns only as far as they are used.
        let Some(used) = self.used_part(source) else {
            return FillOffers::default();
        };
        let used = match vertical {
            true => CellRange::new(
                CellRef::new(source.start.row, used.start.col),
                CellRef::new(used.end.row, used.end.col),
            ),
            false => CellRange::new(
                CellRef::new(used.start.row, source.start.col),
                CellRef::new(used.end.row, used.end.col),
            ),
        };
        let fill = Fill {
            source: used,
            dest: used,
            vertical,
            how: FillHow::AUTO,
        };
        let (start, len) = fill.source_span();
        let lanes = fill.lanes().take(OFFERING_LANES).map(|across| {
            let cells = (0..len).map(|i| fill.at(start + i, across));
            cells.map(|at| self.seed_at(at)).collect()
        });
        let lanes: Vec<Vec<Seed>> = lanes.collect();
        let alone = numbers_alone(source, lanes.iter().map(Vec::as_slice));
        let offers = lanes.iter().zip(alone);
        offers.fold(FillOffers::default(), |offers, (seeds, alone)| {
            offers.or(FillOffers::of(seeds, &self.custom_lists, alone))
        })
    }

    /// The cell as a fill sees it.
    fn seed_at(&self, at: CellRef) -> Seed {
        let (book, sheet) = (&self.book, self.sheet);
        Seed::shown(
            &book.input(sheet, at).unwrap_or_default(),
            book.get(sheet, at),
            book.format_at(sheet, at),
        )
    }

    /// `Self::fill_to`, going on and bringing along what `how` says.
    pub fn fill_to_as(&mut self, target: CellRange, how: FillHow) {
        if !self.commit() {
            return;
        }
        let s = self.selection();
        if target == s || target.start != s.start && target.end != s.end {
            return;
        }
        if self.over_group(|s| s.fill_to_as(target, how)) {
            return;
        }
        if self.fill_meets_merges(s, target) {
            return;
        }
        let vertical = target.start.col == s.start.col && target.end.col == s.end.col;
        if !vertical && (target.start.row != s.start.row || target.end.row != s.end.row) {
            return;
        }
        if s.contains(target.start) && s.contains(target.end) {
            let cleared = if vertical {
                CellRange::new(CellRef::new(target.end.row + 1, s.start.col), s.end)
            } else {
                CellRange::new(CellRef::new(s.start.row, target.end.col + 1), s.end)
            };
            let sheet = self.sheet;
            let edits = self
                .book
                .inputs_in(sheet, cleared)
                .into_iter()
                .map(|(at, _)| (sheet, at, String::new()))
                .collect();
            self.clip = None;
            let (links, undo_len) = (LinkStep::capture(self), self.undo.len());
            let refusals = self.refusal_count();
            self.apply(edits);
            // Cleared as Clear Contents clears, links and all.
            if self.refusal_count() == refusals {
                self.clear_links_touching(cleared, links, undo_len);
            }
        } else {
            let dest = match (vertical, target.end == s.end) {
                (true, false) => {
                    CellRange::new(CellRef::new(s.end.row + 1, s.start.col), target.end)
                }
                (true, true) => {
                    CellRange::new(target.start, CellRef::new(s.start.row - 1, s.end.col))
                }
                (false, false) => {
                    CellRange::new(CellRef::new(s.start.row, s.end.col + 1), target.end)
                }
                (false, true) => {
                    CellRange::new(target.start, CellRef::new(s.end.row, s.start.col - 1))
                }
            };
            self.fill(Fill {
                source: s,
                dest,
                vertical,
                how,
            });
        }
        self.anchor = target.start;
        self.extent = target.end;
        if !target.contains(self.active) {
            self.active = target.start;
        }
        self.tab_origin = None;
    }

    /// Writes a fill, with the source's validation rules, sparklines and
    /// hyperlinks, as one undoable step. Notes stay where they are, as in
    /// Excel.
    fn fill(&mut self, fill: Fill) {
        self.fill_with(fill, None);
    }

    /// [`Self::fill`], the one source cell continued with `values` when
    /// given (Fill > Series; see [`Series::values`]).
    pub(super) fn fill_with(&mut self, fill: Fill, values: Option<&[f64]>) {
        if self.fill_meets_merges(fill.source, fill.dest) {
            return;
        }
        if fill.how.parts == FillParts::Formats {
            self.fill_cells(fill, values);
            return;
        }
        let validation = self.fill_validations(fill.source, fill.dest, fill.vertical);
        let (sparklines, undo_len) = (self.book.sparkline_snapshot(), self.undo.len());
        let refusals = self.refusal_count();
        self.fill_cells(fill, values);
        if self.refusal_count() == refusals {
            self.book
                .fill_sparklines(self.sheet, fill.source, fill.dest, fill.vertical);
            self.record_sparklines_since(sparklines, undo_len);
            self.fill_links(fill, undo_len);
            if fill.vertical {
                // A column filled from its first cell to its last is
                // calculated, though that cell itself was not written.
                self.settle_columns_over(fill.source.union(&fill.dest), undo_len);
            }
        }
        self.end_fill_validations(validation);
    }

    /// The source's links repeated over the fill as its cells are, in
    /// place of those there, as Excel's fills (series or not) do: a link
    /// with a cell in the source stays.
    fn fill_links(&mut self, fill: Fill, undo_len: usize) {
        let (start, len) = fill.source_span();
        let (start, len) = (i64::from(start), i64::from(len));
        let span = fill.dest_span();
        let (first, last) = (i64::from(*span.start()), i64::from(*span.end()));
        let offsets: Vec<(i64, i64)> = ((first - start).div_euclid(len)
            ..=(last - start).div_euclid(len))
            .map(|k| k * len)
            .map(|by| if fill.vertical { (by, 0) } else { (0, by) })
            .collect();
        let links = if self.may_insert_links() {
            self.book.links_in(self.sheet, fill.source)
        } else {
            Vec::new()
        };
        let before = LinkStep::capture(self);
        self.book.paste_links(
            self.sheet,
            fill.dest,
            &links,
            &offsets,
            false,
            Some(fill.source),
        );
        self.record_links(before, undo_len);
    }

    fn fill_cells(&mut self, fill: Fill, values: Option<&[f64]>) {
        let sheet = self.sheet;
        let book = &self.book;
        let parts = fill.how.parts;
        let (source_start, source_len) = fill.source_span();
        let dest_len = u64::from(fill.dest_span().end() - fill.dest_span().start() + 1);

        // Each lane (column when filling down) is filled from its own cells.
        let lanes: Vec<(u32, Vec<CellRef>, Vec<Seed>)> = fill
            .lanes()
            .filter_map(|across| {
                let cells: Vec<CellRef> = (0..source_len)
                    .map(|i| fill.at(source_start + i, across))
                    .collect();
                let seeds: Vec<Seed> = cells.iter().map(|&at| self.seed_at(at)).collect();
                let formatted = parts == FillParts::Formats
                    || cells
                        .iter()
                        .any(|&at| book.applied_format(sheet, at).is_some());
                let empty = seeds.iter().all(|s| *s == Seed::Empty);
                (!empty || formatted).then_some((across, cells, seeds))
            })
            .collect();
        if lanes.len() as u64 * dest_len > MAX_TILED_EDITS {
            return;
        }

        // Clear what is there first, as pasting does, so empty source
        // cells empty their targets.
        let cleared = match parts {
            FillParts::Formats => Vec::new(),
            _ => book.inputs_in(sheet, fill.dest),
        };
        let mut edits: Vec<(SheetId, CellRef, zcel_core::CellInput)> = cleared
            .into_iter()
            .map(|(at, _)| (sheet, at, String::new().into()))
            .collect();
        // Copies of cells holding rich text, which keep their runs, of
        // those holding pictures, and of kept formulas, which stay kept.
        let mut rich: Vec<(SheetId, CellRef, zcel_core::CellInput)> = Vec::new();
        // Runs of one format along a lane, as (first, last, lane, format).
        let mut runs: Vec<(u32, u32, u32, NumberFormat)> = Vec::new();
        // Runs of one source style along a lane that change their targets,
        // as (first, last, lane, style).
        let mut style_runs: Vec<(u32, u32, u32, CellStyle)> = Vec::new();
        let alone = numbers_alone(fill.source, lanes.iter().map(|(_, _, s)| s.as_slice()));
        for ((across, cells, seeds), alone) in lanes.into_iter().zip(alone) {
            let series = if let (Some(values), [seed]) = (values, seeds.as_slice()) {
                Series::values(seed.clone(), values.to_vec())
            } else {
                let kind = fill.how.kind;
                Series::of_kind(seeds, book.date_system(), &self.custom_lists, kind, alone)
            };
            let mut run: Option<(u32, u32, Option<NumberFormat>)> = None;
            let mut style_run: Option<(u32, u32, CellStyle, bool)> = None;
            for along in fill.dest_span() {
                let (i, filled) = series.at(i64::from(along) - i64::from(source_start));
                let (from, to) = (cells[i], fill.at(along, across));
                let mut format = match parts {
                    // One that typing implied has to be given here.
                    FillParts::Formats => book.format_at(sheet, from).cloned(),
                    _ => book.applied_format(sheet, from).cloned(),
                };
                let style = book.style_at(sheet, from);
                let restyles = book.style_at(sheet, to) != style;
                style_run = match style_run {
                    Some((first, _, s, any)) if s == style => {
                        Some((first, along, s, any || restyles))
                    }
                    previous => {
                        if let Some((first, last, s, true)) = previous {
                            style_runs.push((first, last, across, s));
                        }
                        Some((along, along, style, restyles))
                    }
                };
                // A number as it is, not typed in a way that says how it looks.
                let plain = |at: CellRef| match (book.get(sheet, at), book.is_formula(sheet, at)) {
                    (Some(CellValue::Number(n)), false) => Some(number_input(*n)),
                    _ => None,
                };
                let input = match filled {
                    _ if parts == FillParts::Formats => None,
                    Filled::Number(n) if parts == FillParts::Contents => {
                        Some(number_input(n).into())
                    }
                    Filled::Copy if parts == FillParts::Contents && plain(from).is_some() => {
                        plain(from).map(Into::into)
                    }
                    Filled::Empty => None,
                    Filled::Copy if book.kept_formula(sheet, from).is_some() => {
                        // A kept formula fills as one, its references
                        // shifted as Excel shifts them.
                        let kept = book.kept_formula(sheet, from).expect("checked");
                        let rows = i64::from(to.row) - i64::from(from.row);
                        let cols = i64::from(to.col) - i64::from(from.col);
                        let copy = zcel_core::CellInput::Kept(kept.copied(rows, cols));
                        rich.push((sheet, to, copy));
                        None
                    }
                    Filled::Copy => {
                        let input = book.input(sheet, from).unwrap_or_default();
                        Some(match input.strip_prefix('=') {
                            Some(src) => {
                                // The copies take the format the formula
                                // gave its cell when it was entered.
                                format =
                                    format.or_else(|| book.implied_format(sheet, from).cloned());
                                let rows = i64::from(to.row) - i64::from(from.row);
                                let cols = i64::from(to.col) - i64::from(from.col);
                                let input = format!("={}", shift_references(src, rows, cols));
                                book.copied_input(input, book.get(sheet, from))
                            }
                            None => {
                                if let Some(whole) = book.untyped_input(sheet, from) {
                                    rich.push((sheet, to, whole));
                                }
                                input.into_owned().into()
                            }
                        })
                    }
                    Filled::Text(text) => {
                        let quoted = book.is_quoted(sheet, from);
                        let text = text.strip_prefix('\'').map_or(text.as_str(), |t| t);
                        Some(zcel_core::CellInput::text(text).marked(quoted))
                    }
                    Filled::Number(n) => {
                        let input = match (&format, book.format_at(sheet, from)) {
                            // A format implied by typing: type the new number the same way.
                            (None, Some(implied)) => typed_as(implied, n, book.date_system())
                                .unwrap_or_else(|| {
                                    format = Some(implied.clone());
                                    number_input(n)
                                }),
                            _ => number_input(n),
                        };
                        Some(input.into())
                    }
                };
                if let Some(input) = input {
                    edits.push((sheet, to, input));
                }
                // An unformatted source resets a formatted target to General.
                let format = format.or_else(|| {
                    let had = match parts {
                        FillParts::Formats => book.format_at(sheet, to),
                        _ => book.applied_format(sheet, to),
                    };
                    had.filter(|f| !f.is_general())
                        .map(|_| NumberFormat::general())
                });
                run = match run {
                    Some((first, _, f)) if f == format => Some((first, along, f)),
                    previous => {
                        if let Some((first, last, Some(f))) = previous {
                            runs.push((first, last, across, f));
                        }
                        Some((along, along, format))
                    }
                };
            }
            if let Some((first, last, Some(f))) = run {
                runs.push((first, last, across, f));
            }
            if let Some((first, last, s, true)) = style_run {
                style_runs.push((first, last, across, s));
            }
        }

        if parts == FillParts::Contents {
            runs.clear();
            style_runs.clear();
        }
        // Neighbouring lanes with the same runs share one format layer.
        let mut layers: Vec<(CellRange, NumberFormat)> = Vec::new();
        let mut open: HashMap<(u32, u32, String), usize> = HashMap::new();
        for (first, last, across, format) in runs {
            let key = (first, last, format.code().to_owned());
            if let Some(&i) = open.get(&key) {
                let end = layers[i].0.end;
                let lane = if fill.vertical { end.col } else { end.row };
                if lane + 1 == across {
                    layers[i].0 = CellRange::new(layers[i].0.start, fill.at(last, across));
                    continue;
                }
            }
            open.insert(key, layers.len());
            layers.push((
                CellRange::new(fill.at(first, across), fill.at(last, across)),
                format,
            ));
        }

        // Conditional formats are formats too, where they may change.
        let either = |r: &CellRange| {
            r.intersection(&fill.source).is_some() || r.intersection(&fill.dest).is_some()
        };
        let allowed = self
            .book
            .active_protection(sheet)
            .is_none_or(|p| p.format_cells);
        let rules = allowed
            && parts != FillParts::Contents
            && self
                .book
                .conditional_rules(sheet)
                .iter()
                .any(|rule| rule.pivot.is_none() && rule.ranges.iter().any(either));
        if edits.is_empty()
            && rich.is_empty()
            && layers.is_empty()
            && style_runs.is_empty()
            && !rules
        {
            return;
        }
        let view = self.view();
        let formats = (!layers.is_empty() || !style_runs.is_empty() || rules)
            .then(|| FormatLayers::capture(&self.book, sheet));
        for (range, format) in layers {
            self.book.set_format(sheet, range, format);
        }
        for (first, last, across, style) in style_runs {
            let range = CellRange::new(fill.at(first, across), fill.at(last, across));
            self.book
                .set_style(sheet, range, StylePatch::from_style(style));
        }
        if rules {
            for (source, dest) in fill.copies() {
                self.book.copy_conditional_rules(sheet, source, sheet, dest);
            }
        }
        let mut inverse = self.book.restore_inputs(&edits);
        if !rich.is_empty() {
            let mut first = self.book.apply_inputs(&rich);
            first.append(&mut inverse);
            inverse = first;
        }
        self.revision += 1;
        self.clip = None;
        self.push_change(Change {
            edits: inverse,
            formats: formats.map(super::FormatStep::Layers),
            ..Change::at(view)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::Book;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn state(cells: &[(&str, &str)]) -> GridState {
        let mut s = GridState::new(Book::new());
        s.set_viewport(20. * crate::state::DEFAULT_ROW_H, 1000.);
        for (cell, input) in cells {
            s.set_cell(at(cell), input).unwrap();
        }
        s
    }

    fn select(s: &mut GridState, range: &str) {
        let (a, b) = range.split_once(':').unwrap_or((range, range));
        s.select(at(a), false);
        s.select(at(b), true);
    }

    fn inputs(s: &GridState, cells: &[&str]) -> Vec<String> {
        cells
            .iter()
            .map(|c| s.input(at(c)).as_deref().unwrap_or_default().to_owned())
            .collect()
    }

    #[test]
    fn a_fill_takes_conditional_formats_with_it() {
        use zcel_core::ConditionalRule;
        use zcel_core::conditional::Rule;
        let mut s = state(&[("B2", "1"), ("B3", "5"), ("B4", "2"), ("C2", "x")]);
        let ranges = |s: &GridState| -> Vec<String> {
            let rules = s.conditional_rules().iter();
            rules.map(ConditionalRule::ranges_text).collect()
        };
        select(&mut s, "B3:B4");
        s.add_conditional_rule(
            Rule::Duplicates { unique: false },
            StylePatch::default(),
            false,
        )
        .unwrap();
        s.fill_to(CellRange::new(at("B3"), at("B9")));
        assert_eq!(ranges(&s), ["B3:B9"]);
        s.undo();
        assert_eq!(ranges(&s), ["B3:B4"]);
        // Back over three cells by a pattern of two, only the first with
        // the rule: every other one takes it.
        select(&mut s, "B4:B5");
        s.fill_to(CellRange::new(at("B1"), at("B5")));
        assert_eq!(ranges(&s), ["B2", "B4"]);
        s.undo();
        // Cells without one take it away.
        select(&mut s, "C3:C4");
        s.add_conditional_rule(
            Rule::Duplicates { unique: true },
            StylePatch::default(),
            false,
        )
        .unwrap();
        select(&mut s, "C2:C4");
        s.fill_down();
        assert_eq!(ranges(&s), ["B3:B4"]);
    }

    #[test]
    fn fill_down_copies_the_top_row_and_shifts_references() {
        let mut s = state(&[("A1", "1"), ("B1", "=A1*$C$1"), ("A3", "old"), ("C1", "2")]);
        select(&mut s, "A1:B3");
        s.fill_down();
        assert_eq!(
            inputs(&s, &["A2", "A3", "B2", "B3"]),
            ["1", "1", "=A2*$C$1", "=A3*$C$1"]
        );
        assert_eq!(s.value(at("B3")), Some(&CellValue::Number(2.)));
        assert_eq!(s.selection().to_string(), "A1:B3");
        // One step undoes it all.
        s.undo();
        assert_eq!(inputs(&s, &["A2", "A3", "B3"]), ["", "old", ""]);
        s.redo();
        assert_eq!(inputs(&s, &["A3"]), ["1"]);
    }

    #[test]
    fn filling_from_a_kept_formula_makes_kept_copies_with_shifted_references() {
        let mut s = state(&[("B3", "old")]);
        let kept = zcel_core::KeptFormula {
            formula: "VLOOKUP(A1,[1]Sheet1!$A:$C,2,0)".to_owned(),
            value: CellValue::Number(5.),
            array: None,
            dynamic: false,
        };
        let sheet = s.sheet();
        s.book
            .apply_inputs(&[(sheet, at("B1"), zcel_core::CellInput::Kept(kept))]);
        select(&mut s, "B1:B3");
        s.fill_down();
        // Excel for Windows fills `=VLOOKUP(A2,[ext.xlsx]Sheet1!$A:$C,2,0)`.
        for (cell, want) in [
            ("B2", "VLOOKUP(A2,[1]Sheet1!$A:$C,2,0)"),
            ("B3", "VLOOKUP(A3,[1]Sheet1!$A:$C,2,0)"),
        ] {
            let copy = s.kept_formula(at(cell)).expect("kept");
            assert_eq!(copy.formula, want);
            assert_eq!(copy.value, CellValue::Error(zcel_core::CellError::NA));
        }
        s.undo();
        assert_eq!(inputs(&s, &["B2", "B3"]), ["", "old"]);
        assert!(s.kept_formula(at("B1")).is_some());
    }

    #[test]
    fn fill_down_on_one_row_copies_the_row_above() {
        let mut s = state(&[("B4", "=B3+1"), ("C4", "x")]);
        select(&mut s, "B5:C5");
        s.fill_down();
        assert_eq!(inputs(&s, &["B5", "C5"]), ["=B4+1", "x"]);
        // Nothing above row 1.
        select(&mut s, "A1");
        s.fill_down();
        assert!(!s.is_occupied(at("A1")));
    }

    #[test]
    fn fill_right_copies_the_left_column() {
        let mut s = state(&[("A1", "=A2"), ("A2", "5"), ("C2", "gone")]);
        select(&mut s, "A1:C2");
        s.fill_right();
        assert_eq!(
            inputs(&s, &["B1", "C1", "B2", "C2"]),
            ["=B2", "=C2", "5", "5"]
        );
    }

    #[test]
    fn whole_columns_fill_down_as_far_as_the_data() {
        let mut s = state(&[("A1", "7"), ("B5", "x")]);
        s.select_columns(0, false);
        s.fill_down();
        assert_eq!(inputs(&s, &["A5", "A6"]), ["7", ""]);
    }

    #[test]
    fn fills_carry_sparklines_into_their_group_and_leave_notes_as_excel_does() {
        let mut s = state(&[
            ("A1", "1"),
            ("B1", "2"),
            ("A2", "3"),
            ("B2", "4"),
            ("A3", "5"),
            ("B3", "6"),
        ]);
        select(&mut s, "A1:B1");
        s.insert_sparklines(zcel_core::SparklineKind::Column)
            .unwrap();
        s.select(at("A1"), false);
        s.set_note("Top").unwrap();
        s.select(at("C2"), false);
        s.set_note("Kept").unwrap();
        let placed = |s: &GridState| -> Vec<Vec<(String, String)>> {
            s.book
                .sparklines(s.sheet())
                .unwrap()
                .groups()
                .iter()
                .map(|g| {
                    g.sparklines
                        .iter()
                        .map(|l| (l.at.to_string(), l.formula.clone()))
                        .collect()
                })
                .collect()
        };
        select(&mut s, "A1:C3");
        s.fill_down();
        assert_eq!(
            placed(&s),
            [vec![
                ("C1".to_owned(), "Sheet1!A1:B1".to_owned()),
                ("C2".to_owned(), "Sheet1!A2:B2".to_owned()),
                ("C3".to_owned(), "Sheet1!A3:B3".to_owned()),
            ]]
        );
        let note = |s: &GridState, cell: &str| s.note_at(at(cell)).map(|n| n.text.clone());
        assert_eq!(note(&s, "A2"), None, "notes are not filled");
        assert_eq!(note(&s, "C2").as_deref(), Some("Kept"));
        s.undo();
        assert_eq!(placed(&s)[0].len(), 1);
        assert_eq!(inputs(&s, &["A2"]), ["3"]);
        s.redo();
        assert_eq!(placed(&s)[0].len(), 3);

        // The handle carries a sparkline alone in its cell, and across.
        select(&mut s, "C3");
        s.fill_to(CellRange::new(at("C3"), at("C5")));
        assert_eq!(placed(&s)[0][4].1, "Sheet1!A5:B5");
        select(&mut s, "C1:D1");
        s.fill_right();
        assert_eq!(
            placed(&s)[0][5],
            ("D1".to_owned(), "Sheet1!B1:C1".to_owned())
        );
        s.undo();
        assert_eq!(placed(&s)[0].len(), 5);

        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Book.xlsx");
        zcel_io::save(&s.book, s.sheet(), &path).unwrap();
        let again = zcel_io::load(&path).unwrap().book;
        let sheet = again.first_sheet();
        let groups = again.sparklines(sheet).unwrap().groups();
        assert_eq!(groups.len(), 1, "one group, as Excel fills it");
        assert_eq!(groups[0].sparklines.len(), 5);
        assert_eq!(groups[0].kind, zcel_core::SparklineKind::Column);
        assert_eq!(again.note_at(sheet, at("C2")).unwrap().text, "Kept");
    }

    #[test]
    fn fills_carry_hyperlinks_over_those_there_as_excel_does() {
        let mut s = state(&[("A1", "1"), ("C1", "c"), ("E1", "1"), ("E2", "2")]);
        let links = |s: &GridState| -> Vec<String> {
            let mut out: Vec<String> = s
                .book
                .hyperlinks(s.sheet())
                .iter()
                .map(|(r, l)| {
                    let to = l.target.address();
                    let to = to.trim_start_matches("https://").trim_end_matches('/');
                    if r.is_single() {
                        format!("{}->{to}", r.start)
                    } else {
                        format!("{}:{}->{to}", r.start, r.end)
                    }
                })
                .collect();
            out.sort();
            out
        };
        for (cells, to) in [("A1", "a"), ("A3", "a3"), ("C2:C5", "c"), ("E1", "e")] {
            select(&mut s, cells);
            s.set_hyperlink(&format!("https://{to}/"), None).unwrap();
        }

        // Fill Down puts one link over the cells filled, in place of A3's;
        // filling from an unlinked cell takes off a link it reaches, whole.
        select(&mut s, "A1:A4");
        s.fill_down();
        select(&mut s, "C1:C3");
        s.fill_down();
        assert_eq!(links(&s), ["A1->a", "A2:A4->a", "E1->e"]);
        s.undo();
        assert_eq!(links(&s), ["A1->a", "A2:A4->a", "C2:C5->c", "E1->e"]);

        // The handle repeats the links of a series as it does the cells.
        select(&mut s, "E1:E2");
        s.fill_to(CellRange::new(at("E1"), at("E6")));
        assert_eq!(inputs(&s, &["E5", "E6"]), ["5", "6"]);
        assert_eq!(
            links(&s),
            ["A1->a", "A2:A4->a", "C2:C5->c", "E1->e", "E3->e", "E5->e"]
        );

        // Dragged back inside, the cells left out are cleared, and their
        // links go whole, as Clear Contents takes them.
        select(&mut s, "A1:A4");
        s.fill_to(CellRange::new(at("A1"), at("A3")));
        assert_eq!(links(&s), ["A1->a", "C2:C5->c", "E1->e", "E3->e", "E5->e"]);
        s.undo();
        assert_eq!(links(&s)[1], "A2:A4->a");

        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Book.xlsx");
        zcel_io::save(&s.book, s.sheet(), &path).unwrap();
        let again = zcel_io::load(&path).unwrap().book;
        let sheet = again.first_sheet();
        let at_e = |cell: &str| again.hyperlink_at(sheet, at(cell)).is_some();
        assert!(at_e("E5") && !at_e("E4") && at_e("A3"));
    }

    #[test]
    fn fills_carry_number_formats() {
        let mut s = state(&[("A1", "1.5"), ("B1", "2"), ("A2", "3"), ("B2", "4")]);
        select(&mut s, "A1");
        s.set_number_format(NumberFormat::new("$#,##0.00"));
        select(&mut s, "B2");
        s.set_number_format(NumberFormat::new("0%"));
        select(&mut s, "A1:B2");
        s.fill_down();
        assert_eq!(s.display(at("A2")).as_deref(), Some("$1.50"));
        // An unformatted source shows plainly in a formatted target.
        assert_eq!(s.display(at("B2")).as_deref(), Some("2"));
        s.undo();
        assert_eq!(s.display(at("A2")).as_deref(), Some("3"));
        assert_eq!(s.display(at("B2")).as_deref(), Some("400%"));
    }

    #[test]
    fn fills_carry_cell_styles() {
        use super::super::FontToggle;
        let mut s = state(&[("A1", "1"), ("B1", "2"), ("B3", "x")]);
        select(&mut s, "A1");
        s.toggle_font(FontToggle::Bold);
        select(&mut s, "B3");
        s.toggle_font(FontToggle::Italic);
        select(&mut s, "A1:B3");
        s.fill_down();
        assert!(s.style_at(at("A2")).bold && s.style_at(at("A3")).bold);
        // A plain source makes a styled target plain.
        assert!(!s.style_at(at("B3")).italic);
        s.undo();
        assert!(!s.style_at(at("A2")).bold);
        assert!(s.style_at(at("B3")).italic);
    }

    #[test]
    fn handle_targets_follow_the_further_axis() {
        let mut s = state(&[]);
        select(&mut s, "B2:C3");
        let t = |s: &GridState, c: &str| s.fill_target(at(c)).to_string();
        assert_eq!(t(&s, "D9"), "B2:C9");
        assert_eq!(t(&s, "H4"), "B2:H3");
        assert_eq!(t(&s, "A3"), "A2:C3");
        assert_eq!(t(&s, "B1"), "B1:C3");
        // A tie goes down or up.
        assert_eq!(t(&s, "A1"), "B1:C3");
        assert_eq!(t(&s, "C3"), "B2:C3");
        assert_eq!(t(&s, "C2"), "B2:C2");
        assert_eq!(t(&s, "B3"), "B2:B3");
    }

    #[test]
    fn dragging_the_handle_continues_series() {
        let mut s = state(&[
            ("A1", "1"),
            ("A2", "3"),
            ("B1", "Item 1"),
            ("B2", "Item 2"),
            ("C1", "=A1*2"),
            ("C2", "=A2*2"),
            ("D1", "5"),
            ("E1", "x"),
            ("E2", "y"),
        ]);
        select(&mut s, "A1:E2");
        let target = s.fill_target(at("A5"));
        s.fill_to(target);
        assert_eq!(s.selection().to_string(), "A1:E5");
        assert_eq!(inputs(&s, &["A3", "A4", "A5"]), ["5", "7", "9"]);
        assert_eq!(inputs(&s, &["B5"]), ["Item 5"]);
        assert_eq!(inputs(&s, &["C3", "C4"]), ["=A3*2", "=A4*2"]);
        assert_eq!(s.value(at("C4")), Some(&CellValue::Number(14.)));
        // D2 was empty in the source, so the pattern is 5, blank.
        assert_eq!(inputs(&s, &["D3", "D4", "D5"]), ["5", "", "5"]);
        assert_eq!(inputs(&s, &["E3", "E4", "E5"]), ["x", "y", "x"]);
        s.undo();
        assert!(!s.is_occupied(at("A3")));
        assert_eq!(s.selection().to_string(), "A1:E2");
    }

    #[test]
    fn dragging_up_and_left_extends_backwards() {
        let mut s = state(&[("C3", "10"), ("C4", "20")]);
        select(&mut s, "C3:C4");
        s.fill_to(s.fill_target(at("C1")));
        assert_eq!(inputs(&s, &["C1", "C2"]), ["-10", "0"]);
        assert_eq!(s.selection().to_string(), "C1:C4");

        let mut s = state(&[("C1", "Mon 3")]);
        select(&mut s, "C1");
        s.fill_to(s.fill_target(at("A1")));
        assert_eq!(inputs(&s, &["A1", "B1"]), ["Mon 1", "Mon 2"]);
    }

    #[test]
    fn typed_dates_fill_as_typed_dates() {
        let mut s = state(&[("A1", "2026-11-07")]);
        select(&mut s, "A1");
        s.fill_to(s.fill_target(at("A3")));
        assert_eq!(inputs(&s, &["A2", "A3"]), ["11/8/2026", "11/9/2026"]);

        // Dates stored as numbers keep their applied format.
        let mut s = state(&[("A1", "46333"), ("A2", "46340")]);
        select(&mut s, "A1:A2");
        s.set_number_format(NumberFormat::new("yyyy-mm-dd"));
        s.fill_to(s.fill_target(at("A3")));
        assert_eq!(inputs(&s, &["A3"]), ["11/21/2026"]);
        assert_eq!(s.display(at("A3")).as_deref(), Some("2026-11-21"));
    }

    #[test]
    fn dragging_back_inside_clears_what_is_left_out() {
        let mut s = state(&[("A1", "1"), ("A2", "2"), ("A3", "3")]);
        select(&mut s, "A1:A3");
        s.select(at("A3"), true); // active cell A1
        s.fill_to(s.fill_target(at("A1")));
        assert_eq!(inputs(&s, &["A1", "A2", "A3"]), ["1", "", ""]);
        assert_eq!(s.selection().to_string(), "A1");
        s.undo();
        assert_eq!(inputs(&s, &["A2", "A3"]), ["2", "3"]);
        // Releasing where it started changes nothing.
        select(&mut s, "A1:A3");
        let revision = s.revision();
        s.fill_to(s.fill_target(at("A3")));
        assert_eq!(s.revision(), revision);
    }

    #[test]
    fn double_click_fills_beside_the_data_and_ctrl_copies() {
        let mut s = state(&[]);
        for row in 0..5 {
            s.set_cell(CellRef::new(row, 0), "x").unwrap();
        }
        s.set_cell(at("B1"), "Mon").unwrap();
        s.select(at("B1"), false);
        let target = s.fill_to_adjacent().unwrap();
        assert_eq!(target, CellRange::new(at("B1"), at("B5")));
        s.fill_to(target);
        assert_eq!(s.input(at("B3")).as_deref(), Some("Wed"));
        assert_eq!(s.input(at("B5")).as_deref(), Some("Fri"));
        s.select(at("D1"), false);
        assert_eq!(s.fill_to_adjacent(), None, "nothing beside D1");
        // Ctrl: copies instead of continuing the series.
        s.set_cell(at("C1"), "1").unwrap();
        s.select(at("C1"), false);
        s.fill_to_as(CellRange::new(at("C1"), at("C3")), FillHow::COPY);
        assert_eq!(s.input(at("C3")).as_deref(), Some("1"));
        s.set_custom_lists(vec![vec!["Low".into(), "High".into()]]);
        s.set_cell(at("E1"), "Low").unwrap();
        s.select(at("E1"), false);
        s.fill_to(CellRange::new(at("E1"), at("E2")));
        assert_eq!(s.input(at("E2")).as_deref(), Some("High"));
    }
}
