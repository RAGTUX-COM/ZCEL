//! Data tables (Data > What-If Analysis > Data Table): a block of results,
//! each the formula beside the block recalculated with a value from the
//! block's top row or left column put into an input cell.
//!
//! The book keeps where each table is and which cells are its inputs; the
//! results themselves are plain cells holding the values the file had,
//! until `data_table_calc.rs` computes them. What is here is what keeps one whole:
//! Excel lets a table's results be changed only all at once, and so do
//! these checks, which the grid's commands ask before they change cells.
//!
//! The rules are Excel's, read off the cases
//! `tools/oracle/windows/make-data-table.ps1` runs:
//!
//! - Cells may be written over all of a table's results, which ends the
//!   table, but not over some of them.
//! - Rows and columns may be inserted before a table or after it, not
//!   between its lines, where "its lines" take in the row above the
//!   results and the column to their left (the values and the formulas).
//!   Deleting lines that hold all the results ends the table; deleting
//!   some of its lines is refused.
//! - Cells that move (a cut, or the cells an insertion or deletion
//!   shifts) take a table along when they hold all of it, the row above
//!   and the column to the left included, and are refused when they hold
//!   part of it or land on another table's results.
//! - An input cell that moves is followed. One that is deleted leaves the
//!   table without it, as Excel's `del1` and `del2` record.

use std::collections::BTreeSet;
use std::fmt;

use super::{Book, Grid};
use crate::lines::{LineEdit, LinesError};
use crate::{CellRange, CellRef, SheetId};

/// A cell a data table puts its values into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DataTableInput {
    /// Where the cell is, or was when it was deleted.
    pub cell: CellRef,
    /// The cell has been deleted: the table shows `#REF!`.
    pub deleted: bool,
}

impl DataTableInput {
    pub const fn at(cell: CellRef) -> Self {
        Self {
            cell,
            deleted: false,
        }
    }
}

/// One data table of a sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DataTable {
    /// The results.
    pub range: CellRange,
    /// The cell the values in the row above the results go into.
    pub row_input: Option<DataTableInput>,
    /// The cell the values in the column left of the results go into.
    pub col_input: Option<DataTableInput>,
}

impl DataTable {
    /// The results with the row above them and the column to their left,
    /// which hold the table's values and formulas: what Excel treats as
    /// the table when lines and cells move.
    pub fn extent(&self) -> CellRange {
        CellRange::new(
            CellRef::new(
                self.range.start.row.saturating_sub(1),
                self.range.start.col.saturating_sub(1),
            ),
            self.range.end,
        )
    }

    fn inputs_mut(&mut self) -> impl Iterator<Item = &mut DataTableInput> {
        self.row_input.iter_mut().chain(self.col_input.iter_mut())
    }
}

/// Why a change to a data table's cells is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataTableError {
    /// The change would reach some of a table's cells and not the rest.
    PartOfDataTable,
}

impl DataTableError {
    /// Excel's words for it.
    pub const fn message(&self) -> &'static str {
        "Can\u{2019}t change part of a data table."
    }
}

impl fmt::Display for DataTableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for DataTableError {}

const PART: DataTableError = DataTableError::PartOfDataTable;

fn holds(outer: &CellRange, inner: &CellRange) -> bool {
    outer.contains(inner.start) && outer.contains(inner.end)
}

fn moved(at: CellRef, block: &CellRange, to: CellRef) -> CellRef {
    CellRef::new(
        to.row + (at.row - block.start.row),
        to.col + (at.col - block.start.col),
    )
}

impl Book {
    /// The data tables on `sheet`.
    pub fn data_tables(&self, sheet: SheetId) -> &[DataTable] {
        self.grid(sheet).map_or(&[], |g| g.data_tables.as_slice())
    }

    /// Replaces the data tables on `sheet`, returning those it had: for
    /// loading a file, and for undoing.
    ///
    /// Tables given to a sheet without any, a file's, keep the results
    /// they show. Where tables are replaced, those that are not as they
    /// were are computed again: undoing a move puts the cells back first,
    /// and the results were worked out with the input cells elsewhere.
    pub fn set_data_tables(&mut self, sheet: SheetId, tables: Vec<DataTable>) -> Vec<DataTable> {
        let changed = match self.data_tables(sheet) {
            [] => Vec::new(),
            _ => self.data_tables_not_yet(sheet, &tables),
        };
        let before = match self.grid_mut(sheet) {
            Some(grid) => std::mem::replace(&mut grid.data_tables, tables),
            None => return Vec::new(),
        };
        if !changed.is_empty() {
            self.recalculate(&changed);
        }
        before
    }

    /// The data table `at` is a result of.
    pub fn data_table_at(&self, sheet: SheetId, at: CellRef) -> Option<&DataTable> {
        self.data_tables(sheet)
            .iter()
            .find(|t| t.range.contains(at))
    }

    /// What writing the cells `written` does to the sheet's data tables:
    /// the tables it ends, all of whose results are written or empty, or
    /// a refusal when it reaches some of a table's results only.
    pub fn data_tables_written(
        &self,
        sheet: SheetId,
        written: &BTreeSet<CellRef>,
    ) -> Result<Vec<DataTable>, DataTableError> {
        let mut ended = Vec::new();
        for table in self.data_tables(sheet) {
            let range = table.range;
            let mut inside = written
                .range(range.start..=range.end)
                .filter(|at| range.contains(**at));
            if inside.next().is_none() {
                continue;
            }
            let whole = (range.start.row..=range.end.row).all(|row| {
                (range.start.col..=range.end.col).all(|col| {
                    let at = CellRef::new(row, col);
                    written.contains(&at) || self.input(sheet, at).is_none_or(|i| i.is_empty())
                })
            });
            if !whole {
                return Err(PART);
            }
            ended.push(*table);
        }
        Ok(ended)
    }

    /// Takes `ended` out of the sheet's data tables.
    pub fn end_data_tables(&mut self, sheet: SheetId, ended: &[DataTable]) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.data_tables.retain(|t| !ended.contains(t));
        }
    }

    /// Whether the cells of `block` on `from` may move to `to` on
    /// `to_sheet`, as a cut and paste moves them: not when they hold part
    /// of a data table, land on another table's results, or would take a
    /// table or an input cell to another sheet (Excel keeps a table and
    /// its inputs on one sheet; what it does then is not modelled).
    pub fn check_data_table_move(
        &self,
        from: SheetId,
        block: CellRange,
        to_sheet: SheetId,
        to: CellRef,
    ) -> Result<(), DataTableError> {
        let mut moving = Vec::new();
        for table in self.data_tables(from) {
            let touches_input = table
                .row_input
                .iter()
                .chain(&table.col_input)
                .any(|i| !i.deleted && block.contains(i.cell));
            if block.intersection(&table.range).is_some() {
                if !holds(&block, &table.extent()) || from != to_sheet {
                    return Err(PART);
                }
                moving.push(*table);
            } else if touches_input && from != to_sheet {
                return Err(PART);
            }
        }
        let landing = CellRange::new(to, moved(block.end, &block, to));
        let lands_on_results = self
            .data_tables(to_sheet)
            .iter()
            .filter(|t| from != to_sheet || !moving.contains(t))
            .any(|t| landing.intersection(&t.range).is_some());
        if lands_on_results {
            return Err(PART);
        }
        Ok(())
    }

    /// Moves the data tables and input cells in `block` to `to`, on one
    /// sheet, after [`Book::check_data_table_move`] allowed it. Returns
    /// whether anything moved.
    pub fn move_data_tables(&mut self, sheet: SheetId, block: CellRange, to: CellRef) -> bool {
        let Some(grid) = self.grid_mut(sheet) else {
            return false;
        };
        let mut changed = false;
        for table in &mut grid.data_tables {
            if holds(&block, &table.range) {
                table.range = CellRange::new(
                    moved(table.range.start, &block, to),
                    moved(table.range.end, &block, to),
                );
                changed = true;
            }
            for input in table.inputs_mut() {
                if !input.deleted && block.contains(input.cell) {
                    input.cell = moved(input.cell, &block, to);
                    changed = true;
                }
            }
        }
        changed
    }

    /// Whether cells may be inserted or deleted with the cells past them
    /// shifting: `deleted` are the cells that go, `block` the cells that
    /// move and `to` where their first cell lands.
    pub fn check_data_table_shift(
        &self,
        sheet: SheetId,
        deleted: Option<CellRange>,
        block: Option<(CellRange, CellRef)>,
    ) -> Result<(), DataTableError> {
        let mut ended = Vec::new();
        if let Some(band) = deleted {
            for table in self.data_tables(sheet) {
                if band.intersection(&table.extent()).is_none() {
                    continue;
                }
                if !holds(&band, &table.range) {
                    return Err(PART);
                }
                ended.push(*table);
            }
        }
        let Some((block, to)) = block else {
            return Ok(());
        };
        let landing = CellRange::new(to, moved(block.end, &block, to));
        for table in self.data_tables(sheet) {
            if ended.contains(table) {
                continue;
            }
            let moves = block.intersection(&table.extent()).is_some();
            if moves && !holds(&block, &table.extent()) {
                return Err(PART);
            }
            if !moves && landing.intersection(&table.range).is_some() {
                return Err(PART);
            }
        }
        Ok(())
    }

    /// Marks the input cells in `band` deleted, as deleting the cells
    /// (not clearing them) leaves them.
    pub fn delete_data_table_inputs(&mut self, sheet: SheetId, band: CellRange) {
        if let Some(grid) = self.grid_mut(sheet) {
            for table in &mut grid.data_tables {
                for input in table.inputs_mut() {
                    if band.contains(input.cell) {
                        input.deleted = true;
                    }
                }
            }
        }
        let without = self.data_tables_without_input(sheet);
        if !without.is_empty() {
            self.recalculate(&without);
        }
    }
}

/// Whether `edit` may be made: not when it inserts lines inside a data
/// table or deletes some of one.
pub(super) fn check_lines(grid: &Grid, edit: &LineEdit) -> Result<(), LinesError> {
    let (start, end) = (edit.start, edit.start + edit.count - 1);
    for table in &grid.data_tables {
        let extent = table.extent();
        let (first, last) = (edit.axis.of(extent.start), edit.axis.of(extent.end));
        let refused = if edit.insert {
            first < start && start <= last
        } else {
            let results = (
                edit.axis.of(table.range.start),
                edit.axis.of(table.range.end),
            );
            let touches = start <= last && first <= end;
            touches && !(start <= results.0 && results.1 <= end)
        };
        if refused {
            return Err(LinesError::DataTable);
        }
    }
    Ok(())
}

/// Moves the sheet's data tables and their input cells for an edit
/// [`check_lines`] allowed.
pub(super) fn shift_lines(grid: &mut Grid, edit: &LineEdit) {
    grid.data_tables.retain_mut(|table| {
        // An allowed edit deletes all the results or none of them.
        let Some(range) = edit.map_range(table.range) else {
            return false;
        };
        if !edit.insert && edit.map_cell(table.range.start).is_none() {
            return false;
        }
        table.range = range;
        for input in table.inputs_mut() {
            if input.deleted {
                continue;
            }
            match edit.map_cell(input.cell) {
                Some(cell) => input.cell = cell,
                None => input.deleted = true,
            }
        }
        true
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Axis;

    const S: SheetId = SheetId(0);

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(at(a), at(b))
    }

    /// Results B5:B8 reading A1 down their column, and results B12:E15
    /// reading A1 along the row and B1 down the column.
    fn book() -> Book {
        let mut book = Book::new();
        let mut edits = Vec::new();
        for row in 4..8 {
            edits.push((S, CellRef::new(row, 1), "1".to_owned()));
        }
        for row in 11..15 {
            for col in 1..5 {
                edits.push((S, CellRef::new(row, col), "2".to_owned()));
            }
        }
        book.apply(&edits);
        book.set_data_tables(
            S,
            vec![
                DataTable {
                    range: range("B5:B8"),
                    row_input: None,
                    col_input: Some(DataTableInput::at(at("A1"))),
                },
                DataTable {
                    range: range("B12:E15"),
                    row_input: Some(DataTableInput::at(at("A1"))),
                    col_input: Some(DataTableInput::at(at("B1"))),
                },
            ],
        );
        book
    }

    fn cells(r: &str) -> BTreeSet<CellRef> {
        let r = range(r);
        (r.start.row..=r.end.row)
            .flat_map(|row| (r.start.col..=r.end.col).map(move |col| CellRef::new(row, col)))
            .collect()
    }

    /// Each table as its results and inputs, `!` after a deleted one.
    fn tables(book: &Book) -> Vec<String> {
        let input = |i: Option<DataTableInput>| {
            i.map_or("-".to_owned(), |i| {
                format!("{}{}", i.cell, if i.deleted { "!" } else { "" })
            })
        };
        book.data_tables(S)
            .iter()
            .map(|t| {
                format!(
                    "{}:{} {} {}",
                    t.range.start,
                    t.range.end,
                    input(t.row_input),
                    input(t.col_input)
                )
            })
            .collect()
    }

    #[test]
    fn results_are_written_over_all_at_once_or_not_at_all() {
        let book = book();
        assert_eq!(
            book.data_table_at(S, at("B6")),
            Some(&book.data_tables(S)[0])
        );
        assert_eq!(book.data_table_at(S, at("A6")), None);
        assert_eq!(book.data_tables_written(S, &cells("B6")), Err(PART));
        assert_eq!(book.data_tables_written(S, &cells("C12:E15")), Err(PART));
        // The values and formulas beside the results are plain cells.
        assert_eq!(book.data_tables_written(S, &cells("A4:A8")), Ok(vec![]));
        let ended = book.data_tables_written(S, &cells("A4:B9")).unwrap();
        assert_eq!(ended, [book.data_tables(S)[0]]);
        let mut book = book;
        book.end_data_tables(S, &ended);
        assert_eq!(tables(&book), ["B12:E15 A1 B1"]);
    }

    #[test]
    fn lines_go_in_and_out_around_a_table_not_through_it() {
        let mut book = book();
        for refused in [
            LineEdit::insert(Axis::Rows, 4, 1),
            LineEdit::insert(Axis::Rows, 7, 1),
            LineEdit::insert(Axis::Cols, 1, 1),
            LineEdit::delete(Axis::Rows, 3, 1),
            LineEdit::delete(Axis::Rows, 5, 1),
            LineEdit::delete(Axis::Cols, 0, 1),
            // All of the first table's results, some of the second's.
            LineEdit::delete(Axis::Cols, 1, 1),
        ] {
            assert_eq!(
                book.edit_lines(S, refused).unwrap_err(),
                LinesError::DataTable,
                "{refused:?}"
            );
        }
        assert_eq!(tables(&book), ["B5:B8 - A1", "B12:E15 A1 B1"]);
        // Before the row above the results, and after the last of them.
        book.edit_lines(S, LineEdit::insert(Axis::Rows, 3, 2))
            .unwrap();
        assert_eq!(tables(&book), ["B7:B10 - A1", "B14:E17 A1 B1"]);
        book.edit_lines(S, LineEdit::insert(Axis::Rows, 10, 1))
            .unwrap();
        assert_eq!(tables(&book), ["B7:B10 - A1", "B15:E18 A1 B1"]);
        book.edit_lines(S, LineEdit::insert(Axis::Rows, 0, 1))
            .unwrap();
        assert_eq!(tables(&book), ["B8:B11 - A2", "B16:E19 A2 B2"]);
        // Every row of the results deleted ends the table; the input
        // cells' row deleted leaves the other without them.
        let ended = book
            .edit_lines(S, LineEdit::delete(Axis::Rows, 7, 4))
            .unwrap();
        assert_eq!(tables(&book), ["B12:E15 A2 B2"]);
        let lost = book
            .edit_lines(S, LineEdit::delete(Axis::Rows, 1, 1))
            .unwrap();
        assert_eq!(tables(&book), ["B11:E14 A2! B2!"]);
        book.undo_lines(lost);
        assert_eq!(tables(&book), ["B12:E15 A2 B2"]);
        book.undo_lines(ended);
        assert_eq!(tables(&book), ["B8:B11 - A2", "B16:E19 A2 B2"]);
    }

    #[test]
    fn moved_cells_take_a_whole_table_and_its_inputs_along() {
        let mut book = book();
        let check = |book: &Book, block: &str, to: &str| {
            book.check_data_table_move(S, range(block), S, at(to))
        };
        // The results without the row above and the column to the left.
        assert_eq!(check(&book, "B5:B8", "J5"), Err(PART));
        assert_eq!(check(&book, "B6:B7", "J6"), Err(PART));
        // Onto another table's results, in part or in whole.
        assert_eq!(check(&book, "G1:G2", "B6"), Err(PART));
        assert_eq!(check(&book, "G1:G4", "B5"), Err(PART));
        assert_eq!(check(&book, "A4:B8", "J4"), Ok(()));
        assert!(book.move_data_tables(S, range("A4:B8"), at("J4")));
        assert_eq!(tables(&book), ["K5:K8 - A1", "B12:E15 A1 B1"]);
        assert_eq!(check(&book, "A1:B1", "K1"), Ok(()));
        assert!(book.move_data_tables(S, range("A1:B1"), at("K1")));
        assert_eq!(tables(&book), ["K5:K8 - K1", "B12:E15 K1 L1"]);
        assert!(!book.move_data_tables(S, range("A1:B1"), at("C1")));
        // To another sheet: neither a table nor an input cell.
        let other = book.add_sheet(Some("Other"), None).unwrap();
        assert_eq!(
            book.check_data_table_move(S, range("A11:E15"), other, at("A1")),
            Err(PART)
        );
        assert_eq!(
            book.check_data_table_move(S, range("K1:K1"), other, at("A1")),
            Err(PART)
        );
        assert_eq!(
            book.check_data_table_move(S, range("G1:G4"), other, at("B5")),
            Ok(())
        );
    }

    #[test]
    fn shifted_cells_move_a_whole_table_or_are_refused() {
        let mut book = book();
        let down = |band: &str| {
            // Cells inserted at `band`: everything below it in its
            // columns moves down by its height.
            let band = range(band);
            let block = CellRange::new(
                band.start,
                CellRef::new(crate::MAX_ROWS - 1 - band.rows(), band.end.col),
            );
            (block, CellRef::new(band.end.row + 1, band.start.col))
        };
        let check = |book: &Book, deleted: Option<&str>, block| {
            book.check_data_table_shift(S, deleted.map(range), block)
        };
        assert_eq!(check(&book, None, Some(down("B6"))), Err(PART));
        assert_eq!(check(&book, None, Some(down("B3"))), Err(PART));
        assert_eq!(check(&book, None, Some(down("A12:E12"))), Err(PART));
        assert_eq!(check(&book, None, Some(down("A10:E10"))), Ok(()));
        // Deleted cells: all of a table's results, or none of its cells.
        assert_eq!(check(&book, Some("A6"), None), Err(PART));
        assert_eq!(check(&book, Some("B12:E14"), None), Err(PART));
        assert_eq!(check(&book, Some("B12:E15"), None), Ok(()));
        // The first table's results deleted, the cells below moving up
        // through part of the second.
        let up = (range("B9:B100"), at("B5"));
        assert_eq!(check(&book, Some("B5:B8"), Some(up)), Err(PART));
        book.delete_data_table_inputs(S, range("A1"));
        assert_eq!(tables(&book), ["B5:B8 - A1!", "B12:E15 A1! B1"]);
    }
}
