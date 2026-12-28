//! A range of criteria over the records of a list, as the database
//! functions and the Advanced Filter take it: headings in its first row;
//! the tests of a row must all hold, and any row holding passes a record.
//! Under a heading of the list a cell tests that column; under any other,
//! or none, it is a computed test, a formula written for the list's first
//! record: its references whose row is relative read the list's records,
//! and all others the criteria's sheet.

use super::criteria::Criterion;
use super::{CellSource, evaluate_cell, spend};
use crate::formula::{RelativeFormula, replace_names};
use crate::{CellRange, CellRef, CellValue, SheetId};

/// One cell of the criteria.
#[derive(Debug)]
enum Test {
    /// A test of a column of the list, by its offset.
    Column(u32, Criterion),
    /// A computed test, written for the first record, and the cell it is
    /// in.
    Formula(RelativeFormula, CellRef),
    /// The same answer for every record.
    Constant(bool),
}

/// The criteria read for one list.
#[derive(Debug)]
pub(crate) struct ListCriteria {
    list_sheet: SheetId,
    list: CellRange,
    /// The sheet the criteria are on.
    sheet: SheetId,
    rows: Vec<Vec<Test>>,
}

/// The lower-cased headings of a range's first row, by column.
pub(crate) fn list_headings(
    cells: &dyn CellSource,
    sheet: SheetId,
    range: CellRange,
) -> Vec<String> {
    (range.start.col..=range.end.col)
        .map(|col| {
            cells
                .value(sheet, CellRef::new(range.start.row, col))
                .map(|v| v.to_string().to_lowercase())
                .unwrap_or_default()
        })
        .collect()
}

/// Whether a computed test's answer lets a record pass.
fn passes(answer: Option<&CellValue>) -> bool {
    match answer {
        Some(CellValue::Number(n)) => *n != 0.,
        Some(CellValue::Bool(b)) => *b,
        Some(CellValue::Text(t)) => t.eq_ignore_ascii_case("TRUE"),
        _ => false,
    }
}

impl ListCriteria {
    /// The tests of `criteria` for the records of `list` under `headings`.
    /// A range of headings alone lets every record pass.
    pub fn read(
        cells: &dyn CellSource,
        (list_sheet, list): (SheetId, CellRange),
        headings: &[String],
        (sheet, criteria): (SheetId, CellRange),
    ) -> Self {
        let first = CellRef::new(list.start.row + 1, list.start.col);
        // Below the last filled row the rows are all empty: one stands for
        // them all.
        let mut used = criteria.start.row;
        if criteria.start.row < criteria.end.row {
            let below = CellRef::new(criteria.start.row + 1, criteria.start.col);
            let below = CellRange::new(below, criteria.end);
            cells.for_each_cell(sheet, below, &mut |at, _| used = used.max(at.row));
        }
        let end = criteria.end.row.min(used + 1);
        let names = list_headings(cells, sheet, criteria);
        let test = |at: CellRef, name: &str| {
            let value = cells.value(sheet, at);
            let column = headings.iter().position(|h| h == name);
            if let Some(column) = column.filter(|_| !name.is_empty()) {
                return Some(Test::Column(
                    column as u32,
                    Criterion::of_cell(value?, cells.date_system()),
                ));
            }
            let Some(input) = cells.formula_text(sheet, at) else {
                return Some(Test::Constant(passes(Some(value?))));
            };
            // A heading in the formula is the record's cell under it.
            let text = replace_names(input.trim_start_matches('='), |name| {
                let column = headings.iter().position(|h| *h == name.to_lowercase())?;
                let defined = cells.name(sheet, name, None).is_some();
                (!defined && name.parse::<CellRef>().is_err())
                    .then(|| CellRef::new(first.row, list.start.col + column as u32).to_string())
            });
            Some(Test::Formula(RelativeFormula::new(cells, &text, first), at))
        };
        let rows = (criteria.start.row + 1..=end)
            .map(|row| {
                (criteria.start.col..)
                    .zip(&names)
                    .filter_map(|(col, name)| test(CellRef::new(row, col), name))
                    .collect()
            })
            .collect();
        Self {
            list_sheet,
            list,
            sheet,
            rows,
        }
    }

    /// The list's cells below its headings.
    fn records(&self) -> (SheetId, CellRange) {
        let start = CellRef::new(self.list.start.row + 1, self.list.start.col);
        (self.list_sheet, CellRange::new(start, self.list.end))
    }

    /// Whether the record on `row` of the list's sheet passes.
    pub fn passes(&self, cells: &dyn CellSource, row: u32) -> bool {
        let holds = |test: &Test| match test {
            _ if !spend(32) => false,
            Test::Column(col, c) => {
                let at = CellRef::new(row, self.list.start.col + col);
                c.matches(cells.value(self.list_sheet, at))
            }
            Test::Formula(f, cell) => {
                let at = CellRef::new(row, self.list.start.col);
                // ROW() in it is the criteria's row, whichever the record.
                let value = f
                    .for_record(cells, at, self.records())
                    .map(|e| evaluate_cell(&e, cells, self.sheet, *cell).value);
                passes(value.as_ref())
            }
            Test::Constant(passes) => *passes,
        };
        self.rows.is_empty() || self.rows.iter().any(|all| all.iter().all(holds))
    }

    /// The tests of the list's columns, by offset, in each row of the
    /// criteria that a record can pass.
    pub(super) fn column_tests(&self) -> Vec<Vec<(u32, &Criterion)>> {
        self.rows
            .iter()
            .filter(|row| !row.iter().any(|t| matches!(t, Test::Constant(false))))
            .map(|row| {
                row.iter()
                    .filter_map(|test| match test {
                        Test::Column(col, c) => Some((*col, c)),
                        Test::Formula(..) | Test::Constant(_) => None,
                    })
                    .collect()
            })
            .collect()
    }

    /// The cells the computed tests read, over all records.
    pub(super) fn reads(&self, cells: &dyn CellSource) -> Vec<(SheetId, CellRange)> {
        let mut out = Vec::new();
        let col = self.list.start.col;
        let ends = [self.list.start.row + 1, self.list.end.row].map(|row| CellRef::new(row, col));
        for test in self.rows.iter().flatten() {
            let Test::Formula(f, _) = test else {
                continue;
            };
            let [first, last] = ends.map(|at| {
                let read = f.for_record(cells, at, self.records());
                read.map(|e| e.references())
            });
            let (Some(first), Some(last)) = (first, last) else {
                continue;
            };
            for ((sheet, a), (_, b)) in first.into_iter().zip(last) {
                let start = CellRef::new(a.start.row.min(b.start.row), a.start.col);
                let end = CellRef::new(a.end.row.max(b.end.row), a.end.col);
                out.push((sheet.unwrap_or(self.sheet), CellRange::new(start, end)));
            }
        }
        out
    }
}
