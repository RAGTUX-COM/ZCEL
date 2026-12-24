//! The database functions: DSUM, DAVERAGE, DCOUNT, DCOUNTA, DGET, DMAX,
//! DMIN, DPRODUCT, DSTDEV, DSTDEVP, DVAR and DVARP, over the rows of a
//! table (first row headings) that pass a range of criteria, read as the
//! Advanced Filter reads its (`list_criteria.rs`).

use super::array::Array;
use super::criteria::Criterion;
use super::index::fewest;
use super::list_criteria::{ListCriteria, list_headings};
use super::{Arg, Eval, Result, Value};
use crate::{CellError, CellRange, CellRef, MAX_ROWS, SheetId};

impl Eval<'_> {
    /// The records (0-based, below the headings) that can pass some row
    /// of tests, in order, found with lookup indexes over the table's
    /// columns: for each row, the cells its test passing fewest passes.
    /// `None` when a row has no test an index can answer, and every
    /// record has to be tried.
    fn records(
        &self,
        sheet: SheetId,
        table: CellRange,
        rows_of_tests: &[Vec<(u32, &Criterion)>],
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
        // Arrays give a result for each of their values.
        let array = |arg: &Arg| matches!(arg, Arg::Value(Value::Array(_)));
        let spread: Vec<usize> = (0..args.len()).filter(|&i| array(&args[i])).collect();
        if !spread.is_empty() {
            return Ok(self.lift(name, args, &spread));
        }
        let (sheet, mut table) = self.range_arg(&args[0])?;
        let criteria = self.range_arg(&args[2])?;
        if table.rows() < 2 || criteria.1.rows() < 2 {
            return Err(CellError::Value);
        }
        let headings = list_headings(self.cells, sheet, table);
        // The field: a heading, a 1-based column number, or left out for
        // the counting functions, which then count whole records.
        let given = match &args[1] {
            Arg::Value(Value::Blank) => None,
            Arg::Value(Value::Error(e)) => return Err(*e),
            Arg::Value(value) => Some(value.clone()),
            Arg::Range(sheet, range) if range.is_single() => {
                match Value::from(self.cells.value(*sheet, range.start)) {
                    Value::Blank | Value::Error(_) => return Err(CellError::Value),
                    value => Some(value),
                }
            }
            Arg::Range(..) | Arg::Union(_) => return Err(CellError::Value),
        };
        let field: Option<u32> = match given {
            None if matches!(name, "DCOUNT" | "DCOUNTA") => None,
            None => return Err(CellError::Value),
            Some(Value::Text(t)) => {
                let heading = t.to_lowercase();
                let at = headings.iter().position(|h| *h == heading && !h.is_empty());
                Some(at.ok_or(CellError::Value)? as u32)
            }
            Some(value) => {
                let n = value.to_number()?.trunc();
                if n < 1. || n > f64::from(table.cols()) {
                    return Err(CellError::Value);
                }
                Some(n as u32 - 1)
            }
        };
        // Whole columns mean their filled part.
        if table.end.row == MAX_ROWS - 1 {
            let mut last = table.start.row + 1;
            let below = CellRange::new(CellRef::new(last, table.start.col), table.end);
            self.cells
                .for_each_cell(sheet, below, &mut |at, _| last = last.max(at.row));
            table.end.row = last;
        }
        let criteria = ListCriteria::read(self.cells, (sheet, table), &headings, criteria);
        for (sheet, range) in criteria.reads(self.cells) {
            self.reads.borrow_mut().push((sheet, range));
        }
        // The values of the field in the records that pass.
        let mut values: Vec<Value> = Vec::new();
        let first = table.start.row + 1;
        let tests = criteria.column_tests();
        let rows: Box<dyn Iterator<Item = u32>> = match self.records(sheet, table, &tests) {
            Some(found) => Box::new(found.into_iter().map(|p| first + p)),
            None => Box::new(first..=table.end.row),
        };
        for row in rows {
            if !criteria.passes(self.cells, row) {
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
