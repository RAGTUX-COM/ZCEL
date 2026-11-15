//! The database functions: DSUM, DAVERAGE, DCOUNT, DCOUNTA, DGET, DMAX,
//! DMIN, DPRODUCT, DSTDEV, DSTDEVP, DVAR and DVARP, over the rows of a
//! table (first row headings) that pass a criteria block (first row the
//! column headings, each row below a set of conditions that must all
//! hold; any row holding makes a record pass).

use super::array::Array;
use super::criteria::{Criterion, has_wildcards};
use super::index::fewest;
use super::{Arg, Eval, Result, Value};
use crate::{CellError, CellRange, CellRef, CellValue, SheetId};

impl Eval<'_> {
    /// The headings of a range's first row, lower-cased, by column offset.
    fn headings(&self, sheet: SheetId, range: CellRange) -> Vec<String> {
        (range.start.col..=range.end.col)
            .map(|col| {
                self.cells
                    .value(sheet, CellRef::new(range.start.row, col))
                    .map(|v| v.to_string().trim().to_lowercase())
                    .unwrap_or_default()
            })
            .collect()
    }

    /// The records (0-based, below the headings) that can pass some row
    /// of tests, in order, found with lookup indexes over the table's
    /// columns: for each row, the cells its test passing fewest passes.
    /// `None` when a row has no test an index can answer, and every
    /// record has to be tried.
    fn records(
        &self,
        sheet: SheetId,
        table: CellRange,
        rows_of_tests: &[Vec<(u32, Criterion)>],
    ) -> Option<Vec<u32>> {
        let mut found: Vec<u32> = Vec::new();
        for tests in rows_of_tests {
            let indexes: Vec<_> = tests
                .iter()
                .filter(|(_, c)| c.indexable(false))
                .filter_map(|(col, c)| {
                    let col = table.start.col + col;
                    let column = CellRange::new(
                        CellRef::new(table.start.row + 1, col),
                        CellRef::new(table.end.row, col),
                    );
                    Some((self.range_index(sheet, column)?, c))
                })
                .collect();
            let selections = indexes
                .iter()
                .filter_map(|(index, c)| Some(((), index.select(self.cells, c)?)))
                .collect();
            let ((), selection) = fewest(selections, self.cells)?;
            found.extend(selection.positions(self.cells));
        }
        if rows_of_tests.len() > 1 {
            found.sort_unstable();
            found.dedup();
        }
        Some(found)
    }

    pub(super) fn database(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let (sheet, table) = self.range_arg(&args[0])?;
        let (criteria_sheet, criteria) = self.range_arg(&args[2])?;
        if table.rows() < 2 || criteria.rows() < 2 {
            return Err(CellError::Value);
        }
        let headings = self.headings(sheet, table);
        // The field: a heading, a 1-based column number, or none for the
        // counting functions, which then count whole records.
        let field: Option<u32> = match self.arg_scalar(&args[1]) {
            Value::Blank => None,
            Value::Number(n) => {
                if n < 1. || n > f64::from(table.cols()) {
                    return Err(CellError::Value);
                }
                Some(n.trunc() as u32 - 1)
            }
            Value::Text(t) => Some(
                headings
                    .iter()
                    .position(|h| *h == t.trim().to_lowercase())
                    .ok_or(CellError::Value)? as u32,
            ),
            Value::Error(e) => return Err(e),
            _ => return Err(CellError::Value),
        };
        if field.is_none() && !matches!(name, "DCOUNT" | "DCOUNTA") {
            return Err(CellError::Value);
        }
        // The criteria: for each row below the headings, the tests on
        // the table's columns.
        let criteria_headings = self.headings(criteria_sheet, criteria);
        let mut rows_of_tests: Vec<Vec<(u32, Criterion)>> = Vec::new();
        for row in criteria.start.row + 1..=criteria.end.row {
            let mut tests = Vec::new();
            for (i, heading) in criteria_headings.iter().enumerate() {
                let at = CellRef::new(row, criteria.start.col + i as u32);
                let Some(cell) = self.cells.value(criteria_sheet, at) else {
                    continue;
                };
                let Some(col) = headings.iter().position(|h| h == heading) else {
                    // A heading the table lacks (a computed criterion) is
                    // not read here.
                    continue;
                };
                let criterion = match cell {
                    CellValue::Number(n) => Criterion::equal_number(*n),
                    CellValue::Bool(b) => Criterion::equal_bool(*b),
                    CellValue::Error(e) => return Err(*e),
                    CellValue::Text(t) => {
                        let bare = !t.starts_with(['<', '>', '=']) && !has_wildcards(t);
                        // Bare text matches the start of a cell's text.
                        if bare && !t.is_empty() {
                            Criterion::parse(&format!("{t}*"))
                        } else {
                            Criterion::parse(t)
                        }
                    }
                };
                tests.push((col as u32, criterion));
            }
            rows_of_tests.push(tests);
        }
        // The values of the field in the records that pass.
        let mut values: Vec<Value> = Vec::new();
        let first = table.start.row + 1;
        let rows: Box<dyn Iterator<Item = u32>> = match self.records(sheet, table, &rows_of_tests) {
            Some(found) => Box::new(found.into_iter().map(|p| first + p)),
            None => Box::new(first..=table.end.row),
        };
        for row in rows {
            let passes = rows_of_tests.iter().any(|tests| {
                tests.iter().all(|(col, c)| {
                    c.matches(
                        self.cells
                            .value(sheet, CellRef::new(row, table.start.col + col)),
                    )
                })
            });
            if !passes {
                continue;
            }
            match field {
                Some(col) => {
                    values.push(Value::from(
                        self.cells
                            .value(sheet, CellRef::new(row, table.start.col + col)),
                    ));
                }
                // Counting records: every one counts as a number.
                None => values.push(Value::Number(1.)),
            }
        }
        match name {
            "DGET" => {
                let mut found = values.into_iter().filter(|v| *v != Value::Blank);
                let first = found.next().ok_or(CellError::Value)?;
                if found.next().is_some() {
                    return Err(CellError::Num);
                }
                return Ok(first);
            }
            "DCOUNTA" => {
                return Ok(Value::Number(
                    values.iter().filter(|v| **v != Value::Blank).count() as f64,
                ));
            }
            _ => {}
        }
        let function = match name {
            "DSUM" => "SUM",
            "DAVERAGE" => "AVERAGE",
            "DCOUNT" => "COUNT",
            "DMAX" => "MAX",
            "DMIN" => "MIN",
            "DPRODUCT" => "PRODUCT",
            "DSTDEV" => "STDEV.S",
            "DSTDEVP" => "STDEV.P",
            "DVAR" => "VAR.S",
            "DVARP" => "VAR.P",
            _ => return Err(CellError::Name),
        };
        let n = values.len() as u32;
        let column = Array::build(n.max(1), 1, |r, _| {
            values.get(r as usize).cloned().unwrap_or(Value::Blank)
        })?;
        self.apply(
            function,
            &[Arg::Value(Value::Array(std::rc::Rc::new(column)))],
        )
    }
}
