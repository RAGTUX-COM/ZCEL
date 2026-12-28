//! Functions that came to Excel from the Analysis ToolPak and keep its
//! argument rules: FACTDOUBLE, MULTINOMIAL, AMORDEGRC, AMORLINC and the
//! Bessel functions. Such a function takes a number or text that reads as
//! one, refuses a logical value and a range of several cells with
//! `#VALUE!`, and is applied to each value of an array constant.

use super::dates::{is_leap, year_fraction};
use super::{Arg, Eval, MAX_DATE, Result, Value};
use crate::CellError;
use crate::format::serial_to_datetime;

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

/// The serial of a date with 29 February taken for the 28th, as the
/// depreciation functions count days.
fn without_leap_day(serial: f64) -> f64 {
    match serial_to_datetime(serial) {
        Some(d) if d.month == 2 && d.day == 29 => serial - 1.,
        _ => serial,
    }
}

/// The part of a year from the day an asset was bought to the end of its
/// first period, as AMORDEGRC and AMORLINC measure it. On the 30/360
/// bases it is YEARFRAC's. On the others Excel counts 29 February as the
/// 28th and divides by the length of the year the asset was bought in
/// (basis 1) or by 365 (basis 3), which YEARFRAC does not.
fn first_period(bought: f64, end: f64, basis: i64) -> Result<f64> {
    if matches!(basis, 0 | 4) {
        return year_fraction(bought, end, basis);
    }
    let days = without_leap_day(end) - without_leap_day(bought);
    let year = serial_to_datetime(bought).ok_or(CellError::Num)?.year;
    Ok(days
        / if basis == 1 && is_leap(year) {
            366.
        } else {
            365.
        })
}

/// AMORDEGRC (`degressive`) and AMORLINC: the depreciation of an asset
/// in one accounting period under the French system, the first period
/// counted from the day it was bought to the period's end.
///
/// Microsoft documents neither function's arithmetic; this is what
/// Excel's results show (`tests/oracle/amor.txt`). An asset bought on
/// the last day of its first period depreciates a whole period in it.
/// For a period between 0 and 1 Excel's AMORDEGRC returns whatever its
/// last call left behind; here it is the first period's amount.
fn amortization(
    degressive: bool,
    cost: f64,
    (bought, first_end): (f64, f64),
    salvage: f64,
    period: f64,
    rate: f64,
    basis: f64,
) -> Result<f64> {
    if cost <= 0.
        || salvage < 0.
        || salvage > cost
        || period < 0.
        || rate <= 0.
        || bought < 0.
        || bought > first_end
        || first_end > MAX_DATE
        || !matches!(basis as i64, 0 | 1 | 3 | 4)
    {
        return Err(CellError::Num);
    }
    let whole_period = period.trunc();
    let first = first_period(bought, first_end, basis as i64)?;
    let to_write_off = cost - salvage;
    // AMORLINC takes only a period of exactly 0 for the first one; any
    // other below 1 is the first full period.
    if !degressive {
        let full = cost * rate;
        let first = if first == 0. { full } else { first * full };
        if first >= to_write_off {
            return Ok(if period == 0. { to_write_off } else { 0. });
        }
        let whole_periods = ((to_write_off - first) / full).trunc();
        return Ok(if period == 0. {
            first
        } else if whole_period <= whole_periods {
            full
        } else if whole_period == whole_periods + 1. {
            to_write_off - full * whole_periods - first
        } else {
            0.
        });
    }
    let period = whole_period;
    // An asset written off within two years is refused; the coefficient
    // goes by the years of its life, counted whole.
    let life = 1. / rate;
    if life <= 2. {
        return Err(CellError::Num);
    }
    let years = life.ceil();
    let coefficient = if years < 5. {
        1.5
    } else if years <= 6. {
        2.
    } else {
        2.5
    };
    let rate = rate * coefficient;
    if cost == salvage || period > years {
        return Ok(0.);
    }
    // Only the first period's amount is rounded before it is taken off
    // the value; later ones are rounded as they are returned.
    let mut amount = if first == 0. {
        (rate * cost).round()
    } else {
        (first * rate * cost).round()
    };
    let mut value = cost - amount;
    if value < salvage {
        amount = to_write_off.round();
        value = cost - amount;
    }
    if period == 0. {
        return Ok(amount);
    }
    // The last two periods share what is left then, half each. With no
    // first period to count, they come a period sooner.
    let halves_from = years - 2. - if first == 0. { 1. } else { 0. };
    let mut n = 1.;
    while n <= period {
        if !super::spend(4) {
            return Err(CellError::Num);
        }
        if value < salvage {
            return Ok(0.);
        }
        if n == halves_from {
            let half = value * 0.5;
            let within = period == n || (period == n + 1. && value - half >= salvage);
            return Ok(if within { half.round() } else { 0. });
        }
        let amount = value * rate;
        if n == period {
            return Ok(amount.round());
        }
        value -= amount;
        n += 1.;
    }
    Ok(0.)
}

impl Eval<'_> {
    /// One number as the add-in's functions read an argument.
    pub(super) fn atp_number(&self, arg: &Arg) -> Result<f64> {
        match self.arg_scalar(arg) {
            Value::Bool(_) => Err(CellError::Value),
            // An argument left empty, where an empty cell is 0.
            Value::Blank if matches!(arg, Arg::Value(_)) => Err(CellError::NA),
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
            "BESSELJ" | "BESSELY" | "BESSELI" | "BESSELK" => {
                let (x, order) = (num(0)?, num(1)?);
                let kind = name.chars().last().unwrap_or('J');
                super::bessel::bessel(kind, x, order).ok_or(CellError::Num)?
            }
            "AMORDEGRC" | "AMORLINC" => {
                let (cost, bought, first_end) = (num(0)?, num(1)?, num(2)?);
                let (salvage, period, rate) = (num(3)?, num(4)?, num(5)?);
                let basis = match args.get(6) {
                    Some(Arg::Value(Value::Blank)) | None => 0.,
                    Some(a) => self.atp_number(a)?.trunc(),
                };
                return amortization(
                    name == "AMORDEGRC",
                    cost,
                    (
                        self.to_1900(bought).floor(),
                        self.to_1900(first_end).floor(),
                    ),
                    salvage,
                    period,
                    rate,
                    basis,
                )
                .map(Value::number);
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
