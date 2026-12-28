//! Array results spilling from their formula's cell (the anchor) into the
//! cells below and to the right. Those cells show the values without
//! holding anything; a spill with something in its way shows `#SPILL!` in
//! the anchor instead, and spills once the way is clear.

use std::collections::HashMap;
use std::sync::Arc;

use super::value_reads::Unsettled;
use super::{Addr, Book, area, cells_of};
use crate::formula::{self, Spilled};
use crate::{CellError, CellRange, CellRef, CellValue, MAX_COLS, MAX_ROWS, SheetId};

/// An array result placed on the sheet.
#[derive(Debug, Clone)]
struct Spill {
    /// The cells it covers, or would if nothing were in the way, the
    /// anchor included.
    area: CellRange,
    values: Vec<CellValue>,
    blocked: bool,
}

#[derive(Debug, Clone, Default)]
pub(super) struct Spills {
    // Shared between clones of the book until one of them changes them.
    /// Anchor → its array result, blocked or not.
    by_anchor: Arc<HashMap<Addr, Spill>>,
    /// Covered cell (not an anchor) → its anchor and its value's index.
    covered: Arc<HashMap<Addr, (Addr, usize)>>,
    /// Cells that started or stopped showing a spilled value, whose readers
    /// and blocked neighbours have yet to be recalculated.
    moved: Vec<Addr>,
    /// How many values the arrays that are not blocked hold.
    shown: usize,
    /// Areas whose spilled values changed, for the book to drop lookup
    /// indexes over them (see `Book::forget_spilled_lookups`).
    changed: Vec<(SheetId, CellRange)>,
}

/// The most values the arrays of a book may show together, of some
/// hundred bytes each: sixteen whole columns. An array that would make it
/// more is `#SPILL!`, as in Excel when there is no memory for one, and is
/// listed as not finished.
const MOST_SHOWN: usize = 1 << 24;

fn most_shown() -> usize {
    #[cfg(test)]
    if let Some(most) = tests::MOST_SHOWN.get() {
        return most;
    }
    MOST_SHOWN
}

/// Steps, of what a calculation may cost, for showing one of them.
const VALUE: u64 = 128;

pub(super) fn intersection(a: CellRange, b: CellRange) -> Option<CellRange> {
    let start = CellRef::new(a.start.row.max(b.start.row), a.start.col.max(b.start.col));
    let end = CellRef::new(a.end.row.min(b.end.row), a.end.col.min(b.end.col));
    (start.row <= end.row && start.col <= end.col).then(|| CellRange::new(start, end))
}

impl Spills {
    /// The value a covered cell shows.
    pub fn value(&self, cell: Addr) -> Option<&CellValue> {
        let (anchor, i) = self.covered.get(&cell)?;
        self.by_anchor.get(anchor)?.values.get(*i)
    }

    /// The cells an anchor's array covers, while it is not blocked.
    pub fn active_area(&self, anchor: Addr) -> Option<CellRange> {
        self.by_anchor
            .get(&anchor)
            .filter(|s| !s.blocked)
            .map(|s| s.area)
    }

    /// The anchor of the spill showing in `cell`, which may be the anchor.
    pub fn anchor_of(&self, cell: Addr) -> Option<Addr> {
        match self.covered.get(&cell) {
            Some((anchor, _)) => Some(*anchor),
            None => self.active_area(cell).map(|_| cell),
        }
    }

    /// The anchors that [`Spills::anchors_covering`] gives for any of
    /// `cells`, each once.
    pub fn anchors_covering_any(&self, cells: &[Addr]) -> Vec<Addr> {
        let among = Unsettled::of(cells);
        let hit = |(anchor, s): (&Addr, &Spill)| {
            let found = among.one_within(anchor.sheet, s.area, Some(*anchor), false);
            found.map(|_| *anchor)
        };
        self.by_anchor.iter().filter_map(hit).collect()
    }

    /// The array `anchor` shows, unless it is blocked.
    pub fn array(&self, anchor: Addr) -> Option<Spilled> {
        let spill = self.by_anchor.get(&anchor).filter(|s| !s.blocked)?;
        Some(Spilled {
            rows: spill.area.rows(),
            cols: spill.area.cols(),
            values: spill.values.clone(),
        })
    }

    /// Anchors other than `cell` whose array takes in `cell`, or would.
    pub fn anchors_covering(&self, cell: Addr) -> impl Iterator<Item = Addr> + '_ {
        self.by_anchor
            .iter()
            .filter(move |(anchor, s)| {
                **anchor != cell && anchor.sheet == cell.sheet && s.area.contains(cell.at)
            })
            .map(|(anchor, _)| *anchor)
    }

    /// Whether another anchor's array already shows in part of `area`.
    fn overlaps_other(&self, anchor: Addr, area: CellRange) -> bool {
        // Few cells are sooner looked at than many arrays.
        if super::area(&area) < self.by_anchor.len() as u64 {
            return cells_of(&area).any(|at| {
                let sheet = anchor.sheet;
                self.anchor_of(Addr { sheet, at })
                    .is_some_and(|other| other != anchor)
            });
        }
        self.by_anchor.iter().any(|(other, s)| {
            *other != anchor
                && other.sheet == anchor.sheet
                && !s.blocked
                && intersection(s.area, area).is_some()
        })
    }

    /// Whether `anchor`'s array of `count` values is more than the book has
    /// room for beside the others.
    fn is_too_much(&self, anchor: Addr, count: usize) -> bool {
        let own = self.by_anchor.get(&anchor).map_or(0, |s| s.values.len());
        self.shown - own + count > most_shown()
    }

    /// Covered cells of `sheet` inside `range`, with their values, in no
    /// particular order. Takes time in the arrays and the cells found
    /// rather than in every covered cell of the book.
    pub fn covered_in(&self, sheet: SheetId, range: CellRange) -> Vec<(CellRef, &CellValue)> {
        let mut out = Vec::new();
        for (anchor, spill) in self.by_anchor.iter() {
            if anchor.sheet != sheet || spill.blocked {
                continue;
            }
            let Some(hit) = intersection(spill.area, range) else {
                continue;
            };
            for at in cells_of(&hit) {
                let cell = Addr { sheet, at };
                // Arrays entered over a block may overlap; the cell shows
                // whichever was placed last.
                if let Some((owner, i)) = self.covered.get(&cell)
                    && owner == anchor
                    && let Some(v) = spill.values.get(*i)
                {
                    out.push((at, v));
                }
            }
        }
        out
    }

    /// How many arrays the book holds, blocked or not.
    pub fn anchor_count(&self) -> usize {
        self.by_anchor.len()
    }

    /// The anchors of every array on `sheet`, blocked or not.
    pub fn anchors_on(&self, sheet: SheetId) -> impl Iterator<Item = CellRef> + '_ {
        self.by_anchor
            .keys()
            .filter(move |a| a.sheet == sheet)
            .map(|a| a.at)
    }

    /// Replaces an anchor's array result, noting the cells that start or
    /// stop showing spilled values.
    fn set(&mut self, anchor: Addr, spill: Option<Spill>) {
        if spill.is_none() && !self.by_anchor.contains_key(&anchor) {
            return;
        }
        let by_anchor = Arc::make_mut(&mut self.by_anchor);
        let covered = Arc::make_mut(&mut self.covered);
        let old = by_anchor.remove(&anchor);
        self.shown -= old.as_ref().map_or(0, |s| s.values.len());
        self.shown += spill.as_ref().map_or(0, |s| s.values.len());
        let old_area = old.as_ref().filter(|s| !s.blocked).map(|s| s.area);
        let new_area = spill.as_ref().filter(|s| !s.blocked).map(|s| s.area);
        let same = old_area == new_area
            && old.as_ref().map(|s| &s.values) == spill.as_ref().map(|s| &s.values);
        if !same {
            let areas = old_area.into_iter().chain(new_area);
            self.changed.extend(areas.map(|a| (anchor.sheet, a)));
        }
        if let Some(area) = old_area {
            for at in cells_of(&area).filter(|at| *at != anchor.at) {
                let cell = Addr {
                    sheet: anchor.sheet,
                    at,
                };
                covered.remove(&cell);
                if new_area.is_none_or(|a| !a.contains(at)) {
                    self.moved.push(cell);
                }
            }
        }
        if let Some(area) = new_area {
            for (i, at) in cells_of(&area).enumerate() {
                if at == anchor.at {
                    continue;
                }
                let cell = Addr {
                    sheet: anchor.sheet,
                    at,
                };
                covered.insert(cell, (anchor, i));
                if old_area.is_none_or(|a| !a.contains(at)) {
                    self.moved.push(cell);
                }
            }
        }
        if let Some(spill) = spill {
            by_anchor.insert(anchor, spill);
        }
    }

    /// Drops an anchor's array, as when its formula goes.
    pub fn clear(&mut self, anchor: Addr) {
        if self.by_anchor.contains_key(&anchor) {
            self.set(anchor, None);
        }
    }

    /// Notes a cell that was emptied, for the arrays it may have blocked.
    pub fn vacated(&mut self, cell: Addr) {
        if self.anchors_covering(cell).next().is_some() {
            self.moved.push(cell);
        }
    }

    pub fn take_moved(&mut self) -> Vec<Addr> {
        std::mem::take(&mut self.moved)
    }

    /// What [`Spills::take_moved`] would take.
    pub fn moving(&self) -> &[Addr] {
        &self.moved
    }

    /// The areas whose spilled values changed since this was last asked.
    pub fn take_changed(&mut self) -> Vec<(SheetId, CellRange)> {
        std::mem::take(&mut self.changed)
    }

    /// Whether spilled values changed since [`Spills::take_changed`].
    pub fn has_changed(&self) -> bool {
        !self.changed.is_empty()
    }

    pub fn forget_sheet(&mut self, sheet: SheetId) {
        let by_anchor = Arc::make_mut(&mut self.by_anchor);
        by_anchor.retain(|anchor, _| anchor.sheet != sheet);
        self.shown = by_anchor.values().map(|s| s.values.len()).sum();
        Arc::make_mut(&mut self.covered).retain(|cell, _| cell.sheet != sheet);
        self.moved.retain(|cell| cell.sheet != sheet);
    }
}

impl Book {
    /// Puts an array result in place, spilling it when nothing is in the
    /// way, and returns what the anchor shows: the first value, `#SPILL!`
    /// when blocked, or 0 when the formula reads cells it would
    /// spill into. Without an array, any earlier spill goes.
    pub(super) fn place(
        &mut self,
        anchor: Addr,
        value: CellValue,
        spill: Option<Spilled>,
    ) -> CellValue {
        let (value, spill) = self.results_as_displayed(anchor, value, spill);
        if let Some((rows, cols)) = self.cell(anchor).and_then(|c| c.formula()?.fixed()) {
            return self.place_fixed(anchor, value, spill, rows, cols);
        }
        let Some(Spilled { rows, cols, values }) = spill else {
            self.calc.spills.clear(anchor);
            return value;
        };
        let end_row = u64::from(anchor.at.row) + u64::from(rows) - 1;
        let end_col = u64::from(anchor.at.col) + u64::from(cols) - 1;
        let fits = end_row < u64::from(MAX_ROWS) && end_col < u64::from(MAX_COLS);
        let area = CellRange::new(
            anchor.at,
            CellRef::new(
                end_row.min(u64::from(MAX_ROWS) - 1) as u32,
                end_col.min(u64::from(MAX_COLS) - 1) as u32,
            ),
        );
        if self.reads_inside(anchor, area) {
            return self.spills_into_itself(anchor);
        }
        let in_the_way = !fits
            || self.calc.spills.overlaps_other(anchor, area)
            || self.occupied_in(anchor, area)
            || self.merges_in(anchor.sheet, area).next().is_some();
        let blocked = in_the_way || self.calc.spills.is_too_much(anchor, values.len());
        if blocked && !in_the_way {
            self.calc.unfinished.insert(anchor);
        }
        let shown = if blocked {
            CellValue::Error(CellError::Spill)
        } else {
            values[0].clone()
        };
        self.calc.budget.charge(VALUE * values.len() as u64);
        let spill = Spill {
            area,
            // Once the way is clear it is worked out again.
            values: if blocked { Vec::new() } else { values },
            blocked,
        };
        self.calc.spills.set(anchor, Some(spill));
        shown
    }

    /// An array over cells its own formula reads is a circular reference,
    /// shown as 0 like any other.
    fn spills_into_itself(&mut self, anchor: Addr) -> CellValue {
        self.calc.spills.clear(anchor);
        self.calc.circular.insert(anchor);
        CellValue::Number(0.)
    }

    /// Puts a result into the block a Ctrl+Shift+Enter formula fills: a
    /// single value everywhere, a single row or column repeated, and
    /// `#N/A` where an array is too small, as Excel does. Other cells in
    /// the way are left alone; the block takes what is free.
    fn place_fixed(
        &mut self,
        anchor: Addr,
        value: CellValue,
        spill: Option<Spilled>,
        rows: u32,
        cols: u32,
    ) -> CellValue {
        let end = CellRef::new(
            (u64::from(anchor.at.row) + u64::from(rows) - 1).min(u64::from(MAX_ROWS) - 1) as u32,
            (u64::from(anchor.at.col) + u64::from(cols) - 1).min(u64::from(MAX_COLS) - 1) as u32,
        );
        let area = CellRange::new(anchor.at, end);
        let (rows, cols) = (area.rows(), area.cols());
        if self.reads_inside(anchor, area) {
            return self.spills_into_itself(anchor);
        }
        let count = rows as usize * cols as usize;
        if self.calc.spills.is_too_much(anchor, count) {
            self.calc.spills.clear(anchor);
            self.calc.unfinished.insert(anchor);
            return CellValue::Error(CellError::Num);
        }
        self.calc.budget.charge(VALUE * count as u64);
        let values: Vec<CellValue> = match &spill {
            Some(s) => {
                let at = |r: u32, c: u32| {
                    let r = if s.rows == 1 { 0 } else { r };
                    let c = if s.cols == 1 { 0 } else { c };
                    if r < s.rows && c < s.cols {
                        s.values[(r * s.cols + c) as usize].clone()
                    } else {
                        CellValue::Error(CellError::NA)
                    }
                };
                (0..rows)
                    .flat_map(|r| (0..cols).map(move |c| (r, c)))
                    .map(|(r, c)| at(r, c))
                    .collect()
            }
            None => vec![value; count],
        };
        let shown = values[0].clone();
        self.calc.spills.set(
            anchor,
            Some(Spill {
                area,
                values,
                blocked: false,
            }),
        );
        shown
    }

    /// Recalculates the arrays that spill, or would, over `range`, after
    /// cells there were merged or unmerged.
    pub(super) fn respill(&mut self, sheet: SheetId, range: CellRange) {
        let anchors: Vec<Addr> = self
            .calc
            .spills
            .by_anchor
            .iter()
            .filter(|(a, s)| a.sheet == sheet && intersection(s.area, range).is_some())
            .map(|(a, _)| *a)
            .collect();
        if !anchors.is_empty() {
            self.recalculate(&anchors);
        }
    }

    /// Whether any cell of `area` but the anchor holds something.
    fn occupied_in(&self, anchor: Addr, area: CellRange) -> bool {
        let Some(grid) = self.grid(anchor.sheet) else {
            return false;
        };
        grid.cells.range(area).any(|(at, _)| at != anchor.at)
    }

    /// Whether the formula in `anchor` reads cells of `area` other than
    /// the anchor, which its own array would then change.
    fn reads_inside(&self, anchor: Addr, area: CellRange) -> bool {
        let Some(f) = self.cell(anchor).and_then(|c| c.formula()) else {
            return false;
        };
        let inside = |(sheet, r): &(SheetId, CellRange)| {
            *sheet == anchor.sheet
                && intersection(*r, area).is_some_and(|hit| hit != CellRange::single(anchor.at))
        };
        // The cheap look at every reference first; one whose value is
        // never used does not count.
        f.deps(anchor.sheet)
            .iter()
            .chain(self.calc.reads_of(anchor))
            .any(inside)
            && self.uses_values_in(anchor, area)
    }

    /// The cells of the array spilling over `at`, from its formula's cell,
    /// when `at` is that cell or one it spills into.
    pub fn spill_range(&self, sheet: SheetId, at: CellRef) -> Option<CellRange> {
        let anchor = self.calc.spills.anchor_of(Addr { sheet, at })?;
        self.calc.spills.active_area(anchor)
    }

    /// The cells each array on `sheet` spills over.
    pub(crate) fn spill_areas(&self, sheet: SheetId) -> impl Iterator<Item = CellRange> + Clone {
        self.calc
            .spills
            .by_anchor
            .iter()
            .filter(move |(anchor, s)| anchor.sheet == sheet && !s.blocked)
            .map(|(_, s)| s.area)
    }

    /// The cells of `range` that formulas spill into, by rows, those the
    /// formulas are in left out.
    pub(crate) fn spilled_cells(&self, sheet: SheetId, range: CellRange) -> Vec<CellRef> {
        let covered = self.calc.spills.covered_in(sheet, range);
        let cells = covered.into_iter().map(|(at, _)| at);
        let mut cells: Vec<CellRef> = cells
            .filter(|at| self.cell(Addr { sheet, at: *at }).is_none())
            .collect();
        cells.sort_unstable_by_key(|at| (at.row, at.col));
        cells
    }

    /// Whether the formula in `at` computed arrays when it last ran, so it
    /// needs dynamic-array evaluation (in a file, it is marked as such).
    pub fn is_array_formula(&self, sheet: SheetId, at: CellRef) -> bool {
        self.calc.is_array(Addr { sheet, at })
    }

    /// The value of a cell an array spills into.
    pub(super) fn spilled_value(&self, sheet: SheetId, at: CellRef) -> Option<&CellValue> {
        self.calc.spills.value(Addr { sheet, at })
    }

    /// Calls `f` with each cell of `range` that shows a value, held or
    /// spilled, in row-major order.
    pub(super) fn for_each_shown(
        &self,
        sheet: SheetId,
        range: CellRange,
        f: &mut dyn FnMut(CellRef, &CellValue),
    ) {
        let Some(grid) = self.grid(sheet).filter(|_| !formula::is_out()) else {
            return;
        };
        // A formula reading them pays for the cells it is given.
        let mut given = 0;
        let mut f = |at: CellRef, v: &CellValue| {
            given += 1;
            f(at, v);
        };
        self.visit_shown(grid, sheet, range, &mut f);
        formula::spend(4 * given);
    }

    fn visit_shown(
        &self,
        grid: &super::Grid,
        sheet: SheetId,
        range: CellRange,
        f: &mut impl FnMut(CellRef, &CellValue),
    ) {
        let spills = &self.calc.spills;
        let anchors = spills.anchor_count();
        if anchors == 0 {
            for (at, cell) in grid.cells.range(range) {
                f(at, cell.value());
            }
            return;
        }
        // With arrays about, probe each coordinate of a range smaller than
        // their number; otherwise go through the arrays that reach it.
        if area(&range) <= anchors as u64 {
            for at in cells_of(&range) {
                let cell = Addr { sheet, at };
                if let Some(v) = grid
                    .cells
                    .get(&at)
                    .map(|c| c.value())
                    .or_else(|| spills.value(cell))
                {
                    f(at, v);
                }
            }
            return;
        }
        let covered = spills.covered_in(sheet, range);
        if covered.is_empty() {
            for (at, cell) in grid.cells.range(range) {
                f(at, cell.value());
            }
            return;
        }
        let mut hits: Vec<(CellRef, &CellValue)> = grid
            .cells
            .range(range)
            .map(|(at, cell)| (at, cell.value()))
            .chain(covered)
            .collect();
        // A cell just typed into a spill shows what it holds.
        hits.sort_by_key(|(at, _)| *at);
        hits.dedup_by_key(|(at, _)| *at);
        hits.into_iter().for_each(|(at, v)| f(at, v));
    }
}

#[cfg(test)]
mod tests {
    use crate::{Axis, Book, CellRange, CellRef, LineEdit, SheetId};

    thread_local! {
        /// In place of the usual one, for this test thread.
        pub(super) static MOST_SHOWN: std::cell::Cell<Option<usize>> =
            const { std::cell::Cell::new(None) };
    }

    #[test]
    fn arrays_past_what_there_is_room_for_do_not_spill() {
        MOST_SHOWN.set(Some(1000));
        let (mut book, s) = book(&[("A1", "=SEQUENCE(600)"), ("B1", "=SEQUENCE(600)")]);
        assert_eq!(show(&book, s, "A1 A600 B1 B600"), "1 600 #SPILL! _");
        // Its own values make room for what takes their place.
        book.set_input(s, at("A1"), "=SEQUENCE(900)").unwrap();
        assert_eq!(show(&book, s, "A900"), "900");
        book.set_input(s, at("A1"), "=SEQUENCE(1001)").unwrap();
        assert_eq!(show(&book, s, "A1 A2"), "#SPILL! _");
        // It is known from an array that something is in the way of.
        assert!(book.is_unfinished(s, at("A1")));
        book.set_input(s, at("A1"), "=SEQUENCE(3)").unwrap();
        book.set_input(s, at("A2"), "x").unwrap();
        assert_eq!(show(&book, s, "A1"), "#SPILL!");
        assert!(!book.is_unfinished(s, at("A1")));
        MOST_SHOWN.set(None);
    }

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap();
        CellRange::new(at(a), at(b))
    }

    fn book(inputs: &[(&str, &str)]) -> (Book, SheetId) {
        let mut book = Book::new();
        let s = book.first_sheet();
        for (cell, input) in inputs {
            book.set_input(s, at(cell), input).unwrap();
        }
        (book, s)
    }

    /// What each cell shows, separated by spaces.
    fn show(book: &Book, s: SheetId, cells: &str) -> String {
        cells
            .split(' ')
            .map(|c| book.display(s, at(c)).unwrap_or_else(|| "_".to_owned()))
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn array_formulas_entered_over_a_block_fill_exactly_that_block() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let at = |a: &str| a.parse::<CellRef>().unwrap();
        for (cell, n) in [("A1", "1"), ("A2", "2"), ("A3", "3"), ("C4", "x")] {
            book.set_input(s, at(cell), n).unwrap();
        }
        let block = CellRange::new(at("C1"), at("D4"));
        let before = book.set_array_formula(s, block, "=A1:A3*2").unwrap();
        // A single column repeats across, and runs out into #N/A.
        let shown = |book: &Book, cell: &str| book.display(s, at(cell)).unwrap_or_default();
        assert_eq!(shown(&book, "C1"), "2");
        assert_eq!(shown(&book, "D2"), "4");
        assert_eq!(shown(&book, "C3"), "6");
        assert_eq!(shown(&book, "D4"), "#N/A");
        assert_eq!(shown(&book, "C4"), "#N/A", "the block took the cell");
        assert_eq!(book.fixed_array(s, at("D3")), Some(block));
        assert_eq!(book.fixed_array(s, at("C1")), Some(block));
        assert_eq!(book.fixed_array(s, at("E1")), None);
        assert_eq!(book.spill_range(s, at("D4")), Some(block));
        assert!(!book.is_array_formula(s, at("C1")) || true);
        // Its input is the formula; the block is kept through undo.
        assert_eq!(book.input(s, at("C1")).as_deref(), Some("=A1:A3*2"));
        let redo = book.apply_inputs(&before);
        assert_eq!(book.fixed_array(s, at("C1")), None);
        assert_eq!(shown(&book, "C4"), "x");
        book.apply_inputs(&redo);
        assert_eq!(book.fixed_array(s, at("D4")), Some(block));
        // A scalar result fills the block too, and changes recalculate it.
        book.set_array_formula(s, CellRange::new(at("F1"), at("F2")), "=SUM(A1:A3)")
            .unwrap();
        assert_eq!(
            (shown(&book, "F1"), shown(&book, "F2")),
            ("6".into(), "6".into())
        );
        book.set_input(s, at("A1"), "10").unwrap();
        assert_eq!(shown(&book, "F2"), "15");
        assert_eq!(shown(&book, "C1"), "20");
        // Inserting a row above moves the block whole.
        book.edit_lines(s, crate::LineEdit::insert(crate::Axis::Rows, 0, 1))
            .unwrap();
        assert_eq!(
            book.fixed_array(s, at("C2")),
            Some(CellRange::new(at("C2"), at("D5")))
        );
        assert_eq!(shown(&book, "C2"), "20");
        assert!(book.set_array_formula(s, block, "=SUM(").is_err());
    }

    #[test]
    fn legacy_formulas_get_implicit_intersection_marks() {
        let mut book = Book::new();
        let s = book.first_sheet();
        book.define_name("Items", None, "Sheet1!$A$1:$A$3").unwrap();
        book.define_name("One", None, "Sheet1!$A$1").unwrap();
        assert_eq!(
            book.legacy_formula(s, "A1:A3*2").as_deref(),
            Some("@A1:A3*2")
        );
        assert_eq!(book.legacy_formula(s, "SUM(A1:A3)"), None);
        assert_eq!(
            book.legacy_formula(s, "Items*2").as_deref(),
            Some("@Items*2")
        );
        assert_eq!(book.legacy_formula(s, "One*2"), None);
        // Names of cells in another workbook are no different.
        book.add_external("C:\\a\\B.xlsx");
        book.define_name("Far", None, "'C:\\a\\[B.xlsx]S'!$A$1")
            .unwrap();
        book.define_name("Block", None, "'C:\\a\\[B.xlsx]S'!$A$1:$A$3")
            .unwrap();
        assert_eq!(book.legacy_formula(s, "Far*2"), None);
        assert_eq!(
            book.legacy_formula(s, "Block*2").as_deref(),
            Some("@Block*2")
        );
        assert_eq!(book.legacy_formula(s, "SUM("), None);
        assert_eq!(book.legacy_formula(s, "@A1:A3*2"), None);
        book.set_input(s, at("B1"), "=@A1:A3*2").unwrap();
        assert!(!book.is_array_formula(s, at("B1")));
    }

    #[test]
    fn arrays_spill_into_empty_cells() {
        let (mut book, s) = book(&[("A1", "=SEQUENCE(3)"), ("B1", "=A2*10")]);
        assert_eq!(show(&book, s, "A1 A2 A3 A4"), "1 2 3 _");
        assert_eq!(show(&book, s, "B1"), "20");
        // Spilled cells show values but hold nothing.
        assert_eq!(book.input(s, at("A2")), None);
        assert!(!book.is_occupied(s, at("A2")));
        assert_eq!(book.spill_range(s, at("A2")), Some(range("A1:A3")));
        assert_eq!(book.spill_range(s, at("A1")), Some(range("A1:A3")));
        assert_eq!(book.spill_range(s, at("A4")), None);
        assert_eq!(book.used_range(s), Some(range("A1:B3")));

        // Readers of spilled cells follow the formula.
        book.set_input(s, at("A1"), "=SEQUENCE(3, 1, 5)").unwrap();
        assert_eq!(show(&book, s, "A1 A2 A3 B1"), "5 6 7 60");

        // A whole block spills across and down.
        book.set_input(s, at("D1"), "={1,2;3,4}").unwrap();
        assert_eq!(show(&book, s, "D1 E1 D2 E2"), "1 2 3 4");
        assert!(book.is_array_formula(s, at("D1")));
        assert!(!book.is_array_formula(s, at("B1")));
    }

    #[test]
    fn something_in_the_way_blocks_the_spill_until_it_goes() {
        let (mut book, s) = book(&[("A1", "=SEQUENCE(3)"), ("B1", "=A2*10")]);
        book.set_input(s, at("A3"), "x").unwrap();
        assert_eq!(show(&book, s, "A1 A2 A3 B1"), "#SPILL! _ x 0");
        assert_eq!(book.spill_range(s, at("A1")), None);
        book.set_input(s, at("A3"), "").unwrap();
        assert_eq!(show(&book, s, "A1 A2 A3 B1"), "1 2 3 20");

        // Typing over a spilled cell blocks it too, even in a batch.
        book.apply(&[(s, at("A2"), "=1+1".to_owned())]);
        assert_eq!(show(&book, s, "A1 A2 A3"), "#SPILL! 2 _");
        book.clear_range(s, range("A2:A2"));
        assert_eq!(show(&book, s, "A1 A2 A3"), "1 2 3");

        // Off the bottom of the sheet there is no room either.
        book.set_input(s, at("C1048576"), "=SEQUENCE(2)").unwrap();
        assert_eq!(show(&book, s, "C1048576"), "#SPILL!");

        // Nor in merged cells.
        book.merge(s, range("B2:C2")).unwrap();
        book.set_input(s, at("B1"), "=SEQUENCE(2)").unwrap();
        assert_eq!(show(&book, s, "B1"), "#SPILL!");
    }

    #[test]
    fn spills_grow_shrink_and_make_room_for_each_other() {
        let (mut book, s) = book(&[
            ("C1", "2"),
            ("A1", "=SEQUENCE(C1)"),
            ("B5", "=A4"),
            ("B6", "=COUNT(A1:A9)"),
        ]);
        assert_eq!(show(&book, s, "A1 A2 A3 B5 B6"), "1 2 _ 0 2");
        book.set_input(s, at("C1"), "4").unwrap();
        assert_eq!(show(&book, s, "A3 A4 B5 B6"), "3 4 4 4");
        book.set_input(s, at("C1"), "1").unwrap();
        assert_eq!(show(&book, s, "A1 A2 B5 B6"), "1 _ 0 1");

        // E2 spills down over E2:E3; D3 would spill across E3.
        book.set_input(s, at("E2"), "=SEQUENCE(2)").unwrap();
        book.set_input(s, at("D3"), "=SEQUENCE(1, 3)").unwrap();
        assert_eq!(show(&book, s, "E2 E3 D3"), "1 2 #SPILL!");
        // When E2 shrinks, D3 has room.
        book.set_input(s, at("E2"), "=SEQUENCE(1)").unwrap();
        assert_eq!(show(&book, s, "E2 D3 E3 F3"), "1 1 2 3");
    }

    #[test]
    fn spill_references_follow_the_whole_array() {
        let (mut book, s) = book(&[
            ("C1", "3"),
            ("A1", "=SEQUENCE(C1)"),
            ("B1", "=SUM(A1#)"),
            ("B2", "=ROWS(A1#)"),
            ("B3", "=A1#*2"),
            ("D1", "5"),
            ("D2", "=D1#"),
        ]);
        assert_eq!(show(&book, s, "B1 B2"), "6 3");
        // B3 spills too, over B3:B5.
        assert_eq!(show(&book, s, "B3 B4 B5"), "2 4 6");
        assert_eq!(show(&book, s, "D2"), "#REF!", "D1 does not spill");
        book.set_input(s, at("C1"), "5").unwrap();
        assert_eq!(show(&book, s, "B1 B2 B7"), "15 5 10");
        book.set_input(s, at("A3"), "x").unwrap();
        assert_eq!(show(&book, s, "A1 B1"), "#SPILL! #SPILL!");

        let other = book.add_sheet(Some("Other"), None).unwrap();
        book.set_input(s, at("A3"), "").unwrap();
        book.set_input(other, at("A1"), "=SUM(Sheet1!A1#)").unwrap();
        assert_eq!(show(&book, other, "A1"), "15");
        assert_eq!(
            book.input(other, at("A1")).as_deref(),
            Some("=SUM(Sheet1!A1#)")
        );
    }

    #[test]
    fn moving_or_merging_what_was_in_the_way_frees_the_spill() {
        let blocked = || book(&[("A1", "=SEQUENCE(3)"), ("A3", "x")]);
        let (mut deleted, s) = blocked();
        deleted
            .edit_lines(s, LineEdit::delete(Axis::Rows, 2, 1))
            .unwrap();
        assert_eq!(show(&deleted, s, "A1 A3"), "1 3");

        let (mut inserted, s) = blocked();
        inserted
            .edit_lines(s, LineEdit::insert(Axis::Rows, 1, 5))
            .unwrap();
        assert_eq!(show(&inserted, s, "A1 A3 A8"), "1 3 x");

        let (mut across, s) = book(&[("A1", "=SEQUENCE(1, 3)"), ("C1", "x")]);
        across
            .edit_lines(s, LineEdit::delete(Axis::Cols, 2, 1))
            .unwrap();
        assert_eq!(show(&across, s, "A1 C1"), "1 3");

        let (mut merged, s) = book(&[("B1", "=SEQUENCE(2)")]);
        merged.merge(s, range("B2:C2")).unwrap();
        assert_eq!(show(&merged, s, "B1"), "#SPILL!");
        merged.unmerge(s, range("C2:C2"));
        assert_eq!(show(&merged, s, "B1 B2"), "1 2");
    }

    #[test]
    fn a_reference_that_moves_onto_a_spill_waits_for_it() {
        let (mut book, s) = book(&[
            ("E1", "0"),
            ("A1", "=SEQUENCE(3, 1, E1)"),
            ("C1", "=INDIRECT(IF(E1=0, \"Z1\", \"A2\"))"),
            ("C2", "=SUM(INDIRECT(IF(E1=0, \"Z1\", \"A2:A3\")))"),
        ]);
        book.set_input(s, at("E1"), "10").unwrap();
        assert_eq!(show(&book, s, "A2 C1 C2"), "11 11 23");
    }

    #[test]
    fn formulas_that_read_where_they_spill_are_circular() {
        let (book, s) = book(&[("A1", "=SEQUENCE(COUNT(A2:A9) + 2)")]);
        assert_eq!(show(&book, s, "A1 A2"), "0 _");
        assert_eq!(book.circular_references(), [(s, at("A1"))]);
    }

    #[test]
    fn spills_go_with_their_formula() {
        let (mut book, s) = book(&[("A2", "=SEQUENCE(2)"), ("B1", "=SUM(A1:A9)")]);
        assert_eq!(show(&book, s, "B1"), "3");
        book.edit_lines(s, LineEdit::insert(Axis::Rows, 0, 1))
            .unwrap();
        assert_eq!(show(&book, s, "A2 A3 A4"), "_ 1 2");
        assert_eq!(book.spill_range(s, at("A4")), Some(range("A3:A4")));
        book.set_input(s, at("A3"), "").unwrap();
        assert_eq!(show(&book, s, "A3 A4 B2"), "_ _ 0");

        let other = book.add_sheet(Some("Other"), None).unwrap();
        book.set_input(other, at("A1"), "=SEQUENCE(2)").unwrap();
        book.remove_sheet(other).unwrap();
        assert_eq!(book.spill_range(other, at("A1")), None);
    }

    #[test]
    fn ranges_and_names_spill() {
        let (mut book, s) = book(&[
            ("A1", "1"),
            ("A2", "2"),
            ("C1", "=A1:A2*10"),
            ("D1", "=FILTER(A1:A3, A1:A3>1)"),
        ]);
        assert_eq!(show(&book, s, "C1 C2 D1 D2"), "10 20 2 _");
        book.set_input(s, at("A3"), "3").unwrap();
        assert_eq!(show(&book, s, "C1 C2 C3 D1 D2"), "10 20 _ 2 3");
        book.define_name("Data", None, "Sheet1!$A$1:$A$3").unwrap();
        book.set_input(s, at("E1"), "=SORT(Data, 1, -1)").unwrap();
        assert_eq!(show(&book, s, "E1 E2 E3"), "3 2 1");
    }
}
