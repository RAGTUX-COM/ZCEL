//! Computing data tables (Data > What-If Analysis > Data Table): the
//! blocks `data_tables.rs` keeps, each showing what formulas would give
//! if one or two input cells held each of a list of values, as Excel's
//! `{=TABLE(row_input, column_input)}` does.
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
//! whatever reads a result cell reads it. A table loaded from a file
//! keeps the file's values until something it reads changes or a
//! calculation is asked for. A table one of whose input cells was
//! deleted shows `#REF!` in every result.

use std::fmt;

use super::{Addr, Book, Cell, CellInput, Content, DataTable, DataTableInput, cells_of};
use crate::calc_run::stopped;
use crate::formula::LookupCache;
use crate::{CellError, CellRange, CellRef, CellValue, SheetId, column_name};

/// The most results of one data table that are worked out or read.
const MOST_RESULTS: usize = 1 << 22;

/// Steps, of what a calculation may cost, for a result besides those the
/// formulas take.
const RESULT: u64 = 2_000;

/// Why a data table cannot be made, in Excel's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MakeDataTableError {
    /// The selection is not at least two rows and two columns, or the
    /// results would have no row above or column to the left.
    Selection,
    /// No input cell was given, or one lies inside the table.
    Input,
    /// The table would cover part of another data table.
    PartOfTable,
    NoSuchSheet,
}

impl fmt::Display for MakeDataTableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Selection => "This selection isn't valid.",
            Self::Input => "Input cell reference is not valid.",
            Self::PartOfTable => "Can't change part of a data table.",
            Self::NoSuchSheet => "That sheet no longer exists",
        })
    }
}

impl std::error::Error for MakeDataTableError {}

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

/// The cell an input names, unless it has been deleted.
fn live(input: Option<DataTableInput>) -> Option<CellRef> {
    input.filter(|i| !i.deleted).map(|i| i.cell)
}

/// What Excel shows as a result cell's formula: `=TABLE(A1,A2)`,
/// `=TABLE(A1,)` for a row input alone, `=TABLE(,A1)` for a column input
/// alone, `#REF!` for an input that was deleted. The separator is a comma
/// in every formula language. Excel's formula bar puts braces round it,
/// as round an array formula.
fn formula_text(table: &DataTable) -> String {
    let name = |input: Option<DataTableInput>| match input {
        None => String::new(),
        Some(i) if i.deleted => "#REF!".to_owned(),
        Some(i) => format!("{}{}", column_name(i.cell.col), i.cell.row + 1),
    };
    format!(
        "=TABLE({},{})",
        name(table.row_input),
        name(table.col_input)
    )
}

/// The cell whose value the result cell `at` shows, once the inputs hold
/// its row's and column's values.
fn formula_cell(table: &DataTable, at: CellRef) -> CellRef {
    let (top, left) = (table.range.start.row - 1, table.range.start.col - 1);
    match (table.row_input, table.col_input) {
        (Some(_), Some(_)) => CellRef::new(top, left),
        (Some(_), None) => CellRef::new(at.row, left),
        (None, _) => CellRef::new(top, at.col),
    }
}

/// The row above the results and the column to their left: what the
/// results are worked out from, besides what the formulas read. The
/// corner they share holds the formula of a table of two variables and
/// nothing of a table of one, where a formula may sum up the results.
fn frame(table: &DataTable) -> [CellRange; 2] {
    let (corner, results) = (table.extent().start, table.range);
    let two_variables = table.row_input.is_some() && table.col_input.is_some();
    let first_row = if two_variables {
        corner.row
    } else {
        results.start.row
    };
    [
        CellRange::new(
            CellRef::new(corner.row, results.start.col),
            CellRef::new(corner.row, results.end.col),
        ),
        CellRange::new(
            CellRef::new(first_row, corner.col),
            CellRef::new(results.end.row, corner.col),
        ),
    ]
}

/// Whether the table has room for its formulas and values, and its
/// inputs lie outside it.
fn check_table(table: &DataTable) -> Result<(), MakeDataTableError> {
    if table.range.start.row == 0 || table.range.start.col == 0 {
        return Err(MakeDataTableError::Selection);
    }
    let outer = table.extent();
    let inputs = [live(table.row_input), live(table.col_input)];
    // Excel takes the corner cell as the input of a table of one
    // variable, where it holds nothing of the table; with two the
    // formula is there.
    let one_variable = inputs.iter().flatten().count() == 1;
    let inside = |at: &CellRef| outer.contains(*at) && !(one_variable && *at == outer.start);
    if inputs.iter().all(Option::is_none) || inputs.iter().flatten().any(inside) {
        return Err(MakeDataTableError::Input);
    }
    Ok(())
}

impl Book {
    /// What the formula bar shows for a result cell of a data table,
    /// `=TABLE(A1,A2)`; `None` for any other cell. The cell itself holds
    /// the value, so [`Book::input`] gives that.
    pub fn data_table_formula(&self, sheet: SheetId, at: CellRef) -> Option<String> {
        self.data_table_at(sheet, at).map(formula_text)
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
    ) -> Result<DataTableEdit, MakeDataTableError> {
        if selection.rows() < 2 || selection.cols() < 2 {
            return Err(MakeDataTableError::Selection);
        }
        let table = DataTable {
            range: CellRange::new(selection.start.offset(1, 1), selection.end),
            row_input: row_input.map(DataTableInput::at),
            col_input: col_input.map(DataTableInput::at),
        };
        let edit = self.data_table_edit(sheet, &[table.range])?;
        self.add_data_table(sheet, table)?;
        Ok(edit)
    }

    /// Adds a data table and calculates it, unless data tables wait for
    /// a request (`CalcSettings::tables_on_request`). A table over the
    /// same result cells is replaced. A file's tables are loaded with
    /// [`Book::set_data_tables`], which leaves their values as saved.
    pub fn add_data_table(
        &mut self,
        sheet: SheetId,
        table: DataTable,
    ) -> Result<(), MakeDataTableError> {
        check_table(&table)?;
        if self.changes_part_of_data_table(sheet, table.range) {
            return Err(MakeDataTableError::PartOfTable);
        }
        let grid = self
            .grid_mut(sheet)
            .ok_or(MakeDataTableError::NoSuchSheet)?;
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
    ) -> Result<DataTableEdit, MakeDataTableError> {
        if self.changes_part_of_data_table(sheet, range) {
            return Err(MakeDataTableError::PartOfTable);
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
    ) -> Result<DataTableEdit, MakeDataTableError> {
        let grid = self.grid(sheet).ok_or(MakeDataTableError::NoSuchSheet)?;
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

    // ---- For recalculation -------------------------------------------------

    /// Whether `cell` stands for a data table in recalculation: the first
    /// of its result cells.
    pub(super) fn is_data_table_anchor(&self, cell: Addr) -> bool {
        self.data_table_standing(cell).is_some()
    }

    /// The data table `cell` stands for in recalculation.
    pub(super) fn data_table_standing(&self, cell: Addr) -> Option<&DataTable> {
        self.data_tables(cell.sheet)
            .iter()
            .find(|t| t.range.start == cell.at)
    }

    /// Adds the tables that are worked out from the cells of `areas`, each
    /// as its first result cell: those with one of the cells in the row
    /// above or the column left of their results.
    pub(super) fn data_tables_reading(
        &self,
        sheet: SheetId,
        areas: &[CellRange],
        out: &mut Vec<Addr>,
    ) {
        for table in self.data_tables(sheet) {
            let frame = frame(table);
            let reads = |area: &CellRange| frame.iter().any(|r| r.intersection(area).is_some());
            if areas.iter().any(reads) {
                out.push(Addr {
                    sheet,
                    at: table.range.start,
                });
            }
        }
    }

    /// What the data table `cell` stands for is worked out from, besides
    /// what its formulas read; nothing for a cell that is none.
    pub(super) fn data_table_frame(&self, cell: Addr) -> Vec<CellRange> {
        self.data_table_standing(cell)
            .map_or_else(Vec::new, |table| frame(table).to_vec())
    }

    /// The tables with one of `cells` among their results, each as its
    /// first result cell.
    pub(super) fn data_tables_holding(&self, cells: &[Addr]) -> Vec<Addr> {
        let mut out = self.data_table_anchors();
        out.retain(|anchor| {
            self.data_table_standing(*anchor).is_some_and(|t| {
                cells
                    .iter()
                    .any(|c| c.sheet == anchor.sheet && t.range.contains(c.at))
            })
        });
        out
    }

    /// The sheet's tables an input cell of which was deleted, each as its
    /// first result cell.
    pub(super) fn data_tables_without_input(&self, sheet: SheetId) -> Vec<Addr> {
        self.data_tables(sheet)
            .iter()
            .filter(|t| {
                [t.row_input, t.col_input]
                    .iter()
                    .flatten()
                    .any(|i| i.deleted)
            })
            .map(|t| Addr {
                sheet,
                at: t.range.start,
            })
            .collect()
    }

    /// Those of `tables` the sheet does not have just so, each as its
    /// first result cell.
    pub(super) fn data_tables_not_yet(&self, sheet: SheetId, tables: &[DataTable]) -> Vec<Addr> {
        let now = self.data_tables(sheet);
        tables
            .iter()
            .filter(|t| !now.contains(t))
            .map(|t| Addr {
                sheet,
                at: t.range.start,
            })
            .collect()
    }

    /// The result cells of the table `anchor` stands for, but for the
    /// anchor itself.
    pub(super) fn data_table_cells(&self, anchor: Addr) -> Vec<CellRef> {
        self.data_table_standing(anchor)
            .map(|t| {
                let cells = cells_of(&t.range).take(MOST_RESULTS);
                cells.filter(|at| *at != anchor.at).collect()
            })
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

    /// Works out the table `anchor` stands for and stores its results;
    /// `false`, and none of them, when it was stopped on the way.
    pub(super) fn compute_data_table(&mut self, anchor: Addr) -> bool {
        let Some(table) = self.data_table_standing(anchor).copied() else {
            return true;
        };
        if self.calc.tables_written.contains(&anchor) {
            return true;
        }
        // No place for its formulas and values.
        if table.range.start.row == 0 || table.range.start.col == 0 {
            return true;
        }
        let sheet = anchor.sheet;
        if [table.row_input, table.col_input]
            .iter()
            .flatten()
            .any(|i| i.deleted)
        {
            for at in cells_of(&table.range) {
                self.set_data_table_result(Addr { sheet, at }, CellValue::Error(CellError::Ref));
            }
            return true;
        }
        let mut scratch = self.copy_for_tables();
        let (top, left) = (table.range.start.row - 1, table.range.start.col - 1);
        let mut results: Vec<(CellRef, CellValue)> = Vec::new();
        let mut finished = true;
        // The values are read from the copy as it stands, row by row: one
        // that itself depends on the input cell is read as the last value
        // tried left it, which is what Excel does.
        'table: for row in table.range.start.row..=table.range.end.row {
            if let Some(input) = live(table.col_input)
                && !self.calc.budget.is_spent()
            {
                let value = scratch.get(sheet, CellRef::new(row, left)).cloned();
                scratch.try_value(sheet, input, value);
            }
            for col in table.range.start.col..=table.range.end.col {
                let at = CellRef::new(row, col);
                if stopped() {
                    break 'table;
                }
                if self.calc.budget.is_spent() {
                    // The calculation has cost what it may.
                    finished = false;
                    if results.len() >= MOST_RESULTS {
                        break 'table;
                    }
                    if self.get(sheet, at).is_none() {
                        results.push((at, CellValue::Error(CellError::Num)));
                    }
                    continue;
                }
                self.calc.budget.charge(RESULT);
                if let Some(input) = live(table.row_input) {
                    let value = scratch.get(sheet, CellRef::new(top, col)).cloned();
                    scratch.try_value(sheet, input, value);
                }
                if !scratch.calc.unfinished.is_empty() {
                    // What it reads may rest on another value tried.
                    finished = false;
                    if self.get(sheet, at).is_none() {
                        results.push((at, CellValue::Error(CellError::Num)));
                    }
                    continue;
                }
                // An empty formula cell shows 0, as a reference to it does.
                let value = scratch
                    .get(sheet, formula_cell(&table, at))
                    .cloned()
                    .unwrap_or(CellValue::Number(0.));
                results.push((at, value));
            }
        }
        scratch.share_for_tables(&Self::new());
        self.tables_copy = Some(scratch);
        if stopped() {
            return false;
        }
        for (at, value) in results {
            self.set_data_table_result(Addr { sheet, at }, value);
        }
        if finished {
            self.calc.unfinished.remove(&anchor);
            self.calc.pending.remove(&anchor);
        } else {
            self.calc.unfinished.insert(anchor);
        }
        true
    }

    /// The copy of the book a table's values are tried in: every formula
    /// computed as it is asked for, and no data tables, so the others'
    /// results stand as they are.
    ///
    /// A calculation has one for all its tables. What a calculation and
    /// trying values change, the cells and what is known of their formulas,
    /// is taken from the book again for each, which copies little: cells
    /// and links are shared until one of the two changes them. All else, as
    /// formats, notes and drawings, stays as it is while a calculation
    /// runs, and is copied once.
    fn copy_for_tables(&mut self) -> Box<Self> {
        let mut copy = match self.tables_copy.take() {
            Some(mut copy) => {
                copy.share_for_tables(self);
                copy
            }
            None => {
                let mut copy = Box::new(self.clone());
                copy.settings.automatic = true;
                for data in &mut copy.sheets {
                    data.grid.data_tables.clear();
                }
                copy
            }
        };
        copy.calc.take_pending();
        copy.calc.unfinished.clear();
        copy.calc.left.clear();
        copy.calc.budget.be_part();
        copy
    }

    /// Takes from `book` what a calculation changes; from an empty one,
    /// to share nothing while the book itself goes on calculating, which
    /// would then copy what it changes.
    fn share_for_tables(&mut self, book: &Self) {
        let mut from = book.sheets.iter();
        for to in &mut self.sheets {
            to.grid.cells = from
                .next()
                .map_or_else(Default::default, |from| from.grid.cells.clone());
        }
        self.dependents = book.dependents.clone();
        self.runs = book.runs.clone();
        self.calc = book.calc.clone();
        self.lookups = LookupCache::default();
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
                // Tried as it is, also where precision as displayed rounds
                // what is stored in the cell.
                let rounds = std::mem::replace(&mut self.precision_as_displayed, false);
                self.write(addr, &text, Some((Content::Value(value), None)));
                self.precision_as_displayed = rounds;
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
        self.set_quoted_at(addr, false);
    }
}

/// The text that types `value`, which a cell holding it keeps as its
/// input.
pub(super) fn value_as_input(value: &CellValue) -> String {
    match value {
        CellValue::Number(n) => n.to_string(),
        CellValue::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
        CellValue::Error(e) => e.to_string(),
        CellValue::Picture(p) => super::rich::text_input(p.label()),
        CellValue::Text(t) => match CellValue::parse_input(t) {
            Some(CellValue::Text(_)) if !t.starts_with('\'') => t.clone(),
            _ => format!("'{t}"),
        },
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        Axis, Book, CalcSettings, CellError, CellInput, CellRange, CellRef, CellValue, DataTable,
        DataTableInput, LineEdit, LinesError, MakeDataTableError, NumberFormat, RowHeight,
    };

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
            MakeDataTableError::PartOfTable
        );
        let cleared = book.clear_data_table(s, range("D2", "D4")).unwrap();
        assert!(book.data_tables(s).is_empty());
        assert_eq!(book.get(s, at("D4")), None);
        book.undo_data_table(cleared);
        assert_eq!(number(&book, "D4"), Some(8.));
        assert_eq!(book.data_tables(s).len(), 1);
    }

    /// The tables of a calculation are worked out in one copy of the
    /// book, each from the cells as they stand by then. A copy for each
    /// is slow in a book with much else in it.
    #[test]
    fn many_tables_are_worked_out_in_reasonable_time() {
        const TABLES: u32 = 1000;
        let mut book = book();
        let s = book.first_sheet();
        let cell = |row: u32, col: u32| CellRef::new(row, col);
        let percent = NumberFormat::new("0%");
        for row in 0..300_000 {
            let height = RowHeight {
                points: 20.,
                custom: true,
            };
            book.set_row_height(s, row, Some(height));
            book.set_cell_format(s, cell(row, 40), Some(percent.clone()));
        }
        let mut tables = Vec::new();
        for i in 0..TABLES {
            let top = 10 + i * 5;
            let row = top + 1;
            for (at, input) in [
                // The input cell, which holds a formula; an array that
                // spills by what is tried; and the table's two formulas.
                (cell(top, 1), "=2+3".to_owned()),
                (cell(top, 10), format!("=SEQUENCE(1,B{row}+2)")),
                (cell(top, 3), format!("=(B{row}+1)/2")),
                (cell(top, 4), format!("=SUM(K{row}#)")),
                // It tries what the table before came to, and two numbers.
                (cell(top + 1, 2), format!("=D{}", top - 3)),
                (cell(top + 2, 2), "3".to_owned()),
                (cell(top + 3, 2), "4".to_owned()),
            ] {
                book.set_input(s, at, &input).unwrap();
            }
            tables.push(DataTable {
                range: CellRange::new(cell(top + 1, 3), cell(top + 3, 4)),
                row_input: None,
                col_input: Some(DataTableInput::at(cell(top, 1))),
            });
        }
        book.set_data_tables(s, tables);
        let started = std::time::Instant::now();
        book.calculate_now();
        let took = started.elapsed();
        assert!(took.as_secs() < 30, "{took:?}");

        let mut before = 0.;
        for i in 0..TABLES {
            let top = 10 + i * 5;
            let shown = |row: u32, col: u32| match book.get(s, cell(row, col)) {
                Some(CellValue::Number(n)) => *n,
                other => panic!("{other:?} in table {i}"),
            };
            let first = (before + 1.) / 2.;
            assert_eq!(shown(top + 1, 3), first, "table {i}");
            assert_eq!(shown(top + 2, 3), 2.);
            let count = (before + 2.).floor();
            assert_eq!(shown(top + 1, 4), count * (count + 1.) / 2.);
            assert_eq!(shown(top + 2, 4), 15.);
            assert_eq!(shown(top + 3, 4), 21.);
            assert_eq!(shown(top, 4), 28., "the book's own cells stay");
            before = first;
        }
        assert!(book.tables_copy.is_none(), "kept no longer than needed");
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
        let settings = book.calc_settings();
        book.set_calc_settings(CalcSettings {
            tables_on_request: true,
            ..settings
        });
        book.set_input(s, at("C2"), "100").unwrap();
        assert_eq!(number(&book, "D2"), Some(6.), "waits for a request");
        book.calculate_now();
        assert_eq!(number(&book, "D2"), Some(303.));
        book.set_input(s, at("C2"), "0").unwrap();
        book.set_calc_settings(settings);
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
            LinesError::DataTable
        );
        assert_eq!(
            book.edit_lines(s, rows(2, false)).unwrap_err(),
            LinesError::DataTable
        );
        let undo = book.edit_lines(s, rows(0, true)).unwrap();
        let table = book.data_tables(s)[0];
        assert_eq!(table.range, range("D3", "D5"));
        assert_eq!(table.col_input, Some(DataTableInput::at(at("A2"))));
        assert_eq!(number(&book, "D4"), Some(6.));
        book.undo_lines(undo);
        assert_eq!(book.data_tables(s)[0].range, range("D2", "D4"));
        assert_eq!(number(&book, "D3"), Some(6.));
    }

    #[test]
    fn tables_follow_frames_that_are_computed() {
        // What Excel shows in each case (build 20625).
        let mut book = book();
        let s = book.first_sheet();
        // The corner of a table of one variable is no part of it: a sum of
        // the results there is no circular reference.
        book.make_data_table(s, range("C1", "D4"), None, Some(at("A1")))
            .unwrap();
        book.set_input(s, at("C1"), "=SUM(D2:D4)").unwrap();
        assert_eq!(number(&book, "C1"), Some(18.));
        assert!(book.circular_references().is_empty());
        book.set_input(s, at("C4"), "10").unwrap();
        assert_eq!(number(&book, "C1"), Some(32.));
        // Values that are another table's results, its first not among them.
        let mut book = Book::new();
        for (cell, input) in [
            ("A1", "5"),
            ("D1", "=A1*2"),
            ("E1", "=A1*3"),
            ("F1", "=A1+100"),
            ("C2", "1"),
            ("C3", "2"),
        ] {
            book.set_input(s, at(cell), input).unwrap();
        }
        book.make_data_table(s, range("C1", "E3"), None, Some(at("A1")))
            .unwrap();
        book.make_data_table(s, range("E1", "F3"), None, Some(at("A1")))
            .unwrap();
        assert_eq!(number(&book, "F3"), Some(106.));
        book.set_input(s, at("C3"), "7").unwrap();
        assert_eq!(number(&book, "E3"), Some(21.));
        assert_eq!(number(&book, "F3"), Some(121.));
        // Values an array spills from outside the table.
        let mut book = Book::new();
        for (cell, input) in [
            ("A1", "5"),
            ("G1", "0"),
            ("D1", "=A1*2"),
            ("B2", "=SEQUENCE(2,2)+G1"),
        ] {
            book.set_input(s, at(cell), input).unwrap();
        }
        book.make_data_table(s, range("C1", "D3"), None, Some(at("A1")))
            .unwrap();
        assert_eq!(number(&book, "D3"), Some(8.));
        book.set_input(s, at("G1"), "10").unwrap();
        assert_eq!(number(&book, "D3"), Some(28.));
    }

    #[test]
    fn a_formula_may_read_its_own_table() {
        let mut book = Book::new();
        let s = book.first_sheet();
        for (cell, input) in [("A1", "5"), ("D1", "=A1+N(D3)"), ("C2", "1"), ("C3", "2")] {
            book.set_input(s, at(cell), input).unwrap();
        }
        book.make_data_table(s, range("C1", "D3"), None, Some(at("A1")))
            .unwrap();
        assert_eq!(number(&book, "D2"), Some(1.));
        assert_eq!(number(&book, "D3"), Some(2.));
        assert_eq!(number(&book, "D1"), Some(7.));
        assert!(book.circular_references().is_empty());
    }

    #[test]
    fn a_table_without_its_input_shows_ref() {
        let mut book = book();
        let s = book.first_sheet();
        book.set_input(s, at("A6"), "0").unwrap();
        book.set_input(s, at("A7"), "0").unwrap();
        // No formula reads the input, so only the table can notice.
        book.make_data_table(s, range("C1", "D4"), None, Some(at("A7")))
            .unwrap();
        assert_eq!(number(&book, "D2"), Some(12.));
        let undo = book
            .edit_lines(s, LineEdit::delete(Axis::Rows, 6, 1))
            .unwrap();
        for cell in ["D2", "D3", "D4"] {
            let value = book.get(s, at(cell));
            assert_eq!(value, Some(&CellValue::Error(CellError::Ref)), "{cell}");
        }
        book.undo_lines(undo);
        assert_eq!(number(&book, "D2"), Some(12.));
        let tables = book.data_tables(s).to_vec();
        book.delete_data_table_inputs(s, range("A7", "A7"));
        assert_eq!(number(&book, "D2"), None);
        book.set_data_tables(s, tables);
        assert_eq!(number(&book, "D2"), Some(12.));
    }

    /// What is written over results stands until the step that wrote it
    /// has been looked at, and the table goes on afterwards.
    #[test]
    fn results_written_over_stand_for_that_step_only() {
        let mut book = book();
        let s = book.first_sheet();
        book.make_data_table(s, range("C1", "D4"), None, Some(at("A1")))
            .unwrap();
        // Pasted over a value and part of the results, then put back.
        let before = book.apply(&[
            (s, at("C2"), "50".to_owned()),
            (s, at("D2"), "pasted".to_owned()),
        ]);
        let pasted = CellValue::Text("pasted".to_owned());
        assert_eq!(book.get(s, at("D2")), Some(&pasted));
        book.apply_inputs(&before);
        assert_eq!(number(&book, "D2"), Some(4.));
        book.set_input(s, at("C2"), "5").unwrap();
        assert_eq!(number(&book, "D2"), Some(12.), "computed as before");
        // Cut to another place, tables first as the grid does it.
        assert!(book.move_data_tables(s, range("C1", "D4"), at("G1")));
        let mut edits = Vec::new();
        for row in 0..4 {
            for col in 2..4 {
                let from = CellRef::new(row, col);
                let input = book.input(s, from).map(|i| i.into_owned());
                edits.push((s, CellRef::new(row, col + 4), input.unwrap_or_default()));
                edits.push((s, from, String::new()));
            }
        }
        book.apply(&edits);
        assert_eq!(number(&book, "H2"), Some(12.));
        book.set_input(s, at("G2"), "6").unwrap();
        assert_eq!(number(&book, "H2"), Some(14.));
        // A copy of the sheet, and the sheet taken away and put back.
        let copy = book.duplicate_sheet(s).unwrap();
        book.set_input(copy, at("G2"), "7").unwrap();
        assert_eq!(book.get(copy, at("H2")), Some(&CellValue::Number(16.)));
        assert_eq!(number(&book, "H2"), Some(14.));
        let removed = book.take_sheet(copy).unwrap();
        book.restore_sheet(removed);
        book.set_input(copy, at("G2"), "8").unwrap();
        assert_eq!(book.get(copy, at("H2")), Some(&CellValue::Number(18.)));
    }

    #[test]
    fn a_table_that_waits_is_found_after_it_moved() {
        let mut book = book();
        let s = book.first_sheet();
        book.make_data_table(s, range("C1", "D4"), None, Some(at("A1")))
            .unwrap();
        book.set_calc_settings(CalcSettings {
            tables_on_request: true,
            ..book.calc_settings()
        });
        book.set_input(s, at("C2"), "9").unwrap();
        book.edit_lines(s, LineEdit::insert(Axis::Rows, 0, 2))
            .unwrap();
        assert_eq!(number(&book, "D4"), Some(4.));
        book.calculate_now();
        assert_eq!(number(&book, "D4"), Some(20.));
    }

    /// Excel tries 2.34 in an input cell formatted `0.0` as 2.34, not as
    /// the 2.3 it would store there.
    #[test]
    fn precision_as_displayed_leaves_the_values_tried_alone() {
        let mut book = Book::new();
        let s = book.first_sheet();
        for (cell, input) in [
            ("A1", "5"),
            ("D1", "=A1*2.5"),
            ("C2", "1.26"),
            ("C3", "2.34"),
        ] {
            book.set_input(s, at(cell), input).unwrap();
        }
        book.set_format(s, range("A1", "A1"), NumberFormat::new("0.0"));
        book.set_format(s, range("D2", "D2"), NumberFormat::new("0"));
        book.set_precision_as_displayed(true);
        book.make_data_table(s, range("C1", "D3"), None, Some(at("A1")))
            .unwrap();
        assert_eq!(number(&book, "D2"), Some(3.));
        assert_eq!(number(&book, "D3"), Some(5.85));
    }

    #[test]
    fn a_number_text_cannot_give_back_is_undone_exactly() {
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_input(s, at("A1"), "5%").unwrap();
        let undo = book.set_number(s, at("A1"), 0.1 + 0.2);
        assert_eq!(book.display(s, at("A1")).as_deref(), Some("30%"));
        let typed = book.apply(&[(s, at("A1"), "7".to_owned())]);
        assert!(matches!(typed[0].2, CellInput::Number { .. }));
        book.apply_inputs(&typed);
        assert_eq!(number(&book, "A1"), Some(0.1 + 0.2));
        assert_eq!(book.display(s, at("A1")).as_deref(), Some("30%"));
        book.apply_inputs(&undo);
        assert_eq!(book.input(s, at("A1")).as_deref(), Some("5%"));
        // Precision as displayed rounds it for good, and its undo is exact.
        book.set_number(s, at("B1"), 0.1 + 0.2);
        let before = book.set_precision_as_displayed(true);
        assert_eq!(number(&book, "B1"), Some(0.3));
        book.set_precision_as_displayed(false);
        assert_eq!(number(&book, "B1"), Some(0.3));
        book.apply_inputs(&before);
        assert_eq!(number(&book, "B1"), Some(0.1 + 0.2));
    }
}
