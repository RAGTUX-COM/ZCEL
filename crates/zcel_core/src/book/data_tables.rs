//! Data tables (Data > What-If Analysis > Data Table): a block of cells
//! showing what formulas would give if one or two input cells held each
//! of a list of values, as Excel's `{=TABLE(row_input, column_input)}`
//! does.
//!
//! A table's result cells sit below a row and beside a column of the
//! sheet. With a column input alone, the row above holds formulas and
//! the column to the left the values to try: a result cell shows what
//! the formula above its column gives when the input cell holds the
//! value left of its row. With a row input alone it is the other way
//! round. With both, the cell in the corner holds the one formula, the
//! row above feeds the row input and the column to the left the column
//! input.
//!
//! Results are worked out by substitution on a copy of the book, which
//! shares its cells with the book until they change: the value goes into
//! the input cell there, what reads it is recalculated, and the formula
//! cell's value is taken. The sheet itself never changes but for the
//! results. Other data tables keep the results they have meanwhile, as
//! Excel's do: a table reading another reads what that one shows.
//!
//! The result cells hold plain values, written by recalculation
//! (`calc.rs`), which treats a table's first result cell as standing for
//! the table: it reads the row above and the column to the left, and
//! whatever reads a result cell reads it.

use std::fmt;

use super::{Addr, Book, Cell, CellInput, Content, cells_of};
use crate::{CellRange, CellRef, CellValue, LineEdit, SheetId, column_name};

/// A data table on a sheet: its result cells and the cells the values
/// tried are put into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DataTable {
    /// The result cells, which show `=TABLE(row_input, col_input)`. The
    /// row above them and the column to their left hold the formulas and
    /// the values to try.
    pub range: CellRange,
    /// The cell that takes each value of the row above the results.
    pub row_input: Option<CellRef>,
    /// The cell that takes each value of the column left of the results.
    pub col_input: Option<CellRef>,
}

/// Why a data table cannot be made, in Excel's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataTableError {
    /// The selection is not at least two rows and two columns, or the
    /// results would have no row above or column to the left.
    Selection,
    /// No input cell was given, or one lies inside the table.
    Input,
    /// The table would cover part of another data table.
    PartOfTable,
    NoSuchSheet,
}

impl fmt::Display for DataTableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Selection => "This selection isn't valid.",
            Self::Input => "Input cell reference is not valid.",
            Self::PartOfTable => "Can't change part of a data table.",
            Self::NoSuchSheet => "That sheet no longer exists",
        })
    }
}

impl std::error::Error for DataTableError {}

/// What [`Book::undo_data_table`] needs to take back a
/// [`Book::make_data_table`] or a [`Book::clear_data_table`].
#[derive(Debug, Clone, PartialEq)]
pub struct DataTableEdit {
    sheet: SheetId,
    /// The sheet's tables before.
    tables: Vec<DataTable>,
    /// What the result cells held before.
    inputs: Vec<(SheetId, CellRef, CellInput)>,
}

impl DataTable {
    /// The table Excel's file attributes describe: `ref`, `dt2D`, `dtr`,
    /// `r1` and `r2` of `<f t="dataTable">`. With one input, `r1` is the
    /// row input when `dtr` is set and the column input otherwise; with
    /// two (`dt2D`), `r1` is the row input and `r2` the column input.
    pub fn from_file(
        range: CellRange,
        two_inputs: bool,
        by_row: bool,
        r1: Option<CellRef>,
        r2: Option<CellRef>,
    ) -> Self {
        let (row_input, col_input) = match (two_inputs, by_row) {
            (true, _) => (r1, r2),
            (false, true) => (r1, None),
            (false, false) => (None, r1),
        };
        Self {
            range,
            row_input,
            col_input,
        }
    }

    /// The attributes a file gives the table: `(dt2D, dtr, r1, r2)`.
    pub fn to_file(&self) -> (bool, bool, Option<CellRef>, Option<CellRef>) {
        match (self.row_input, self.col_input) {
            (Some(row), Some(col)) => (true, true, Some(row), Some(col)),
            (Some(row), None) => (false, true, Some(row), None),
            (None, col) => (false, false, col, None),
        }
    }

    /// What Excel shows as a result cell's formula: `=TABLE(A1,A2)`,
    /// `=TABLE(A1,)` for a row input alone, `=TABLE(,A1)` for a column
    /// input alone.
    pub fn formula_text(&self) -> String {
        let name = |at: Option<CellRef>| {
            at.map_or_else(String::new, |at| {
                format!("{}{}", column_name(at.col), at.row + 1)
            })
        };
        format!("=TABLE({},{})", name(self.row_input), name(self.col_input))
    }

    /// The results with the row above and the column to the left: what
    /// is selected to make the table.
    pub fn outer(&self) -> CellRange {
        CellRange::new(
            CellRef::new(
                self.range.start.row.saturating_sub(1),
                self.range.start.col.saturating_sub(1),
            ),
            self.range.end,
        )
    }

    /// The cell whose value the result cell `at` shows, once the inputs
    /// hold its row's and column's values.
    fn formula_cell(&self, at: CellRef) -> CellRef {
        let (top, left) = (self.range.start.row - 1, self.range.start.col - 1);
        match (self.row_input, self.col_input) {
            (Some(_), Some(_)) => CellRef::new(top, left),
            (Some(_), None) => CellRef::new(at.row, left),
            (None, _) => CellRef::new(top, at.col),
        }
    }

    /// The row above the results and the column to their left: what the
    /// results are worked out from, besides what the formulas read.
    fn frame(&self) -> [CellRange; 2] {
        let outer = self.outer();
        [
            CellRange::new(
                outer.start,
                CellRef::new(outer.start.row, self.range.end.col),
            ),
            CellRange::new(
                outer.start,
                CellRef::new(self.range.end.row, outer.start.col),
            ),
        ]
    }

    /// Whether the table has room for its formulas and values, and its
    /// inputs lie outside it.
    fn is_valid(&self) -> Result<(), DataTableError> {
        if self.range.start.row == 0 || self.range.start.col == 0 {
            return Err(DataTableError::Selection);
        }
        let outer = self.outer();
        let inputs = [self.row_input, self.col_input];
        // Excel takes the corner cell as the input of a table of one
        // variable, where it holds nothing of the table; with two the
        // formula is there.
        let one_variable = inputs.iter().flatten().count() == 1;
        let inside = |at: &CellRef| outer.contains(*at) && !(one_variable && *at == outer.start);
        if inputs.iter().all(Option::is_none) || inputs.iter().flatten().any(inside) {
            return Err(DataTableError::Input);
        }
        Ok(())
    }
}

impl Book {
    /// The data tables of a sheet, in the order they were made.
    pub fn data_tables(&self, sheet: SheetId) -> &[DataTable] {
        self.grid(sheet).map_or(&[], |g| g.data_tables.as_slice())
    }

    /// The data table `at` is a result cell of.
    pub fn data_table_at(&self, sheet: SheetId, at: CellRef) -> Option<DataTable> {
        self.data_tables(sheet)
            .iter()
            .find(|t| t.range.contains(at))
            .copied()
    }

    /// What the formula bar shows for a result cell of a data table,
    /// `=TABLE(A1,A2)`; `None` for any other cell. The cell itself holds
    /// the value, so [`Book::input`] gives that.
    pub fn data_table_formula(&self, sheet: SheetId, at: CellRef) -> Option<String> {
        self.data_table_at(sheet, at).map(|t| t.formula_text())
    }

    /// Whether changing the cells of `range` would change part of a data
    /// table and not all of it, which Excel refuses with "Can't change
    /// part of a data table.": typing in a result cell, clearing some of
    /// them, pasting over them. A range covering every result cell of
    /// each table it touches may be changed; clear such a table with
    /// [`Book::clear_data_table`].
    pub fn changes_part_of_data_table(&self, sheet: SheetId, range: CellRange) -> bool {
        self.data_tables(sheet).iter().any(|t| {
            t.range
                .intersection(&range)
                .is_some_and(|shared| shared != t.range)
        })
    }

    /// Makes a data table the way Data > What-If Analysis > Data Table
    /// does. `selection` is what the user selected: its first row and
    /// first column hold the formulas and the values to try, and the rest
    /// becomes the result cells. `row_input` takes the values of the
    /// first row, `col_input` those of the first column; a table of one
    /// variable has one of them. Whatever the result cells held is
    /// replaced, and a table with the same result cells is replaced.
    ///
    /// Refused as Excel refuses it: a selection of fewer than two rows or
    /// columns, no input cell or one inside the selection (the corner
    /// cell is taken for a table of one variable), and results over part
    /// of another data table.
    pub fn make_data_table(
        &mut self,
        sheet: SheetId,
        selection: CellRange,
        row_input: Option<CellRef>,
        col_input: Option<CellRef>,
    ) -> Result<DataTableEdit, DataTableError> {
        if selection.rows() < 2 || selection.cols() < 2 {
            return Err(DataTableError::Selection);
        }
        let table = DataTable {
            range: CellRange::new(selection.start.offset(1, 1), selection.end),
            row_input,
            col_input,
        };
        let edit = self.data_table_edit(sheet, &[table.range])?;
        self.add_data_table(sheet, table)?;
        Ok(edit)
    }

    /// Adds a data table as a file describes it: its result cells keep
    /// what they hold until the table is next calculated, which is now
    /// unless data tables wait for a request (see
    /// [`Book::set_data_tables_on_request`]). A table over the same result
    /// cells is replaced.
    pub fn add_data_table(
        &mut self,
        sheet: SheetId,
        table: DataTable,
    ) -> Result<(), DataTableError> {
        table.is_valid()?;
        if self.changes_part_of_data_table(sheet, table.range) {
            return Err(DataTableError::PartOfTable);
        }
        let grid = self.grid_mut(sheet).ok_or(DataTableError::NoSuchSheet)?;
        grid.data_tables.retain(|t| t.range != table.range);
        grid.data_tables.push(table);
        self.recalculate(&[Addr {
            sheet,
            at: table.range.start,
        }]);
        Ok(())
    }

    /// Removes the data tables whose result cells all lie in `range`, and
    /// clears those cells, as Delete over a whole table does. Refused
    /// when `range` covers only part of a table.
    pub fn clear_data_table(
        &mut self,
        sheet: SheetId,
        range: CellRange,
    ) -> Result<DataTableEdit, DataTableError> {
        if self.changes_part_of_data_table(sheet, range) {
            return Err(DataTableError::PartOfTable);
        }
        let gone: Vec<CellRange> = self
            .data_tables(sheet)
            .iter()
            .filter(|t| range.intersection(&t.range).is_some())
            .map(|t| t.range)
            .collect();
        let edit = self.data_table_edit(sheet, &gone)?;
        if let Some(grid) = self.grid_mut(sheet) {
            grid.data_tables.retain(|t| !gone.contains(&t.range));
        }
        let cleared: Vec<(SheetId, CellRef, CellInput)> = edit
            .inputs
            .iter()
            .map(|(sheet, at, _)| (*sheet, *at, CellInput::Typed(String::new())))
            .collect();
        self.apply_inputs(&cleared);
        Ok(edit)
    }

    /// Takes back a [`Book::make_data_table`] or
    /// [`Book::clear_data_table`]; returns what takes that back in turn.
    pub fn undo_data_table(&mut self, edit: DataTableEdit) -> DataTableEdit {
        let DataTableEdit {
            sheet,
            tables,
            inputs,
        } = edit;
        let now: Vec<DataTable> = self.data_tables(sheet).to_vec();
        if let Some(grid) = self.grid_mut(sheet) {
            grid.data_tables = tables;
        }
        let mut redo = self.apply_inputs(&inputs);
        // The tables that are back are calculated again.
        let anchors: Vec<Addr> = self
            .data_tables(sheet)
            .iter()
            .map(|t| Addr {
                sheet,
                at: t.range.start,
            })
            .collect();
        self.recalculate(&anchors);
        redo.reverse();
        DataTableEdit {
            sheet,
            tables: now,
            inputs: redo,
        }
    }

    /// The sheet's tables and what the cells of `ranges` hold, to undo a
    /// change to them by.
    fn data_table_edit(
        &self,
        sheet: SheetId,
        ranges: &[CellRange],
    ) -> Result<DataTableEdit, DataTableError> {
        let grid = self.grid(sheet).ok_or(DataTableError::NoSuchSheet)?;
        let inputs = ranges
            .iter()
            .flat_map(cells_of)
            .map(|at| {
                let old = self
                    .cell(Addr { sheet, at })
                    .map_or_else(|| CellInput::Typed(String::new()), Cell::to_input);
                (sheet, at, old)
            })
            .collect();
        Ok(DataTableEdit {
            sheet,
            tables: grid.data_tables.clone(),
            inputs,
        })
    }

    /// Whether data tables are left out of automatic recalculation and
    /// computed only on request ([`Book::calculate_now`] and the like):
    /// Excel's "Automatic except for data tables", `calcMode="autoNoTable"`
    /// in a file.
    pub fn data_tables_on_request(&self) -> bool {
        self.calc.tables_on_request
    }

    /// Sets whether data tables wait for a request (see
    /// [`Book::data_tables_on_request`]). Turning it off computes the
    /// tables that waited, unless calculation is manual.
    pub fn set_data_tables_on_request(&mut self, on_request: bool) {
        self.calc.tables_on_request = on_request;
        if !on_request && self.settings.automatic {
            self.calculate_now();
        }
    }

    // ---- For recalculation -------------------------------------------------

    /// Whether `cell` stands for a data table in recalculation: the first
    /// of its result cells.
    pub(super) fn is_data_table_anchor(&self, cell: Addr) -> bool {
        self.grid(cell.sheet)
            .is_some_and(|g| g.data_tables.iter().any(|t| t.range.start == cell.at))
    }

    /// Adds the tables that are worked out from `cell`, each as its first
    /// result cell: those with `cell` in the row above or the column left
    /// of their results.
    pub(super) fn data_tables_reading(&self, cell: Addr, out: &mut Vec<Addr>) {
        let Some(grid) = self.grid(cell.sheet) else {
            return;
        };
        for table in &grid.data_tables {
            if table.frame().iter().any(|r| r.contains(cell.at)) {
                out.push(Addr {
                    sheet: cell.sheet,
                    at: table.range.start,
                });
            }
        }
    }

    /// The result cells of the table `anchor` stands for, but for the
    /// anchor itself.
    pub(super) fn data_table_cells(&self, anchor: Addr) -> Vec<CellRef> {
        self.data_tables(anchor.sheet)
            .iter()
            .find(|t| t.range.start == anchor.at)
            .map(|t| cells_of(&t.range).filter(|at| *at != anchor.at).collect())
            .unwrap_or_default()
    }

    /// Every data table of the book, as its first result cell.
    pub(super) fn data_table_anchors(&self) -> Vec<Addr> {
        self.sheets
            .iter()
            .flat_map(|s| {
                s.grid.data_tables.iter().map(|t| Addr {
                    sheet: s.id,
                    at: t.range.start,
                })
            })
            .collect()
    }

    /// Works out the table `anchor` stands for and stores its results.
    pub(super) fn compute_data_table(&mut self, anchor: Addr) {
        let Some(table) = self
            .data_tables(anchor.sheet)
            .iter()
            .find(|t| t.range.start == anchor.at)
            .copied()
        else {
            return;
        };
        let sheet = anchor.sheet;
        // The copy the values are tried in: every formula computed as it
        // is asked for, and no data tables, so the others' results stand
        // as they are.
        let mut scratch = self.clone();
        scratch.settings.automatic = true;
        scratch.calc.take_pending();
        for data in &mut scratch.sheets {
            data.grid.data_tables.clear();
        }
        let (top, left) = (table.range.start.row - 1, table.range.start.col - 1);
        let mut results: Vec<(CellRef, CellValue)> = Vec::new();
        // The values are read from the copy as it stands, row by row: one
        // that itself depends on the input cell is read as the last value
        // tried left it, which is what Excel does.
        for row in table.range.start.row..=table.range.end.row {
            if let Some(input) = table.col_input {
                let value = scratch.get(sheet, CellRef::new(row, left)).cloned();
                scratch.try_value(sheet, input, value);
            }
            for col in table.range.start.col..=table.range.end.col {
                let at = CellRef::new(row, col);
                if let Some(input) = table.row_input {
                    let value = scratch.get(sheet, CellRef::new(top, col)).cloned();
                    scratch.try_value(sheet, input, value);
                }
                // An empty formula cell shows 0, as a reference to it does.
                let value = scratch
                    .get(sheet, table.formula_cell(at))
                    .cloned()
                    .unwrap_or(CellValue::Number(0.));
                results.push((at, value));
            }
        }
        for (at, value) in results {
            self.set_data_table_result(Addr { sheet, at }, value);
        }
    }

    /// Puts `value` (`None`: nothing) into a cell of the copy a data
    /// table is worked out in, and recalculates what reads it.
    fn try_value(&mut self, sheet: SheetId, at: CellRef, value: Option<CellValue>) {
        let addr = Addr { sheet, at };
        if self.cell(addr).map(Cell::value) == value.as_ref()
            && self.cell(addr).is_none_or(|c| c.formula().is_none())
        {
            return;
        }
        match value {
            Some(value) => {
                let text = value_as_input(&value);
                self.write(addr, &text, Some((Content::Value(value), None)));
            }
            None => self.remove(addr),
        }
        self.recalculate(&[addr]);
    }

    /// Stores a result of a data table as the cell's value.
    fn set_data_table_result(&mut self, addr: Addr, value: CellValue) {
        let same = match self.cell(addr) {
            Some(Cell {
                content: Content::Value(old),
                ..
            }) => match (old, &value) {
                (CellValue::Number(a), CellValue::Number(b)) => a.to_bits() == b.to_bits(),
                (a, b) => a == b,
            },
            _ => false,
        };
        if same {
            return;
        }
        let text = value_as_input(&value);
        self.write(addr, &text, Some((Content::Value(value), None)));
    }

    /// Moves the sheet's data tables for inserted or deleted lines, as
    /// their cells move. Refused, before anything changes, when the lines
    /// go through a table's result cells and do not take all of them, or
    /// lines are deleted from the row above or the column to the left
    /// without them: Excel's "Can't change part of a data table." A table
    /// whose result cells are all deleted goes; so does one that loses an
    /// input cell, its results staying as the values they are.
    pub(super) fn check_lines_in_data_tables(&self, sheet: SheetId, edit: &LineEdit) -> bool {
        self.data_tables(sheet).iter().all(|t| {
            let (lo, hi) = (edit.axis.of(t.range.start), edit.axis.of(t.range.end));
            if edit.insert {
                // Inserting at the first result line would part the results
                // from the formulas or values before them.
                !(lo..=hi).contains(&edit.start)
            } else {
                let end = edit.start + edit.count - 1;
                let untouched = end + 1 < lo || edit.start > hi;
                let all = edit.start <= lo && end >= hi;
                untouched || all
            }
        })
    }

    /// See [`Book::check_lines_in_data_tables`], which must have passed.
    pub(super) fn edit_lines_in_data_tables(&mut self, sheet: SheetId, edit: &LineEdit) {
        let Some(grid) = self.grid_mut(sheet) else {
            return;
        };
        let moved = |t: &DataTable| -> Option<DataTable> {
            let outer = edit.map_range(t.outer())?;
            let range = edit.map_range(t.range)?;
            // The row above and the column to the left are still there.
            if outer.rows() != range.rows() + 1 || outer.cols() != range.cols() + 1 {
                return None;
            }
            let input = |at: Option<CellRef>| match at {
                Some(at) => edit.map_cell(at).map(Some),
                None => Some(None),
            };
            Some(DataTable {
                range,
                row_input: input(t.row_input)?,
                col_input: input(t.col_input)?,
            })
        };
        grid.data_tables = grid.data_tables.iter().filter_map(moved).collect();
    }
}

/// The text that types `value`, which a cell holding it keeps as its
/// input.
fn value_as_input(value: &CellValue) -> String {
    match value {
        CellValue::Number(n) => n.to_string(),
        CellValue::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
        CellValue::Error(e) => e.to_string(),
        CellValue::Text(t) => match CellValue::parse_input(t) {
            Some(CellValue::Text(_)) if !t.starts_with('\'') => t.clone(),
            _ => format!("'{t}"),
        },
    }
}

#[cfg(test)]
mod tests {
    use crate::{Axis, Book, CellRange, CellRef, CellValue, DataTableError, LineEdit, LinesError};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(a: &str, b: &str) -> CellRange {
        CellRange::new(at(a), at(b))
    }

    fn number(book: &Book, cell: &str) -> Option<f64> {
        match book.get(book.first_sheet(), at(cell)) {
            Some(CellValue::Number(n)) => Some(*n),
            _ => None,
        }
    }

    /// A1 feeds B1; D1 holds `=B1*2` over the values 1, 2, 3 in C2:C4.
    fn book() -> Book {
        let mut book = Book::new();
        let s = book.first_sheet();
        for (cell, input) in [
            ("A1", "5"),
            ("B1", "=A1+1"),
            ("D1", "=B1*2"),
            ("C2", "1"),
            ("C3", "2"),
            ("C4", "3"),
            ("D3", "old"),
        ] {
            book.set_input(s, at(cell), input).unwrap();
        }
        book
    }

    #[test]
    fn a_table_is_one_step_to_undo_and_redo() {
        let mut book = book();
        let s = book.first_sheet();
        let edit = book
            .make_data_table(s, range("C1", "D4"), None, Some(at("A1")))
            .unwrap();
        assert_eq!(number(&book, "D2"), Some(4.));
        assert_eq!(number(&book, "D3"), Some(6.));
        assert_eq!(number(&book, "D4"), Some(8.));
        assert_eq!(number(&book, "A1"), Some(5.), "the input is as it was");
        assert_eq!(
            book.data_table_formula(s, at("D3")).as_deref(),
            Some("=TABLE(,A1)")
        );
        let redo = book.undo_data_table(edit);
        assert!(book.data_tables(s).is_empty());
        assert_eq!(book.input(s, at("D3")).as_deref(), Some("old"));
        assert_eq!(book.get(s, at("D2")), None);
        let undo = book.undo_data_table(redo);
        assert_eq!(number(&book, "D3"), Some(6.));
        // Clearing the whole table removes it, and comes back with it.
        book.undo_data_table(undo);
        book.make_data_table(s, range("C1", "D4"), None, Some(at("A1")))
            .unwrap();
        assert_eq!(
            book.clear_data_table(s, range("D2", "D3")).unwrap_err(),
            DataTableError::PartOfTable
        );
        let cleared = book.clear_data_table(s, range("D2", "D4")).unwrap();
        assert!(book.data_tables(s).is_empty());
        assert_eq!(book.get(s, at("D4")), None);
        book.undo_data_table(cleared);
        assert_eq!(number(&book, "D4"), Some(8.));
        assert_eq!(book.data_tables(s).len(), 1);
    }

    #[test]
    fn a_table_follows_what_it_reads_and_waits_when_told_to() {
        let mut book = book();
        let s = book.first_sheet();
        book.make_data_table(s, range("C1", "D4"), None, Some(at("A1")))
            .unwrap();
        book.set_input(s, at("C4"), "10").unwrap();
        assert_eq!(number(&book, "D4"), Some(22.));
        book.set_input(s, at("D1"), "=B1*3").unwrap();
        assert_eq!(number(&book, "D2"), Some(6.));
        book.set_data_tables_on_request(true);
        book.set_input(s, at("C2"), "100").unwrap();
        assert_eq!(number(&book, "D2"), Some(6.), "waits for a request");
        book.calculate_now();
        assert_eq!(number(&book, "D2"), Some(303.));
        book.set_input(s, at("C2"), "0").unwrap();
        book.set_data_tables_on_request(false);
        assert_eq!(number(&book, "D2"), Some(3.));
    }

    #[test]
    fn lines_through_a_table_are_refused_and_lines_before_it_move_it() {
        let mut book = book();
        let s = book.first_sheet();
        book.make_data_table(s, range("C1", "D4"), None, Some(at("A1")))
            .unwrap();
        let rows = |start: u32, insert: bool| LineEdit {
            axis: Axis::Rows,
            start,
            count: 1,
            insert,
        };
        assert_eq!(
            book.edit_lines(s, rows(2, true)).unwrap_err(),
            LinesError::PartOfDataTable
        );
        assert_eq!(
            book.edit_lines(s, rows(2, false)).unwrap_err(),
            LinesError::PartOfDataTable
        );
        let undo = book.edit_lines(s, rows(0, true)).unwrap();
        let table = book.data_tables(s)[0];
        assert_eq!(table.range, range("D3", "D5"));
        assert_eq!(table.col_input, Some(at("A2")));
        assert_eq!(number(&book, "D4"), Some(6.));
        book.undo_lines(undo);
        assert_eq!(book.data_tables(s)[0].range, range("D2", "D4"));
        assert_eq!(number(&book, "D3"), Some(6.));
    }
}
