//! Financial functions: loans and annuities (PMT, PPMT, IPMT, PV, FV, NPER,
//! RATE), cash flows (NPV, XNPV, IRR, XIRR) and depreciation (SLN, DB,
//! DDB). Money paid out is negative and money received positive.

use super::{Arg, Eval, Result, Value};
use crate::{CellError, CellValue};

/// The future value of `pv` and `n` payments of `pmt` at `rate`, paid at
/// the end of each period or, with `due`, at the start.
fn fv(rate: f64, n: f64, pmt: f64, pv: f64, due: bool) -> f64 {
    if rate == 0. {
        return -(pv + pmt * n);
    }
    let (growth, gained) = growth(rate, n);
    let due = if due { 1. + rate } else { 1. };
    -(pv * growth + pmt * due * gained / rate)
}

/// `(1 + rate)^n` and that less 1, accurately for rates near zero.
fn growth(rate: f64, n: f64) -> (f64, f64) {
    if rate <= -1. {
        let g = (1. + rate).powf(n);
        return (g, g - 1.);
    }
    let log = n * rate.ln_1p();
    (log.exp(), log.exp_m1())
}

/// The payment that turns `pv` into `fv` over `n` periods.
pub(super) fn pmt(rate: f64, n: f64, pv: f64, fv: f64, due: bool) -> f64 {
    if rate == 0. {
        return -(pv + fv) / n;
    }
    let (growth, gained) = growth(rate, n);
    let due = if due { 1. + rate } else { 1. };
    -(rate * (fv + pv * growth)) / (due * gained)
}

/// The interest part of payment `per`.
pub(super) fn ipmt(rate: f64, per: f64, n: f64, pv: f64, fv_: f64, due: bool) -> f64 {
    let payment = pmt(rate, n, pv, fv_, due);
    let interest = if per == 1. {
        if due { 0. } else { -pv }
    } else if due {
        fv(rate, per - 2., payment, pv, true) - payment
    } else {
        fv(rate, per - 1., payment, pv, false)
    };
    interest * rate
}

/// Newton's method from `guess`, giving up as Excel does when it does not
/// settle; `f` returns the value and its derivative.
fn solve(guess: f64, f: impl Fn(f64) -> (f64, f64)) -> Result<f64> {
    let mut x = guess;
    for _ in 0..100 {
        let (y, slope) = f(x);
        if !y.is_finite() || !slope.is_finite() || slope == 0. {
            return Err(CellError::Num);
        }
        let next = x - y / slope;
        // A step that small only counts where the function is near zero.
        if (next - x).abs() < 1e-10 {
            return if f(next).0.abs() < 1e-6 {
                Ok(next)
            } else {
                Err(CellError::Num)
            };
        }
        x = next;
    }
    Err(CellError::Num)
}

impl Eval<'_> {
    /// The numbers of a range or array argument as a list, in order; cash
    /// flow functions skip text, booleans and blanks in ranges.
    fn flows(&self, arg: &Arg) -> Result<Vec<f64>> {
        let mut out = Vec::new();
        match arg {
            Arg::Value(Value::Array(_)) => {
                self.numbers(std::slice::from_ref(arg), |n| out.push(n))?
            }
            Arg::Value(v) => out.push(v.to_number()?),
            Arg::Range(..) | Arg::Union(_) => {
                self.numbers(std::slice::from_ref(arg), |n| out.push(n))?
            }
        }
        Ok(out)
    }

    /// Every cell of a range or array argument as a number, for the dated
    /// cash flows of XNPV and XIRR, which reject anything else.
    fn dense_numbers(&self, arg: &Arg) -> Result<Vec<f64>> {
        match arg {
            Arg::Value(Value::Array(a)) => a
                .values()
                .iter()
                .map(|v| match v {
                    Value::Number(n) => Ok(*n),
                    Value::Error(e) => Err(*e),
                    _ => Err(CellError::Value),
                })
                .collect(),
            Arg::Value(v) => Ok(vec![v.to_number()?]),
            Arg::Union(_) => Err(CellError::Value),
            Arg::Range(sheet, r) => {
                let mut out = Vec::new();
                for row in r.start.row..=r.end.row {
                    for col in r.start.col..=r.end.col {
                        match self.cells.value(*sheet, crate::CellRef::new(row, col)) {
                            Some(CellValue::Number(n)) => out.push(*n),
                            Some(CellValue::Error(e)) => return Err(*e),
                            _ => return Err(CellError::Value),
                        }
                    }
                }
                Ok(out)
            }
        }
    }

    pub(super) fn financial(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let num = |i: usize| self.arg_scalar(&args[i]).to_number();
        let opt = |i: usize, default: f64| self.opt_number(args, i, default);
        let due = |i: usize| opt(i, 0.).map(|t| t != 0.);
        Ok(Value::number(match name {
            "PMT" => {
                let (rate, n, pv) = (num(0)?, num(1)?, num(2)?);
                if n == 0. {
                    return Err(CellError::Num);
                }
                pmt(rate, n, pv, opt(3, 0.)?, due(4)?)
            }
            "IPMT" | "PPMT" => {
                let (rate, per, n, pv) = (num(0)?, num(1)?, num(2)?, num(3)?);
                let (fv_, due) = (opt(4, 0.)?, due(5)?);
                if per < 1. || per > n || n == 0. {
                    return Err(CellError::Num);
                }
                let interest = ipmt(rate, per, n, pv, fv_, due);
                if name == "IPMT" {
                    interest
                } else {
                    pmt(rate, n, pv, fv_, due) - interest
                }
            }
            "PV" => {
                let (rate, n, payment) = (num(0)?, num(1)?, num(2)?);
                let (fv_, due) = (opt(3, 0.)?, due(4)?);
                if rate == 0. {
                    -(fv_ + payment * n)
                } else {
                    let (growth, gained) = growth(rate, n);
                    let due = if due { 1. + rate } else { 1. };
                    -(fv_ + payment * due * gained / rate) / growth
                }
            }
            "FV" => fv(num(0)?, num(1)?, num(2)?, opt(3, 0.)?, due(4)?),
            "NPER" => {
                let (rate, payment, pv) = (num(0)?, num(1)?, num(2)?);
                let (fv_, due) = (opt(3, 0.)?, due(4)?);
                if rate == 0. {
                    if payment == 0. {
                        return Err(CellError::Num);
                    }
                    -(pv + fv_) / payment
                } else {
                    let due = if due { 1. + rate } else { 1. };
                    let ratio = (payment * due - fv_ * rate) / (payment * due + pv * rate);
                    if ratio <= 0. || rate <= -1. {
                        return Err(CellError::Num);
                    }
                    ratio.ln() / (1. + rate).ln()
                }
            }
            "RATE" => {
                let (n, payment, pv) = (num(0)?, num(1)?, num(2)?);
                let (fv_, due, guess) = (opt(3, 0.)?, due(4)?, opt(5, 0.1)?);
                if n <= 0. {
                    return Err(CellError::Num);
                }
                // fv(rate) - target = 0, with the derivative taken numerically.
                let f = |r: f64| -fv(r, n, payment, pv, due) - fv_;
                solve(guess, |r| {
                    let h = 1e-6 * r.abs().max(1.);
                    (f(r), (f(r + h) - f(r - h)) / (2. * h))
                })?
            }
            "NPV" => {
                let rate = num(0)?;
                if rate == -1. {
                    return Err(CellError::Div0);
                }
                let mut values = Vec::new();
                self.numbers(&args[1..], |v| values.push(v))?;
                (1..)
                    .zip(values)
                    .map(|(i, v)| v / (1. + rate).powi(i))
                    .sum()
            }
            "IRR" => {
                let values = self.flows(&args[0])?;
                let guess = opt(1, 0.1)?;
                if !(values.iter().any(|v| *v > 0.) && values.iter().any(|v| *v < 0.)) {
                    return Err(CellError::Num);
                }
                solve(guess, |r| {
                    let (mut npv, mut slope) = (0., 0.);
                    for (i, v) in (0..).zip(&values) {
                        let d = (1. + r).powi(i);
                        npv += v / d;
                        slope -= f64::from(i) * v / (d * (1. + r));
                    }
                    (npv, slope)
                })?
            }
            "XNPV" | "XIRR" => {
                let (values, dates) = if name == "XNPV" {
                    (self.dense_numbers(&args[1])?, self.dense_numbers(&args[2])?)
                } else {
                    (self.dense_numbers(&args[0])?, self.dense_numbers(&args[1])?)
                };
                if values.len() != dates.len() || values.is_empty() {
                    return Err(CellError::Num);
                }
                let dates: Vec<f64> = dates.into_iter().map(f64::trunc).collect();
                if dates.iter().any(|d| *d < dates[0] || *d < 0.) {
                    return Err(CellError::Num);
                }
                let years: Vec<f64> = dates.iter().map(|d| (d - dates[0]) / 365.).collect();
                let npv = |r: f64| -> (f64, f64) {
                    let (mut npv, mut slope) = (0., 0.);
                    for (v, t) in values.iter().zip(&years) {
                        let d = (1. + r).powf(*t);
                        npv += v / d;
                        slope -= t * v / (d * (1. + r));
                    }
                    (npv, slope)
                };
                if name == "XNPV" {
                    let rate = num(0)?;
                    if rate <= -1. {
                        return Err(CellError::Num);
                    }
                    npv(rate).0
                } else {
                    if !(values.iter().any(|v| *v > 0.) && values.iter().any(|v| *v < 0.)) {
                        return Err(CellError::Num);
                    }
                    solve(opt(2, 0.1)?, npv)?
                }
            }
            "SLN" => {
                let (cost, salvage, life) = (num(0)?, num(1)?, num(2)?);
                if life == 0. {
                    return Err(CellError::Div0);
                }
                (cost - salvage) / life
            }
            "DB" => {
                let (cost, salvage, life, period) = (num(0)?, num(1)?, num(2)?, num(3)?.trunc());
                let month = opt(4, 12.)?.trunc();
                if cost < 0.
                    || salvage < 0.
                    || life <= 0.
                    || period <= 0.
                    || !(1. ..=12.).contains(&month)
                    || period > life + 1.
                    || (period > life && month == 12.)
                {
                    return Err(CellError::Num);
                }
                if cost == 0. {
                    return Ok(Value::Number(0.));
                }
                // The fixed rate is rounded to three places, as Excel does.
                let rate = (1000. * (1. - (salvage / cost).powf(1. / life))).round() / 1000.;
                let first = cost * rate * month / 12.;
                if period == 1. {
                    first
                } else {
                    let mut total = first;
                    let mut current = 0.;
                    let (mut p, last) = (2, u64::from(period as u32));
                    while p <= last {
                        current = if p as f64 > life {
                            // The part year left over after the last full one.
                            (cost - total) * rate * (12. - month) / 12.
                        } else {
                            (cost - total) * rate
                        };
                        // With nothing left to write off, the periods up to
                        // the last are the same.
                        let same = total + current == total;
                        total += current;
                        p = if same && p < last { last } else { p + 1 };
                    }
                    current
                }
            }
            "DDB" => {
                let (cost, salvage, life, period) = (num(0)?, num(1)?, num(2)?, num(3)?);
                let factor = opt(4, 2.)?;
                if cost < 0.
                    || salvage < 0.
                    || life <= 0.
                    || period <= 0.
                    || factor <= 0.
                    || period > life
                {
                    return Err(CellError::Num);
                }
                let rate = (factor / life).min(1.);
                let before = if rate == 1. {
                    if period == 1. { cost } else { 0. }
                } else {
                    cost * (1. - rate).powf(period - 1.)
                };
                let after = cost * (1. - rate).powf(period);
                let depreciation = if after < salvage {
                    before - salvage
                } else {
                    before - after
                };
                depreciation.max(0.)
            }
            _ => return Err(CellError::Name),
        }))
    }
}
