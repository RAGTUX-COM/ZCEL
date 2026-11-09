//! SUBTOTAL and AGGREGATE: the common aggregates over a range, leaving
//! out hidden rows, cells holding other subtotals, and (for AGGREGATE)
//! errors, as the function number and options ask.

use super::array::{Area, Array};
use super::{Arg, Eval, Result, Value};
use crate::{CellError, CellValue, SheetId};

/// The function a SUBTOTAL or AGGREGATE number stands for.
fn function_named(number: i64) -> Option<&'static str> {
    Some(match number {
        1 => "AVERAGE",
        2 => "COUNT",
        3 => "COUNTA",
        4 => "MAX",
        5 => "MIN",
        6 => "PRODUCT",
        7 => "STDEV.S",
        8 => "STDEV.P",
        9 => "SUM",
        10 => "VAR.S",
        11 => "VAR.P",
        12 => "MEDIAN",
        13 => "MODE.SNGL",
        14 => "LARGE",
        15 => "SMALL",
        16 => "PERCENTILE.INC",
        17 => "QUARTILE.INC",
        18 => "PERCENTILE.EXC",
        19 => "QUARTILE.EXC",
        _ => return None,
    })
}

/// What an aggregate leaves out of the cells it reads.
#[derive(Debug, Clone, Copy)]
struct Leave {
    hidden_rows: bool,
    errors: bool,
    nested: bool,
}

impl Eval<'_> {
    /// Whether the cell holds a SUBTOTAL or AGGREGATE formula, which
    /// aggregates over it skip so totals are not counted twice.
    fn is_nested_total(&self, sheet: SheetId, at: crate::CellRef) -> bool {
        self.cells.formula_text(sheet, at).is_some_and(|text| {
            let upper = text.to_ascii_uppercase();
            upper.contains("SUBTOTAL(") || upper.contains("AGGREGATE(")
        })
    }

    /// The values of `arg` an aggregate keeps, as one column.
    fn kept_values(&self, arg: &Arg, leave: Leave) -> Result<Vec<Value>> {
        let mut out = Vec::new();
        match arg {
            Arg::Union(areas) => {
                for (sheet, r) in areas {
                    out.extend(self.kept_values(&Arg::Range(*sheet, *r), leave)?);
                }
            }
            Arg::Range(sheet, range) => {
                let mut error = None;
                self.cells.for_each_cell(*sheet, *range, &mut |at, v| {
                    if leave.hidden_rows && self.cells.is_row_hidden(*sheet, at.row) {
                        return;
                    }
                    if leave.nested && self.is_nested_total(*sheet, at) {
                        return;
                    }
                    match v {
                        CellValue::Error(e) if leave.errors => {
                            let _ = e;
                        }
                        CellValue::Error(e) => {
                            error.get_or_insert(*e);
                        }
                        v => out.push(Value::from(Some(v))),
                    }
                });
                if let Some(e) = error {
                    return Err(e);
                }
            }
            Arg::Value(Value::Array(a)) => {
                for v in a.values() {
                    match v {
                        Value::Error(_) if leave.errors => {}
                        Value::Blank => {}
                        v => out.push(v.clone()),
                    }
                }
            }
            Arg::Value(Value::Error(e)) if leave.errors => {
                let _ = e;
            }
            Arg::Value(v) => out.push(v.clone()),
        }
        Ok(out)
    }

    /// SUBTOTAL(function_num, ref1, ...): functions 1-11 and 101-111; both
    /// skip hidden rows (a file cannot tell rows hidden by a filter from
    /// rows hidden by hand, and Excel treats them alike when it opens one)
    /// and cells holding other subtotals.
    pub(super) fn subtotal(&self, args: &[Arg]) -> Result<Value> {
        let number = self.arg_scalar(&args[0]).to_number()?.trunc() as i64;
        let base = match number {
            1..=11 => number,
            101..=111 => number - 100,
            _ => return Err(CellError::Value),
        };
        let name = function_named(base).ok_or(CellError::Value)?;
        let leave = Leave {
            hidden_rows: true,
            errors: false,
            nested: true,
        };
        // Hiding or showing rows changes the result without touching any
        // cell it reads, so it is recomputed on every change.
        self.volatile.set(true);
        let mut values = Vec::new();
        for arg in &args[1..] {
            if !matches!(arg, Arg::Range(..) | Arg::Union(_)) {
                return Err(CellError::Value);
            }
            values.extend(self.kept_values(arg, leave)?);
        }
        self.apply_to_values(name, values, &[])
    }

    /// AGGREGATE(function_num, options, ref1, ...) and its array form
    /// AGGREGATE(function_num, options, array, k) for functions 14-19.
    pub(super) fn aggregate(&self, args: &[Arg]) -> Result<Value> {
        let number = self.arg_scalar(&args[0]).to_number()?.trunc() as i64;
        let name = function_named(number).ok_or(CellError::Value)?;
        let options = self.opt_number(args, 1, 0.)?.trunc() as i64;
        if !(0..=7).contains(&options) {
            return Err(CellError::Value);
        }
        // Bit 0 skips hidden rows, bit 1 errors, bit 2 keeps nested totals.
        let leave = Leave {
            hidden_rows: options & 1 != 0,
            errors: options & 2 != 0,
            nested: options & 4 == 0,
        };
        if leave.hidden_rows {
            self.volatile.set(true);
        }
        let mut values = Vec::new();
        let rest = &args[2..];
        if number >= 14 {
            // One array or reference, then k.
            let (array, k) = (
                rest.first().ok_or(CellError::Value)?,
                rest.get(1).ok_or(CellError::Value)?,
            );
            values.extend(self.kept_values(array, leave)?);
            return self.apply_to_values(name, values, std::slice::from_ref(k));
        }
        for arg in rest {
            values.extend(self.kept_values(arg, leave)?);
        }
        self.apply_to_values(name, values, &[])
    }

    /// Runs the named aggregate over the kept values, with `extra`
    /// arguments (such as k) after them.
    fn apply_to_values(&self, name: &str, values: Vec<Value>, extra: &[Arg]) -> Result<Value> {
        let n = values.len() as u32;
        let column = Array::build(n.max(1), 1, |r, _| {
            values.get(r as usize).cloned().unwrap_or(Value::Blank)
        })?;
        let mut args = vec![Arg::Value(Value::Array(std::rc::Rc::new(column)))];
        args.extend(extra.iter().cloned());
        let _ = Area::Array; // the array stands in for the range
        self.apply(name, &args)
    }
}
