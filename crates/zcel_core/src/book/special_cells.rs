//! Go To Special: the cells of a kind, among those selected or on the
//! whole sheet when one cell is.

use super::Book;
use crate::{Axis, CellRange, CellRef, CellValue, MAX_COLS, MAX_ROWS, SheetId};

/// Which values count for Constants and Formulas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpecialValues {
    pub numbers: bool,
    pub text: bool,
    pub logicals: bool,
    pub errors: bool,
}

impl SpecialValues {
    pub const ALL: Self = Self {
        numbers: true,
        text: true,
        logicals: true,
        errors: true,
    };

    fn holds(self, value: &CellValue) -> bool {
        match value {
            CellValue::Number(_) => self.numbers,
            CellValue::Text(_) => self.text,
            CellValue::Bool(_) => self.logicals,
            // Excel finds pictures among the errors.
            CellValue::Error(_) | CellValue::Picture(_) => self.errors,
        }
    }
}

/// What Go To Special looks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpecialCells {
    /// Cells with a note or a comment.
    Notes,
    Constants(SpecialValues),
    Formulas(SpecialValues),
    Blanks,
    /// The block of data around the active cell.
    CurrentRegion,
    /// The block of the array formula the active cell is in.
    CurrentArray,
    /// Cells that differ from the one of their row in the active cell's
    /// column.
    RowDifferences,
    /// Cells that differ from the one of their column in the active
    /// cell's row.
    ColumnDifferences,
    LastCell,
    VisibleOnly,
    /// Cells under conditional formatting; with `same`, under a rule the
    /// active cell is under.
    Conditional {
        same: bool,
    },
    /// Cells with data validation; with `same`, with the active cell's.
    Validation {
        same: bool,
    },
}

impl Book {
    /// The cells of the kind `what`, as rectangles that do not overlap,
    /// in the order of their top left corners. Empty when there are none.
    pub fn special_cells(
        &self,
        sheet: SheetId,
        selection: CellRange,
        active: CellRef,
        what: SpecialCells,
    ) -> Vec<CellRange> {
        self.special_cells_among(sheet, &[selection], active, what)
    }

    /// [`Book::special_cells`] among several areas selected: a single cell
    /// among them stands for itself alone, not for the sheet.
    pub fn special_cells_among(
        &self,
        sheet: SheetId,
        selected: &[CellRange],
        active: CellRef,
        what: SpecialCells,
    ) -> Vec<CellRange> {
        if let [selection] = selected {
            let one = selection.is_single()
                || self
                    .merges_in(sheet, *selection)
                    .next()
                    .is_some_and(|m| m == *selection);
            return self.special_cells_of(sheet, *selection, one, active, what);
        }
        let mut found = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for area in selected {
            for cells in self.special_cells_of(sheet, *area, false, active, what) {
                if seen.insert((cells.start, cells.end)) {
                    found.push(cells);
                }
            }
        }
        found
    }

    /// The cells found in `selection`, which when it is `one` cell stands
    /// for the sheet.
    fn special_cells_of(
        &self,
        sheet: SheetId,
        selection: CellRange,
        one: bool,
        active: CellRef,
        what: SpecialCells,
    ) -> Vec<CellRange> {
        let whole = CellRange::new(CellRef::new(0, 0), CellRef::new(MAX_ROWS - 1, MAX_COLS - 1));
        // One cell stands for the sheet, but not for the differences,
        // which need others to compare.
        let within = if one { whole } else { selection };
        let filled = within.intersection(&self.used_with_notes(sheet));
        let matching = |keep: &dyn Fn(CellRef) -> bool| {
            let Some(area) = filled else {
                return Vec::new();
            };
            areas(cells_of(area).filter(|at| keep(*at)))
        };
        match what {
            SpecialCells::Notes => {
                let notes = self.notes(sheet).into_iter().flatten();
                areas(notes.map(|(at, _)| *at).filter(|at| within.contains(*at)))
            }
            SpecialCells::Constants(values) => areas(self.filled(sheet, filled, false, values)),
            SpecialCells::Formulas(values) => areas(self.filled(sheet, filled, true, values)),
            SpecialCells::Blanks => {
                matching(&|at| !self.is_occupied(sheet, at) && self.get(sheet, at).is_none())
            }
            SpecialCells::CurrentRegion => vec![self.current_region(sheet, active)],
            SpecialCells::CurrentArray => self
                .fixed_array(sheet, active)
                .or_else(|| self.spill_areas(sheet).find(|area| area.contains(active)))
                .into_iter()
                .collect(),
            SpecialCells::RowDifferences if one => Vec::new(),
            SpecialCells::RowDifferences => matching(&|at| {
                at.col != active.col && self.differs(sheet, at, CellRef::new(at.row, active.col))
            }),
            SpecialCells::ColumnDifferences if one => Vec::new(),
            SpecialCells::ColumnDifferences => matching(&|at| {
                at.row != active.row && self.differs(sheet, at, CellRef::new(active.row, at.col))
            }),
            SpecialCells::LastCell => vec![CellRange::single(self.used_with_notes(sheet).end)],
            SpecialCells::VisibleOnly => self.visible_areas(sheet, within),
            SpecialCells::Conditional { same } => {
                let rules = self.conditional_rules(sheet).iter();
                let under = |ranges: &[CellRange]| ranges.iter().any(|r| r.contains(active));
                disjoint(
                    rules
                        .filter(|r| !same || under(&r.ranges))
                        .flat_map(|r| r.ranges.iter().copied())
                        .filter_map(|r| r.intersection(&within)),
                )
            }
            SpecialCells::Validation { same } => {
                let here = self.validation_at(sheet, active);
                disjoint(
                    self.validations(sheet)
                        .iter()
                        .filter(|r| !same || here.is_some_and(|h| h.validation() == r.validation()))
                        .flat_map(|r| r.ranges().iter().copied())
                        .filter_map(|r| r.intersection(&within)),
                )
            }
        }
    }

    /// The block from A1 to the last row and column that hold something,
    /// a note included.
    fn used_with_notes(&self, sheet: SheetId) -> CellRange {
        let first = CellRef::new(0, 0);
        let end = self.used_range(sheet).map_or(first, |r| r.end);
        let notes = self.notes(sheet).into_iter().flatten();
        let end = notes.fold(end, |end, (at, _)| {
            CellRef::new(end.row.max(at.row), end.col.max(at.col))
        });
        CellRange::new(first, end)
    }

    /// The cells of `area` with constants, or with formulas, that show one
    /// of `values`. Every cell of an array formula's block has the
    /// formula; those a dynamic one spills into have neither.
    fn filled(
        &self,
        sheet: SheetId,
        area: Option<CellRange>,
        formulas: bool,
        values: SpecialValues,
    ) -> Vec<CellRef> {
        let Some(area) = area else {
            return Vec::new();
        };
        let cells = self.grid(sheet).into_iter();
        let mut found: Vec<CellRef> = cells
            .flat_map(|g| g.cells.range(area))
            .filter(|(_, cell)| cell.input().starts_with('=') == formulas)
            .map(|(at, _)| at)
            .collect();
        if formulas {
            for block in self.fixed_arrays_in(sheet, area) {
                found.extend(block.intersection(&area).into_iter().flat_map(cells_of));
            }
            found.sort_unstable_by_key(|at| (at.row, at.col));
            found.dedup();
        }
        found.retain(|at| self.get(sheet, *at).is_some_and(|v| values.holds(v)));
        found
    }

    /// Whether two cells of a row or column hold different things: their
    /// values, or their formulas as each reads from its own place.
    fn differs(&self, sheet: SheetId, a: CellRef, b: CellRef) -> bool {
        let formula = |at: CellRef| {
            let input = self.input(sheet, at)?;
            input.strip_prefix('=').map(str::to_owned)
        };
        match (formula(a), formula(b)) {
            (Some(of_a), Some(of_b)) => {
                let moved = crate::formula::shift_references(
                    &of_b,
                    i64::from(a.row) - i64::from(b.row),
                    i64::from(a.col) - i64::from(b.col),
                );
                crate::formula::canonical(&of_a) != crate::formula::canonical(&moved)
            }
            (None, None) => match (self.get(sheet, a), self.get(sheet, b)) {
                (Some(CellValue::Text(x)), Some(CellValue::Text(y))) => {
                    x.to_lowercase() != y.to_lowercase()
                }
                (x, y) => x != y,
            },
            _ => true,
        }
    }

    /// What shows of `within` between its hidden rows and columns.
    fn visible_areas(&self, sheet: SheetId, within: CellRange) -> Vec<CellRange> {
        let runs = |axis: Axis, from: u32, to: u32| {
            let mut runs = Vec::new();
            let mut start = from;
            for line in self.hidden_lines(sheet, axis) {
                if line < from || line > to {
                    continue;
                }
                if line > start {
                    runs.push((start, line - 1));
                }
                start = line + 1;
            }
            if start <= to {
                runs.push((start, to));
            }
            runs
        };
        let cols = runs(Axis::Cols, within.start.col, within.end.col);
        runs(Axis::Rows, within.start.row, within.end.row)
            .into_iter()
            .flat_map(|(r0, r1)| {
                cols.iter().map(move |&(c0, c1)| {
                    CellRange::new(CellRef::new(r0, c0), CellRef::new(r1, c1))
                })
            })
            .collect()
    }
}

/// The cells of `area`, row by row.
fn cells_of(area: CellRange) -> impl Iterator<Item = CellRef> {
    (area.start.row..=area.end.row)
        .flat_map(move |row| (area.start.col..=area.end.col).map(move |col| CellRef::new(row, col)))
}

/// Cells, row by row, gathered into rectangles: runs along the rows, and
/// equal runs of rows one under another.
fn areas(cells: impl IntoIterator<Item = CellRef>) -> Vec<CellRange> {
    let mut runs: Vec<CellRange> = Vec::new();
    for at in cells {
        match runs.last_mut() {
            Some(run) if run.start.row == at.row && run.end.col + 1 == at.col => run.end = at,
            _ => runs.push(CellRange::single(at)),
        }
    }
    let mut out: Vec<CellRange> = Vec::new();
    // The areas that reach the row above the one being placed.
    let mut open: std::collections::HashMap<(u32, u32), usize> = std::collections::HashMap::new();
    for run in runs {
        let key = (run.start.col, run.end.col);
        match open.get(&key) {
            Some(&i) if out[i].end.row + 1 == run.start.row => out[i].end.row = run.end.row,
            _ => {
                open.insert(key, out.len());
                out.push(run);
            }
        }
    }
    out
}

/// `ranges` with what they share counted once, in order.
fn disjoint(ranges: impl IntoIterator<Item = CellRange>) -> Vec<CellRange> {
    let mut out: Vec<CellRange> = Vec::new();
    for range in ranges {
        let mut left = vec![range];
        for taken in &out {
            left = left.into_iter().flat_map(|r| without(r, *taken)).collect();
        }
        out.extend(left);
    }
    out.sort_by_key(|r| (r.start.row, r.start.col));
    out
}

/// What of `range` lies outside `hole`.
fn without(range: CellRange, hole: CellRange) -> Vec<CellRange> {
    let Some(cut) = range.intersection(&hole) else {
        return vec![range];
    };
    let block = |r0, c0, r1, c1| CellRange::new(CellRef::new(r0, c0), CellRef::new(r1, c1));
    let (s, e) = (range.start, range.end);
    let mut out = Vec::new();
    if cut.start.row > s.row {
        out.push(block(s.row, s.col, cut.start.row - 1, e.col));
    }
    if cut.start.col > s.col {
        out.push(block(cut.start.row, s.col, cut.end.row, cut.start.col - 1));
    }
    if cut.end.col < e.col {
        out.push(block(cut.start.row, cut.end.col + 1, cut.end.row, e.col));
    }
    if cut.end.row < e.row {
        out.push(block(cut.end.row + 1, s.col, e.row, e.col));
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::Note;

    /// The sheet Excel was asked about.
    fn book() -> (Book, SheetId) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, input) in [
            ("B2", "Name"),
            ("C2", "Qty"),
            ("D2", "Same"),
            ("E2", "Flag"),
            ("B3", "pear"),
            ("C3", "1"),
            ("D3", "=C3*2"),
            ("E3", "TRUE"),
            ("B4", "Pear"),
            ("C4", "2"),
            ("D4", "=C4*2"),
            ("E4", "=1/0"),
            ("B5", "fig"),
            ("D5", "=C4*2"),
            ("E5", "2"),
            ("B6", "pear"),
            ("C6", "2"),
            ("D6", "4"),
            ("E6", "=\"a\""),
            ("G3", "=SEQUENCE(2,2)"),
        ] {
            book.set_input(sheet, cell.parse().unwrap(), input).unwrap();
        }
        book.set_array_formula(sheet, range("G7:G8"), "=C3:C4*10")
            .unwrap();
        for at in ["B3", "J12"] {
            let note = Some(Note::new("n", None));
            book.set_note(sheet, at.parse().unwrap(), note);
        }
        (book, sheet)
    }

    fn range(text: &str) -> CellRange {
        let (a, b) = text.split_once(':').unwrap_or((text, text));
        CellRange::new(a.parse().unwrap(), b.parse().unwrap())
    }

    /// The cells of areas written as Excel writes them, however cut up.
    fn cells(areas: impl IntoIterator<Item = CellRange>) -> BTreeSet<(u32, u32)> {
        let mut all = BTreeSet::new();
        for at in areas.into_iter().flat_map(cells_of) {
            assert!(all.insert((at.row, at.col)), "{at} twice");
        }
        all
    }

    fn only(numbers: bool, text: bool, logicals: bool, errors: bool) -> SpecialValues {
        SpecialValues {
            numbers,
            text,
            logicals,
            errors,
        }
    }

    #[test]
    fn the_cells_found_are_excels() {
        use SpecialCells::*;
        let (book, sheet) = book();
        let numbers = only(true, false, false, false);
        let text = only(false, true, false, false);
        let logicals = only(false, false, true, false);
        let errors = only(false, false, false, true);
        for (selection, active, what, want) in [
            ("A1", "A1", Notes, "B3,J12"),
            (
                "A1",
                "A1",
                Blanks,
                "B1:E1,G1:H2,I1:J4,F1:F4,C5,F5:G6,H5:J8,A1:A6,A7:F8,A9:J12",
            ),
            ("A1", "A1", LastCell, "J12"),
            ("A1", "A1", Constants(numbers), "C3:C4,E5,C6:D6"),
            ("A1", "A1", Constants(text), "C2:E2,B2:B6"),
            ("A1", "A1", Constants(logicals), "E3"),
            ("A1", "A1", Constants(errors), ""),
            ("A1", "A1", Formulas(numbers), "G3,D3:D5,G7:G8"),
            ("A1", "A1", Formulas(text), "E6"),
            ("A1", "A1", Formulas(logicals), ""),
            ("A1", "A1", Formulas(errors), "E4"),
            (
                "A1",
                "A1",
                Constants(SpecialValues::ALL),
                "D2,E2:E3,C2:C4,B2:B5,E5,B6:D6",
            ),
            (
                "A1",
                "A1",
                Formulas(SpecialValues::ALL),
                "G3,E4,D3:D5,E6,G7:G8",
            ),
            ("C4", "C4", RowDifferences, ""),
            ("C4", "C4", ColumnDifferences, ""),
            ("B2:E6", "C4", Notes, "B3"),
            ("B2:E6", "C4", Blanks, "C5"),
            ("B2:E6", "C4", Formulas(numbers), "D3:D5"),
            ("B2:E6", "C4", RowDifferences, "D2:E6,B2:B6"),
            (
                "B2:E6",
                "C4",
                ColumnDifferences,
                "B2,D2,C2:C3,E2:E3,B5:C5,D5:E6",
            ),
            ("B2:E6", "B3", RowDifferences, "C2:E6"),
            ("B2:E6", "B3", ColumnDifferences, "B2:E2,C4,E4,B5,C5:E6"),
            ("G8", "G8", CurrentArray, "G7:G8"),
            ("C4", "C4", CurrentRegion, "B2:E6"),
        ] {
            let found = book.special_cells(sheet, range(selection), active.parse().unwrap(), what);
            let want = want.split(',').filter(|a| !a.is_empty()).map(range);
            assert_eq!(cells(found), cells(want), "{what:?} in {selection}");
        }
    }

    #[test]
    fn what_shows_lies_between_the_hidden_lines() {
        let (mut book, sheet) = book();
        book.set_row_hidden(sheet, 3, true);
        book.set_col_hidden(sheet, 3, true);
        let shown = |selection: &str| -> Vec<String> {
            let at = range(selection);
            book.special_cells(sheet, at, at.start, SpecialCells::VisibleOnly)
                .iter()
                .map(ToString::to_string)
                .collect()
        };
        assert_eq!(
            shown("A1"),
            ["A1:C3", "E1:XFD3", "A5:C1048576", "E5:XFD1048576"]
        );
        assert_eq!(shown("B2:E6"), ["B2:C3", "E2:E3", "B5:C6", "E5:E6"]);
    }

    #[test]
    fn areas_that_overlap_are_counted_once() {
        let list = disjoint(["C3:D4", "D4:E6", "A1"].map(range));
        assert_eq!(cells(list.clone()).len(), 4 + 5 + 1);
        assert_eq!(list[0], range("A1"));
    }
}
