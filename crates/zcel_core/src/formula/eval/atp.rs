//! Functions that came to Excel from the Analysis ToolPak and keep its
//! argument rules: FACTDOUBLE, MULTINOMIAL, AMORDEGRC, AMORLINC and the
//! Bessel functions. Such a function takes a number or text that reads as
//! one, refuses a logical value and a range of several cells with
//! `#VALUE!`, and is applied to each value of an array constant.

use super::{Arg, Eval, Result, Value};
use crate::CellError;

/// The largest argument of FACTDOUBLE whose result is a number.
const MAX_DOUBLE_FACTORIAL: f64 = 300.;

/// The largest sum MULTINOMIAL takes: Excel computes its factorial.
const MAX_FACTORIAL: f64 = 170.;

/// `n!!`: the product of every second whole number from `n` down.
fn double_factorial(n: f64) -> f64 {
    let mut product = 1.;
    let mut k = n;
    while k > 1. {
        product *= k;
        k -= 2.;
    }
    product
}

impl Eval<'_> {
    /// One number as the add-in's functions read an argument.
    pub(super) fn atp_number(&self, arg: &Arg) -> Result<f64> {
        match self.arg_scalar(arg) {
            Value::Bool(_) => Err(CellError::Value),
            v => v.to_number(),
        }
    }

    pub(super) fn atp(&self, name: &str, args: &[Arg]) -> Result<Value> {
        if name == "MULTINOMIAL" {
            return self.multinomial(args);
        }
        // Each value of an array constant gives a result; a range does not.
        let arrays: Vec<usize> = (0..args.len())
            .filter(|&i| matches!(args[i], Arg::Value(Value::Array(_))))
            .collect();
        if !arrays.is_empty() {
            return Ok(self.lift(name, args, &arrays));
        }
        let num = |i: usize| self.atp_number(&args[i]);
        Ok(Value::number(match name {
            "FACTDOUBLE" => {
                // Excel takes -1 and what lies between it and 0 as 0.
                let n = num(0)?;
                if n < -1. || n.trunc() > MAX_DOUBLE_FACTORIAL {
                    return Err(CellError::Num);
                }
                double_factorial(n.trunc())
            }
            _ => return Err(CellError::Name),
        }))
    }

    /// MULTINOMIAL: the factorial of the sum of the numbers over the
    /// product of their factorials. Text that reads as a number counts in
    /// a range too, empty cells are passed over, and a logical value
    /// anywhere is `#VALUE!`.
    fn multinomial(&self, args: &[Arg]) -> Result<Value> {
        let mut numbers = Vec::new();
        // Empty cells named one by one, and arguments left out.
        let (mut empty_cells, mut omitted) = (false, false);
        let mut negative = false;
        let mut take = |v: Value| -> Result<()> {
            match v {
                Value::Blank => Ok(()),
                Value::Bool(_) => Err(CellError::Value),
                v => {
                    let n = v.to_number()?;
                    negative |= n < 0.;
                    numbers.push(n.trunc());
                    Ok(())
                }
            }
        };
        for arg in args {
            match arg {
                Arg::Value(Value::Blank) => omitted = true,
                Arg::Value(Value::Array(a)) => {
                    for v in a.values() {
                        take(v.clone())?;
                    }
                }
                Arg::Value(v) => take(v.clone())?,
                Arg::Range(sheet, r) if r.is_single() => {
                    let v: Value = self.cells.value(*sheet, r.start).into();
                    empty_cells |= v == Value::Blank;
                    take(v)?;
                }
                Arg::Range(sheet, r) => {
                    let mut result = Ok(());
                    self.cells.for_each_in(*sheet, *r, &mut |v| {
                        if result.is_ok() {
                            result = take(Some(v).into());
                        }
                    });
                    result?;
                }
                Arg::Union(_) => return Err(CellError::Value),
            }
        }
        if numbers.is_empty() && empty_cells {
            return Err(CellError::Value);
        }
        if numbers.is_empty() && omitted {
            return Err(CellError::NA);
        }
        if negative || numbers.iter().sum::<f64>() > MAX_FACTORIAL {
            return Err(CellError::Num);
        }
        // A product of binomial coefficients, each a whole number, so the
        // result is exact as long as it fits in 53 bits.
        let (mut total, mut result) = (0., 1f64);
        for n in numbers {
            for i in 1..=n as u32 {
                total += 1.;
                result = result * total / f64::from(i);
            }
        }
        Ok(Value::number(result.round()))
    }
}
