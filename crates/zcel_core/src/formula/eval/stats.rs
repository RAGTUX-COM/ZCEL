//! Statistical functions: spread (STDEV, VAR), order statistics (LARGE,
//! SMALL, RANK, PERCENTILE, QUARTILE), MODE, SUMSQ, and the A variants of
//! AVERAGE, MAX and MIN that count text and booleans in ranges.

use super::{Arg, Eval, Result, Value};
use crate::{CellError, CellValue};

/// The `k`-th fraction of the way through sorted `values`, interpolating
/// between neighbours: `PERCENTILE.INC` (`exclusive == false`) puts the
/// ends at 0 and 1, `PERCENTILE.EXC` at `1/(n+1)` and `n/(n+1)`.
fn percentile(values: &[f64], k: f64, exclusive: bool) -> Result<f64> {
    let n = values.len() as f64;
    if values.is_empty() {
        return Err(CellError::Num);
    }
    let rank = if exclusive {
        if k <= 0. || k >= 1. || k < 1. / (n + 1.) || k > n / (n + 1.) {
            return Err(CellError::Num);
        }
        k * (n + 1.) - 1.
    } else {
        if !(0. ..=1.).contains(&k) {
            return Err(CellError::Num);
        }
        k * (n - 1.)
    };
    let low = rank.floor() as usize;
    let fraction = rank - rank.floor();
    let high = (low + 1).min(values.len() - 1);
    Ok(values[low] + fraction * (values[high] - values[low]))
}

impl Eval<'_> {
    /// Every value AVERAGEA, MAXA and MINA see: in ranges, text counts as 0
    /// and booleans as 0 or 1; literal arguments are coerced to numbers.
    fn numbers_a(&self, args: &[Arg], mut f: impl FnMut(f64)) -> Result<()> {
        for arg in &Self::split_union(args) {
            match arg {
                Arg::Value(Value::Array(a)) => {
                    for v in a.values() {
                        match v {
                            Value::Blank => {}
                            Value::Number(n) => f(*n),
                            Value::Bool(b) => f(f64::from(u8::from(*b))),
                            Value::Error(e) => return Err(*e),
                            Value::Text(_) | Value::Array(_) => f(0.),
                        }
                    }
                }
                Arg::Value(v) => f(v.to_number()?),
                Arg::Range(sheet, r) => {
                    let mut error = None;
                    self.cells.for_each_in(*sheet, *r, &mut |v| match v {
                        CellValue::Number(n) => f(*n),
                        CellValue::Bool(b) => f(f64::from(u8::from(*b))),
                        CellValue::Text(_) => f(0.),
                        CellValue::Error(e) => {
                            error.get_or_insert(*e);
                        }
                    });
                    if let Some(e) = error {
                        return Err(e);
                    }
                }
                Arg::Union(_) => unreachable!("unions were split"),
            }
        }
        Ok(())
    }

    fn sorted_numbers(&self, args: &[Arg]) -> Result<Vec<f64>> {
        let mut all = Vec::new();
        self.numbers(args, |n| all.push(n))?;
        all.sort_unstable_by(f64::total_cmp);
        Ok(all)
    }

    pub(super) fn statistics(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let num = |i: usize| self.arg_scalar(&args[i]).to_number();
        Ok(Value::number(match name {
            "STDEV" | "STDEV.S" | "STDEV.P" | "STDEVP" | "VAR" | "VAR.S" | "VAR.P" | "VARP" => {
                let mut all = Vec::new();
                self.numbers(args, |n| all.push(n))?;
                let population = name.ends_with('P');
                let n = all.len() as f64;
                if all.is_empty() || (!population && all.len() < 2) {
                    return Err(CellError::Div0);
                }
                let mean = all.iter().sum::<f64>() / n;
                let squares: f64 = all.iter().map(|x| (x - mean).powi(2)).sum();
                let variance = squares / if population { n } else { n - 1. };
                if name.starts_with("STDEV") {
                    variance.sqrt()
                } else {
                    variance
                }
            }
            "LARGE" | "SMALL" => {
                let all = self.sorted_numbers(&args[..1])?;
                let k = num(1)?.ceil();
                if k < 1. || k > all.len() as f64 {
                    return Err(CellError::Num);
                }
                let k = k as usize;
                if name == "SMALL" {
                    all[k - 1]
                } else {
                    all[all.len() - k]
                }
            }
            "RANK" | "RANK.EQ" | "RANK.AVG" => {
                let x = num(0)?;
                let (sheet, r) = self.range_arg(&args[1])?;
                let ascending = self.opt_number(args, 2, 0.)? != 0.;
                let all = self.sorted_numbers(&[Arg::Range(sheet, r)])?;
                let below = all.partition_point(|v| *v < x);
                let through = all.partition_point(|v| *v <= x);
                if below == through {
                    return Err(CellError::NA);
                }
                // 1-based positions of the first and last tie.
                let (first, last) = if ascending {
                    (below + 1, through)
                } else {
                    (all.len() - through + 1, all.len() - below)
                };
                if name == "RANK.AVG" {
                    (first + last) as f64 / 2.
                } else {
                    first as f64
                }
            }
            "MODE" | "MODE.SNGL" => {
                let mut all = Vec::new();
                self.numbers(args, |n| all.push(n))?;
                // The most frequent value; of equally frequent ones, the first.
                let mut best: Option<(usize, f64)> = None;
                for (i, x) in all.iter().enumerate() {
                    if all[..i].contains(x) {
                        continue;
                    }
                    let count = all[i..].iter().filter(|y| *y == x).count();
                    if count > 1 && best.is_none_or(|(c, _)| count > c) {
                        best = Some((count, *x));
                    }
                }
                best.ok_or(CellError::NA)?.1
            }
            "PERCENTILE" | "PERCENTILE.INC" | "PERCENTILE.EXC" => {
                let all = self.sorted_numbers(&args[..1])?;
                percentile(&all, num(1)?, name == "PERCENTILE.EXC")?
            }
            "QUARTILE" | "QUARTILE.INC" | "QUARTILE.EXC" => {
                let all = self.sorted_numbers(&args[..1])?;
                let quart = num(1)?.trunc();
                let exclusive = name == "QUARTILE.EXC";
                let range = if exclusive { 1. ..=3. } else { 0. ..=4. };
                if !range.contains(&quart) {
                    return Err(CellError::Num);
                }
                percentile(&all, quart / 4., exclusive)?
            }
            "SUMSQ" => {
                let mut sum = 0.;
                self.numbers(args, |n| sum += n * n)?;
                sum
            }
            "AVERAGEA" => {
                let (mut sum, mut count) = (0., 0u32);
                self.numbers_a(args, |n| {
                    sum += n;
                    count += 1;
                })?;
                if count == 0 {
                    return Err(CellError::Div0);
                }
                sum / f64::from(count)
            }
            "MAXA" | "MINA" => {
                let pick: fn(f64, f64) -> f64 = if name == "MINA" { f64::min } else { f64::max };
                let mut best: Option<f64> = None;
                self.numbers_a(args, |n| best = Some(best.map_or(n, |b| pick(b, n))))?;
                best.unwrap_or(0.)
            }
            _ => return Err(CellError::Name),
        }))
    }
}
