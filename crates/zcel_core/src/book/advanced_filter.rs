//! Excel's Advanced Filter (Data > Sort & Filter > Advanced): the rows of
//! a list that pass a range of criteria, shown in place or copied.
//!
//! The criteria have headings in their first row; the tests of a row must
//! all hold, and any row holding passes a record. Under a heading of the
//! list a cell tests that column; under any other, or none, it is a
//! computed test, a formula written for the list's first record.
//!
//! What a filter leaves on a sheet is the list it filtered, which Excel
//! keeps as the sheet's hidden name `_xlnm._FilterDatabase`, and whether
//! rows of the list are hidden by it (`filterMode`), which is what lets
//! Clear show them. The list moves with inserted and deleted rows and
//! columns. A sheet with an AutoFilter has none: the AutoFilter's range is
//! the filter database then. The ranges of the criteria and of the copy
//! are the sheet's names `Criteria` and `Extract`, as in Excel.

use std::collections::{BTreeSet, HashSet};

use super::conditional::RelativeFormula;
use super::data_table_calc::value_as_input;
use super::{Book, Grid, SheetEdit};
use crate::formula::{self, Criterion};
use crate::lines::LineEdit;
use crate::{
    CellRange, CellRef, CellStyle, CellValue, MAX_ROWS, NumberFormat, SheetId, StylePatch,
    column_name,
};

/// The sheet's name for the criteria last used on it.
pub const CRITERIA_NAME: &str = "Criteria";
/// The sheet's name for the range last copied to on it.
pub const EXTRACT_NAME: &str = "Extract";

/// A sheet's advanced filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdvancedFilter {
    /// The list that was filtered, headings included.
    pub range: CellRange,
    /// Rows of the list are hidden by the filter.
    pub active: bool,
}

/// What undoes [`Book::clear_advanced_filter`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdvancedFilterUndo {
    sheet: SheetId,
    filter: Option<AdvancedFilter>,
    hidden_rows: BTreeSet<u32>,
}

/// What the Advanced Filter dialog asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdvancedFilterOptions {
    /// The list and its sheet, headings included.
    pub list: (SheetId, CellRange),
    /// The criteria and their sheet, headings included. Without any every
    /// record passes.
    pub criteria: Option<(SheetId, CellRange)>,
    /// Where the records are copied, on the sheet the command runs on;
    /// `None` filters the list in place.
    pub copy_to: Option<CellRange>,
    /// Records alike are shown or copied once.
    pub unique: bool,
}

/// Why an advanced filter cannot run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdvancedFilterError {
    /// The list has no row under its headings.
    OneRow,
    /// A heading to copy to is not one of the list's.
    ExtractHeading,
    /// The list to filter in place is on another sheet.
    OtherSheet,
    /// The copy would write over a data table's results.
    DataTable,
    /// The copy would take part of a merged cell.
    MergedCell,
}

impl std::fmt::Display for AdvancedFilterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::OneRow => {
                "This command requires at least two rows of source data. You cannot use the \
                 command on a selection in only one row."
            }
            Self::ExtractHeading => "The extract range has a missing or invalid field name.",
            Self::OtherSheet => "A list can be filtered in place only on the sheet it is on.",
            Self::DataTable => "Can't change part of a data table.",
            Self::MergedCell => "We can't do that to a merged cell.",
        })
    }
}

impl std::error::Error for AdvancedFilterError {}

/// The edits of an advanced filter, for the sheet it runs on.
#[derive(Debug, Clone, PartialEq)]
pub struct AdvancedFilterEdits {
    pub edits: Vec<SheetEdit>,
    /// The records that pass, and those there are.
    pub found: (u32, u32),
    /// The records did not fit in the rows given to copy to, and go on
    /// below them over what is there.
    pub overflows: bool,
    /// The sheet ends before the records do, and the last are left out.
    pub cut_short: bool,
}

/// One cell of the criteria.
#[derive(Debug)]
enum Test {
    /// A test of a column of the list.
    Column(u32, Criterion),
    /// A computed test, written for the first record.
    Formula(RelativeFormula),
    /// The same answer for every record.
    Constant(bool),
}

/// A value as records alike compare it: text ignoring case.
#[derive(Debug, PartialEq, Eq, Hash)]
enum Key {
    Blank,
    Number(u64),
    Text(String),
    Bool(bool),
    Error(String),
}

impl Key {
    fn of(value: Option<&CellValue>) -> Self {
        match value {
            None => Self::Blank,
            // Adding zero makes one zero of the two.
            Some(CellValue::Number(n)) => Self::Number((n + 0.).to_bits()),
            Some(CellValue::Text(t)) => Self::Text(t.to_lowercase()),
            Some(CellValue::Bool(b)) => Self::Bool(*b),
            Some(CellValue::Error(e)) => Self::Error(e.to_string()),
        }
    }
}

/// Whether a computed test's answer lets a record pass.
fn passes(answer: Option<&CellValue>) -> bool {
    match answer {
        Some(CellValue::Number(n)) => *n != 0.,
        Some(CellValue::Bool(b)) => *b,
        _ => false,
    }
}

/// `range` with `$` signs after its sheet's name, as a name's definition.
fn definition(book: &Book, sheet: SheetId, range: CellRange) -> String {
    let cell = |at: CellRef| format!("${}${}", column_name(at.col), at.row + 1);
    let cells = if range.is_single() {
        cell(range.start)
    } else {
        format!("{}:{}", cell(range.start), cell(range.end))
    };
    format!(
        "{}!{cells}",
        formula::quote_sheet_name(book.sheet_name(sheet))
    )
}

impl Book {
    /// The lower-cased headings of a range's first row, by column.
    fn filter_headings(&self, sheet: SheetId, range: CellRange) -> Vec<String> {
        (range.start.col..=range.end.col)
            .map(|col| {
                self.get(sheet, CellRef::new(range.start.row, col))
                    .map(|v| v.to_string().to_lowercase())
                    .unwrap_or_default()
            })
            .collect()
    }

    /// The rows of tests in `criteria` for the records of `list`, which
    /// ends with its last filled row. No rows let every record pass.
    fn filter_tests(
        &self,
        (list_sheet, list): (SheetId, CellRange),
        headings: &[String],
        (sheet, criteria): (SheetId, CellRange),
    ) -> Vec<Vec<Test>> {
        let first = CellRef::new(list.start.row + 1, list.start.col);
        // Below the last filled row the rows are all empty: one stands for
        // them all.
        let used = self.used_range(sheet).map_or(0, |u| u.end.row);
        let end = criteria.end.row.min(used.max(criteria.start.row) + 1);
        let names = self.filter_headings(sheet, criteria);
        let test = |at: CellRef, name: &str| {
            let value = self.get(sheet, at);
            let column = headings.iter().position(|h| h == name);
            if let Some(column) = column.filter(|_| !name.is_empty()) {
                return Some(match Criterion::of_cell(value?) {
                    Some(c) => Test::Column(list.start.col + column as u32, c),
                    None => Test::Constant(false),
                });
            }
            if !self.is_formula(sheet, at) {
                return Some(Test::Constant(passes(Some(value?))));
            }
            let input = self.input(sheet, at)?;
            // A heading in the formula is the record's cell under it.
            let text = formula::replace_names(input.trim_start_matches('='), |name| {
                let column = headings.iter().position(|h| *h == name.to_lowercase())?;
                let defined = self.name_formula(name, None).is_some()
                    || self.name_formula(name, Some(list_sheet)).is_some();
                (!defined && name.parse::<CellRef>().is_err())
                    .then(|| CellRef::new(first.row, list.start.col + column as u32).to_string())
            });
            Some(Test::Formula(RelativeFormula::new(self, &text, first)))
        };
        (criteria.start.row + 1..=end)
            .map(|row| {
                (criteria.start.col..)
                    .zip(&names)
                    .filter_map(|(col, name)| test(CellRef::new(row, col), name))
                    .collect()
            })
            .collect()
    }

    /// The columns of `list` that go to `to`, how many rows of it they may
    /// fill (`None`: as many as there are), and whether the headings are
    /// to be written.
    fn extract_columns(
        &self,
        sheet: SheetId,
        to: CellRange,
        list: CellRange,
        headings: &[String],
    ) -> Result<(CellRange, Vec<u32>, bool), AdvancedFilterError> {
        let names = self.filter_headings(sheet, to);
        if names.iter().all(String::is_empty) {
            let mut to = to;
            if to.cols() == 1 {
                to.end.col = to.start.col + list.cols() - 1;
            }
            if to.cols() != list.cols() || to.end.col >= crate::MAX_COLS {
                return Err(AdvancedFilterError::ExtractHeading);
            }
            return Ok((to, (list.start.col..=list.end.col).collect(), true));
        }
        let columns = names
            .iter()
            .map(|name| {
                let at = headings.iter().position(|h| h == name && !h.is_empty())?;
                Some(list.start.col + at as u32)
            })
            .collect::<Option<Vec<u32>>>()
            .ok_or(AdvancedFilterError::ExtractHeading)?;
        Ok((to, columns, false))
    }

    /// Plans an advanced filter run on `sheet`.
    pub fn advanced_filter_edits(
        &self,
        sheet: SheetId,
        options: &AdvancedFilterOptions,
    ) -> Result<AdvancedFilterEdits, AdvancedFilterError> {
        let (list_sheet, given) = options.list;
        if options.copy_to.is_none() && list_sheet != sheet {
            return Err(AdvancedFilterError::OtherSheet);
        }
        if given.rows() < 2 {
            return Err(AdvancedFilterError::OneRow);
        }
        // Whole columns mean their filled part.
        let mut list = given;
        let used = self.used_range(list_sheet).map_or(0, |u| u.end.row);
        list.end.row = list.end.row.min(used.max(list.start.row));
        let headings = self.filter_headings(list_sheet, list);
        let extract = options
            .copy_to
            .map(|to| self.extract_columns(sheet, to, list, &headings))
            .transpose()?;

        let tests = options
            .criteria
            .map(|criteria| self.filter_tests((list_sheet, list), &headings, criteria))
            .unwrap_or_default();
        let holds = |test: &Test, row: u32| match test {
            Test::Column(col, c) => c.matches(self.get(list_sheet, CellRef::new(row, *col))),
            Test::Formula(f) => {
                let at = CellRef::new(row, list.start.col);
                passes(f.value(self, list_sheet, at).as_ref())
            }
            Test::Constant(passes) => *passes,
        };
        let compared: Vec<u32> = match &extract {
            Some((_, columns, _)) => columns.clone(),
            None => (list.start.col..=list.end.col).collect(),
        };
        let mut seen: HashSet<Vec<Key>> = HashSet::new();
        let records = list.start.row + 1..=list.end.row;
        let total = records.clone().count() as u32;
        let (found, failing): (Vec<u32>, Vec<u32>) = records.partition(|&row| {
            (tests.is_empty() || tests.iter().any(|all| all.iter().all(|t| holds(t, row))))
                && (!options.unique
                    || seen.insert(
                        compared
                            .iter()
                            .map(|col| Key::of(self.get(list_sheet, CellRef::new(row, *col))))
                            .collect(),
                    ))
        });

        let mut edits = Vec::new();
        let (mut overflows, mut cut_short) = (false, false);
        if list_sheet == sheet {
            edits.push(SheetEdit::AdvancedFilter {
                list: given,
                hidden: extract.is_none().then_some(failing),
            });
        }
        // Excel names criteria only where the list is.
        if let Some((_, criteria)) = options
            .criteria
            .filter(|(s, _)| *s == sheet && list_sheet == sheet)
        {
            edits.push(SheetEdit::Name {
                name: CRITERIA_NAME,
                formula: Some(definition(self, sheet, criteria)),
            });
        }
        if let Some((to, columns, write_headings)) = extract {
            let needed = to.start.row + found.len() as u32;
            cut_short = needed >= MAX_ROWS;
            overflows = to.rows() > 1 && needed > to.end.row;
            let bottom = if to.rows() > 1 && !overflows {
                to.end.row
            } else {
                MAX_ROWS - 1
            };
            let cleared = CellRange::new(
                CellRef::new(to.start.row, to.start.col),
                CellRef::new(bottom, to.end.col),
            );
            if self.grid(sheet).is_some_and(|g| {
                g.data_tables
                    .iter()
                    .any(|t| t.range.intersection(&cleared).is_some())
            }) {
                return Err(AdvancedFilterError::DataTable);
            }
            let mut merges = self.merges_in(sheet, cleared).peekable();
            if merges.peek().is_some() {
                if merges.any(|m| m.intersection(&cleared) != Some(m)) {
                    return Err(AdvancedFilterError::MergedCell);
                }
                edits.push(SheetEdit::Unmerge(cleared));
            }
            let rows = write_headings
                .then_some((list.start.row, to.start.row))
                .into_iter()
                .chain(found.iter().copied().zip(to.start.row + 1..MAX_ROWS));
            edits.extend(self.extract_edits(
                (list_sheet, &columns),
                (sheet, cleared),
                &rows.collect::<Vec<_>>(),
            ));
            // One cell or empty ones stand for the headings' row.
            let mut named = to;
            if to.rows() == 1 {
                named.end.row = to.start.row;
            }
            edits.push(SheetEdit::Name {
                name: EXTRACT_NAME,
                formula: Some(definition(self, sheet, named)),
            });
        }
        Ok(AdvancedFilterEdits {
            edits,
            found: (found.len() as u32, total),
            overflows,
            cut_short,
        })
    }

    /// Lays a look over a range, where the cells there have another.
    fn lay_look(
        &self,
        sheet: SheetId,
        look: Option<(CellRange, (CellStyle, Option<NumberFormat>))>,
        edits: &mut Vec<SheetEdit>,
    ) {
        let Some((range, (style, format))) = look else {
            return;
        };
        let mut cells = (range.start.row..=range.end.row).map(|r| CellRef::new(r, range.start.col));
        if cells.clone().any(|at| self.style_at(sheet, at) != style) {
            edits.push(SheetEdit::Style(range, StylePatch::from_style(style)));
        }
        // A format the cell's input implies goes with the input.
        let general = NumberFormat::general();
        let wanted = format.as_ref().unwrap_or(&general);
        if cells.any(|at| self.applied_format(sheet, at).unwrap_or(&general) != wanted) {
            edits.push(SheetEdit::Format(
                range,
                format.unwrap_or_else(NumberFormat::general),
            ));
        }
    }

    /// Copies the cells of `columns` in the first of each of `rows` to the
    /// second: their values, looks and number formats, over the columns of
    /// `cleared`, whose other cells under the headings are emptied.
    fn extract_edits(
        &self,
        (from, columns): (SheetId, &[u32]),
        (sheet, cleared): (SheetId, CellRange),
        rows: &[(u32, u32)],
    ) -> Vec<SheetEdit> {
        let mut edits = Vec::new();
        let mut inputs: Vec<(CellRef, String)> = Vec::new();
        let mut numbers: Vec<(CellRef, f64)> = Vec::new();
        let written = rows.last().map_or(cleared.start.row, |(_, to)| *to);
        for (&source, col) in columns.iter().zip(cleared.start.col..) {
            // Runs of rows that take the same look are laid as one.
            let mut look: Option<(CellRange, _)> = None;
            for &(row, to) in rows {
                let (source, to) = (CellRef::new(row, source), CellRef::new(to, col));
                match self.get(from, source) {
                    Some(CellValue::Number(n)) => numbers.push((to, *n)),
                    Some(value) => inputs.push((to, value_as_input(value))),
                    None if self.input(sheet, to).is_some() => inputs.push((to, String::new())),
                    None => {}
                }
                let next = (
                    self.style_at(from, source),
                    self.format_at(from, source).cloned(),
                );
                match &mut look {
                    Some((range, same)) if *same == next => {
                        range.end.row = to.row;
                    }
                    _ => {
                        self.lay_look(sheet, look.take(), &mut edits);
                        look = Some((CellRange::single(to), next));
                    }
                }
            }
            self.lay_look(sheet, look, &mut edits);
        }
        inputs.extend(
            self.inputs_in(sheet, cleared)
                .into_iter()
                .filter(|(at, _)| at.row > written.max(cleared.start.row))
                .map(|(at, _)| (at, String::new())),
        );
        if !inputs.is_empty() {
            edits.push(SheetEdit::Inputs(inputs));
        }
        if !numbers.is_empty() {
            edits.push(SheetEdit::Numbers(numbers));
        }
        edits
    }
}

impl Book {
    /// Does [`SheetEdit::AdvancedFilter`].
    pub(super) fn lay_advanced_filter(
        &mut self,
        sheet: SheetId,
        list: CellRange,
        hidden: Option<Vec<u32>>,
    ) {
        let scopes: Vec<_> = self
            .filters_on(sheet)
            .into_iter()
            .filter(|(scope, f)| {
                *scope == super::FilterScope::Sheet || f.range.intersection(&list).is_some()
            })
            .map(|(scope, _)| scope)
            .collect();
        for scope in scopes {
            self.remove_filter_in(sheet, &scope);
        }
        // A copy leaves the rows a filter hides hidden.
        if hidden.is_none() && self.advanced_filter(sheet).is_some_and(|f| f.active) {
            return;
        }
        self.clear_advanced_filter(sheet);
        let Some(grid) = self.grid_mut(sheet) else {
            return;
        };
        if let Some(hidden) = &hidden {
            grid.hidden_rows
                .retain(|row| *row <= list.start.row || *row > list.end.row);
            grid.hidden_rows.extend(hidden);
        }
        grid.advanced_filter = Some(AdvancedFilter {
            range: list,
            active: hidden.is_some_and(|rows| !rows.is_empty()),
        });
        self.hidden_rows_changed();
    }

    /// The advanced filter kept on `sheet`, unless an AutoFilter has
    /// taken its place.
    pub fn advanced_filter(&self, sheet: SheetId) -> Option<AdvancedFilter> {
        let grid = self.grid(sheet)?;
        grid.advanced_filter.filter(|_| grid.filter.is_none())
    }

    /// Replaces the advanced filter kept on `sheet`, returning the one it
    /// had: for loading a file.
    pub fn set_advanced_filter(
        &mut self,
        sheet: SheetId,
        filter: Option<AdvancedFilter>,
    ) -> Option<AdvancedFilter> {
        let grid = self.grid_mut(sheet)?;
        std::mem::replace(&mut grid.advanced_filter, filter)
    }

    /// Clears an active advanced filter as Excel's Clear does: the rows
    /// of its list show again, and the list stays remembered. `None`
    /// when the sheet has no active advanced filter.
    pub fn clear_advanced_filter(&mut self, sheet: SheetId) -> Option<AdvancedFilterUndo> {
        let filter = self.advanced_filter(sheet).filter(|f| f.active)?;
        let grid = self.grid_mut(sheet)?;
        let undo = AdvancedFilterUndo {
            sheet,
            filter: grid.advanced_filter,
            hidden_rows: grid.hidden_rows.clone(),
        };
        for row in filter.range.start.row..=filter.range.end.row {
            grid.hidden_rows.remove(&row);
        }
        grid.advanced_filter = Some(AdvancedFilter {
            active: false,
            ..filter
        });
        self.hidden_rows_changed();
        Some(undo)
    }

    /// Puts back what [`Book::clear_advanced_filter`] cleared, returning
    /// what clears it again.
    pub fn undo_advanced_filter(&mut self, undo: AdvancedFilterUndo) -> Option<AdvancedFilterUndo> {
        let grid = self.grid_mut(undo.sheet)?;
        let redo = AdvancedFilterUndo {
            sheet: undo.sheet,
            filter: std::mem::replace(&mut grid.advanced_filter, undo.filter),
            hidden_rows: std::mem::replace(&mut grid.hidden_rows, undo.hidden_rows),
        };
        self.hidden_rows_changed();
        Some(redo)
    }
}

/// Moves the filtered list with inserted and deleted lines; a list all of
/// whose lines are deleted is forgotten.
pub(super) fn shift_lines(grid: &mut Grid, edit: &LineEdit) {
    if let Some(filter) = &mut grid.advanced_filter {
        match edit.map_range(filter.range) {
            Some(range) => filter.range = range,
            None => grid.advanced_filter = None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Axis, CellRef};

    use super::super::tool_cases;

    const S: SheetId = SheetId(0);

    /// `A1:B3` or a cell, `-` for none.
    fn cells(text: &str) -> Option<CellRange> {
        (text != "-").then(|| tool_cases::range(text))
    }

    fn run(book: &mut Book, on: &str, words: &[&str]) -> Result<crate::BatchUndo, String> {
        let list = tool_cases::range(on);
        let options = AdvancedFilterOptions {
            list: (S, list),
            criteria: cells(words[2]).map(|c| (S, c)),
            copy_to: (words[1] == "copy").then(|| tool_cases::range(words[3])),
            unique: *words.last().unwrap() == "true",
        };
        let planned = book
            .advanced_filter_edits(S, &options)
            .map_err(|e| e.to_string())?;
        Ok(book.apply_batch(S, planned.edits).unwrap())
    }

    #[test]
    fn filters_as_excel_does() {
        let fixture = include_str!("../../tests/fixtures/advanced-filter.txt");
        assert_eq!(tool_cases::check(fixture, run), 77);
    }

    /// Copies all of A1:B4 to `to`.
    fn copy(book: &Book, to: &str) -> Result<AdvancedFilterEdits, AdvancedFilterError> {
        let options = AdvancedFilterOptions {
            list: (S, range("A1", "B4")),
            criteria: None,
            copy_to: Some(tool_cases::range(to)),
            unique: false,
        };
        book.advanced_filter_edits(S, &options)
    }

    fn list(more: &[(&str, &str)]) -> Book {
        let mut book = Book::new();
        let cells = [("A1", "N"), ("B1", "V"), ("A2", "a"), ("A3", "b")];
        for (at, input) in cells.iter().chain(more) {
            book.set_input(S, at.parse().unwrap(), input).unwrap();
        }
        book
    }

    #[test]
    fn numbers_are_copied_to_the_last_digit() {
        // F2 has B2's format, but only by what is typed.
        let mut book = list(&[
            ("B2", "5%"),
            ("B3", "=1/3"),
            ("B4", "=0.1+0.2"),
            ("F2", "7%"),
        ]);
        let edits = copy(&book, "E1").unwrap().edits;
        book.apply_batch(S, edits).unwrap();
        for (from, to) in [("B2", "F2"), ("B3", "F3"), ("B4", "F4")] {
            let value = |at: &str| book.get(S, at.parse().unwrap()).cloned();
            assert_eq!(value(from), value(to), "{to}");
        }
        assert_eq!(book.display(S, CellRef::new(1, 5)).as_deref(), Some("5%"));
    }

    #[test]
    fn merged_cells_under_a_copy_come_apart() {
        let mut book = list(&[("B2", "1"), ("B3", "2"), ("B4", "3")]);
        let merges = [range("E2", "F2"), range("E20", "F21"), range("H2", "I2")];
        for merged in merges {
            book.merge(S, merged).unwrap();
        }
        let edits = copy(&book, "E1").unwrap().edits;
        let undo = book.apply_batch(S, edits).unwrap();
        assert_eq!(book.merges(S), [merges[2]]);
        assert_eq!(book.display(S, CellRef::new(1, 5)).as_deref(), Some("1"));
        let redo = book.undo_batch(undo);
        assert_eq!(book.merges(S), merges);
        book.undo_batch(redo);
        assert_eq!(book.merges(S), [merges[2]]);
        // Rows given end the copy, and a merged cell partly in it stops it.
        assert!(copy(&book, "H5:I9").is_ok());
        assert_eq!(copy(&book, "I1"), Err(AdvancedFilterError::MergedCell));
    }

    #[test]
    fn records_past_the_last_row_are_left_out() {
        let mut book = list(&[("B2", "1"), ("B3", "2"), ("B4", "3")]);
        assert!(!copy(&book, "E1048573").unwrap().cut_short);
        let plan = copy(&book, "E1048574").unwrap();
        assert!(plan.cut_short);
        book.apply_batch(S, plan.edits).unwrap();
        let last = CellRef::new(MAX_ROWS - 1, 5);
        assert_eq!(book.display(S, last).as_deref(), Some("2"));
    }

    #[test]
    fn a_list_in_a_table_loses_its_buttons_and_gets_them_back() {
        let mut book = Book::new();
        for (at, input) in [
            ("A1", "N"),
            ("A2", "1"),
            ("A3", "2"),
            ("C1", "N"),
            ("C2", ">1"),
        ] {
            book.set_input(S, at.parse().unwrap(), input).unwrap();
        }
        let list = range("A1", "A3");
        let column = crate::TableColumn {
            name: "N".into(),
            ..Default::default()
        };
        let mut table = crate::Table::new(S, "T", list, vec![column]);
        table.filter = Some(crate::AutoFilter::new(list));
        book.add_table(table).unwrap();
        let undo = run(
            &mut book,
            "A1:A3",
            &["AdvancedFilter", "inplace", "C1:C2", "false"],
        );
        assert!(book.tables()[0].filter.is_none());
        assert!(book.is_row_hidden(S, 1));
        book.undo_batch(undo.unwrap());
        assert!(book.tables()[0].filter.is_some());
        assert!(!book.is_row_hidden(S, 1));
    }

    #[test]
    fn a_list_on_another_sheet_is_copied_with_its_looks() {
        let mut book = Book::new();
        let other = book.add_sheet(Some("My list"), None).unwrap();
        for (at, input) in [("A1", "N"), ("A2", "1"), ("A3", "2"), ("C2", "=A2>1")] {
            book.set_input(other, at.parse().unwrap(), input).unwrap();
        }
        let bold = StylePatch {
            bold: Some(true),
            ..Default::default()
        };
        book.set_style(other, range("A1", "A1"), bold);
        let options = AdvancedFilterOptions {
            list: (other, range("A1", "A3")),
            criteria: Some((other, range("C1", "C2"))),
            copy_to: Some(range("B2", "B2")),
            unique: false,
        };
        let planned = book.advanced_filter_edits(S, &options).unwrap();
        assert_eq!(planned.found, (1, 2));
        book.apply_batch(S, planned.edits).unwrap();
        assert_eq!(book.input(S, CellRef::new(2, 1)).as_deref(), Some("2"));
        assert!(book.style_at(S, CellRef::new(1, 1)).bold);
        assert!(!book.style_at(S, CellRef::new(2, 1)).bold);
        assert_eq!(
            book.name_formula(EXTRACT_NAME, Some(S)),
            Some("Sheet1!$B$2")
        );
        assert_eq!(book.advanced_filter(S), None);
        let in_place = AdvancedFilterOptions {
            copy_to: None,
            ..options
        };
        assert_eq!(
            book.advanced_filter_edits(S, &in_place),
            Err(AdvancedFilterError::OtherSheet)
        );
    }

    fn range(a: &str, b: &str) -> CellRange {
        CellRange::new(a.parse().unwrap(), b.parse().unwrap())
    }

    fn filtered() -> Book {
        let mut book = Book::new();
        book.set_advanced_filter(
            S,
            Some(AdvancedFilter {
                range: range("A1", "B6"),
                active: true,
            }),
        );
        book.set_row_hidden(S, 2, true);
        book.set_row_hidden(S, 4, true);
        // Hidden by hand, outside the list.
        book.set_row_hidden(S, 9, true);
        book
    }

    #[test]
    fn clearing_shows_the_lists_rows_and_remembers_the_list() {
        let mut book = filtered();
        let hidden = |book: &Book| book.hidden_rows(S).collect::<Vec<_>>();
        let undo = book.clear_advanced_filter(S).unwrap();
        assert_eq!(hidden(&book), [9]);
        assert_eq!(
            book.advanced_filter(S),
            Some(AdvancedFilter {
                range: range("A1", "B6"),
                active: false
            })
        );
        assert_eq!(book.clear_advanced_filter(S), None, "nothing to clear");
        let redo = book.undo_advanced_filter(undo).unwrap();
        assert_eq!(hidden(&book), [2, 4, 9]);
        assert!(book.advanced_filter(S).unwrap().active);
        book.undo_advanced_filter(redo);
        assert_eq!(hidden(&book), [9]);
    }

    #[test]
    fn the_list_follows_lines_and_gives_way_to_an_autofilter() {
        let mut book = filtered();
        let undo = book
            .edit_lines(S, LineEdit::insert(Axis::Rows, 0, 2))
            .unwrap();
        book.edit_lines(S, LineEdit::insert(Axis::Cols, 1, 1))
            .unwrap();
        assert_eq!(book.advanced_filter(S).unwrap().range, range("A3", "C8"));
        let gone = book
            .edit_lines(S, LineEdit::delete(Axis::Rows, 2, 6))
            .unwrap();
        assert_eq!(book.advanced_filter(S), None);
        book.undo_lines(gone);
        assert_eq!(book.advanced_filter(S).unwrap().range, range("A3", "C8"));
        let _ = undo;
        book.add_auto_filter(S, CellRange::new(CellRef::new(11, 0), CellRef::new(14, 1)));
        assert_eq!(book.advanced_filter(S), None);
    }
}
