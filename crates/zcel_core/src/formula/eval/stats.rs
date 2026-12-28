//! Statistical functions: spread (STDEV, VAR), order statistics (LARGE,
//! SMALL, RANK, PERCENTILE, QUARTILE), MODE, SUMSQ, and the A variants of
//! AVERAGE, MAX and MIN that count text and booleans in ranges.

use std::collections::HashMap;

use super::array::Array;
use super::{Arg, Eval, Result, Value, spend};
use crate::{CellError, CellValue};

/// Each number of `all` once, in the order they first come, with how
/// often it is there.
fn counted(all: &[f64]) -> Vec<(f64, usize)> {
    let mut places: HashMap<u64, usize> = HashMap::new();
    let mut out: Vec<(f64, usize)> = Vec::new();
    spend(all.len() as u64 * 32);
    for &x in all {
        // 0 and -0 are the same number.
        let place = *places.entry((x + 0.).to_bits()).or_insert(out.len());
        match out.get_mut(place) {
            Some((_, count)) => *count += 1,
            None => out.push((x, 1)),
        }
    }
    out
}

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

/// Excel's arithmetic at the ends of a number's reach, in the functions
/// that sum squares: a result too large is taken for nothing and the
/// calculation goes on, the passing remembered; one too small for a full
/// number is nothing.
#[derive(Default)]
struct Reach {
    passed: bool,
}

impl Reach {
    fn keep(&mut self, x: f64) -> f64 {
        if !x.is_finite() {
            self.passed = true;
            0.
        } else if x.abs() < f64::MIN_POSITIVE {
            0.
        } else {
            x
        }
    }

    fn sum(&mut self, all: impl Iterator<Item = f64>) -> f64 {
        all.fold(0., |sum, x| {
            let x = self.keep(x);
            self.keep(sum + x)
        })
    }
}

/// The sum of the numbers and that of the squares of their deviations.
fn squares(all: &[f64], reach: &mut Reach) -> (f64, f64) {
    let sum = reach.sum(all.iter().copied());
    let mean = reach.keep(sum / all.len() as f64);
    let squares = reach.sum(all.iter().map(|x| (x - mean) * (x - mean)));
    (sum, squares)
}

/// The deviation KURT and SKEW divide by, from the sum of squares divided
/// by `of`. A sum that comes to nothing, also by having passed the reach,
/// is `#DIV/0!` before the passing is `#NUM!`.
fn deviation(all: &[f64], of: f64) -> Result<f64> {
    let mut reach = Reach::default();
    let (_, squares) = squares(all, &mut reach);
    let s = reach.keep(squares / of).sqrt();
    if s == 0. {
        Err(CellError::Div0)
    } else if reach.passed {
        Err(CellError::Num)
    } else {
        Ok(s)
    }
}

/// `#NUM!` where the sum of the squares of the numbers or the square of
/// their sum is out of reach, though the variance itself is not.
fn variance(all: &[f64], population: bool) -> Result<f64> {
    let mut reach = Reach::default();
    let n = all.len() as f64;
    let (sum, squares) = squares(all, &mut reach);
    let whole = reach.sum(all.iter().map(|x| x * x));
    reach.keep(sum * sum);
    if population {
        reach.keep(n * whole);
    }
    if reach.passed {
        return Err(CellError::Num);
    }
    Ok(reach.keep(squares / if population { n } else { n - 1. }))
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
                            Value::Picture(_) => return Err(CellError::Value),
                            Value::Text(_) | Value::Array(_) | Value::Lambda(_) => f(0.),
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
                        CellValue::Picture(_) => {
                            error.get_or_insert(CellError::Value);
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
        spend(all.len() as u64 * 16);
        all.sort_unstable_by(f64::total_cmp);
        Ok(all)
    }

    /// SUMX2MY2, SUMX2PY2, SUMXMY2 over paired arrays, and SERIESSUM.
    pub(super) fn sums(&self, name: &str, args: &[Arg]) -> Result<Value> {
        if name == "SERIESSUM" {
            let num = |i: usize| self.arg_scalar(&args[i]).to_number();
            let (x, n, m) = (num(0)?, num(1)?, num(2)?);
            let area = self.area(&args[3])?;
            area.read_whole(false)?;
            let mut sum = 0.;
            for i in 0..area.rows() * area.cols() {
                let (r, c) = (i / area.cols(), i % area.cols());
                let a = match self.area_get(&area, r, c) {
                    Value::Number(a) => a,
                    Value::Error(e) => return Err(e),
                    _ => return Err(CellError::Value),
                };
                sum += a * x.powf(n + m * f64::from(i));
            }
            return Ok(Value::number(sum));
        }
        let (x, y) = (self.area(&args[0])?, self.area(&args[1])?);
        if x.cells() != y.cells() {
            return Err(CellError::NA);
        }
        x.read_whole(false)?;
        let mut sum = 0.;
        for i in 0..x.rows() * x.cols() {
            let at =
                |area: &super::array::Area| self.area_get(area, i / area.cols(), i % area.cols());
            match (at(&x), at(&y)) {
                (Value::Error(e), _) | (_, Value::Error(e)) => return Err(e),
                (Value::Number(a), Value::Number(b)) => {
                    sum += match name {
                        "SUMX2MY2" => a * a - b * b,
                        "SUMX2PY2" => a * a + b * b,
                        _ => (a - b) * (a - b),
                    };
                }
                _ => {}
            }
        }
        Ok(Value::number(sum))
    }

    pub(super) fn statistics(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let num = |i: usize| self.arg_scalar(&args[i]).to_number();
        Ok(Value::number(match name {
            "STDEV" | "STDEV.S" | "STDEV.P" | "STDEVP" | "VAR" | "VAR.S" | "VAR.P" | "VARP" => {
                let mut all = Vec::new();
                self.numbers(args, |n| all.push(n))?;
                let population = name.ends_with('P');
                if all.is_empty() || (!population && all.len() < 2) {
                    return Err(CellError::Div0);
                }
                let variance = variance(&all, population)?;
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
                for (x, count) in counted(&all) {
                    if count > 1 && best.is_none_or(|(c, _)| count > c) {
                        best = Some((count, x));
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
            "GEOMEAN" | "HARMEAN" => {
                let mut all = Vec::new();
                self.numbers(args, |n| all.push(n))?;
                if all.is_empty() || all.iter().any(|n| *n <= 0.) {
                    return Err(CellError::Num);
                }
                let n = all.len() as f64;
                if name == "GEOMEAN" {
                    (all.iter().map(|x| x.ln()).sum::<f64>() / n).exp()
                } else {
                    n / all.iter().map(|x| 1. / x).sum::<f64>()
                }
            }
            "TRIMMEAN" => {
                let all = self.sorted_numbers(&args[..1])?;
                let percent = num(1)?;
                if !(0. ..1.).contains(&percent) || all.is_empty() {
                    return Err(CellError::Num);
                }
                // Excluded points round down to a multiple of two, half at
                // each end.
                let drop = ((all.len() as f64 * percent / 2.).floor()) as usize;
                let kept = &all[drop..all.len() - drop];
                kept.iter().sum::<f64>() / kept.len() as f64
            }
            "AVEDEV" | "DEVSQ" | "KURT" | "SKEW" | "SKEW.P" => {
                let mut all = Vec::new();
                self.numbers(args, |n| all.push(n))?;
                let n = all.len() as f64;
                if all.is_empty() {
                    return Err(CellError::Num);
                }
                let mean = all.iter().sum::<f64>() / n;
                // The sum of the deviations, each divided by the standard
                // deviation, to a power.
                let moment = |of: f64, p: i32| -> Result<f64> {
                    let s = deviation(&all, of)?;
                    Ok(all.iter().map(|x| ((x - mean) / s).powi(p)).sum())
                };
                match name {
                    "AVEDEV" => all.iter().map(|x| (x - mean).abs()).sum::<f64>() / n,
                    "DEVSQ" => {
                        let mut reach = Reach::default();
                        let (_, squares) = squares(&all, &mut reach);
                        if reach.passed {
                            return Err(CellError::Num);
                        }
                        squares
                    }
                    "SKEW" => {
                        if all.len() < 3 {
                            return Err(CellError::Div0);
                        }
                        n / ((n - 1.) * (n - 2.)) * moment(n - 1., 3)?
                    }
                    "SKEW.P" => moment(n, 3)? / n,
                    _ => {
                        if all.len() < 4 {
                            return Err(CellError::Div0);
                        }
                        n * (n + 1.) / ((n - 1.) * (n - 2.) * (n - 3.)) * moment(n - 1., 4)?
                            - 3. * (n - 1.).powi(2) / ((n - 2.) * (n - 3.))
                    }
                }
            }
            "STDEVA" | "STDEVPA" | "VARA" | "VARPA" => {
                let mut all = Vec::new();
                self.numbers_a(args, |n| all.push(n))?;
                let population = name.ends_with("PA");
                if all.is_empty() || (!population && all.len() < 2) {
                    return Err(CellError::Div0);
                }
                let variance = variance(&all, population)?;
                if name.starts_with("STDEV") {
                    variance.sqrt()
                } else {
                    variance
                }
            }
            "PERCENTRANK" | "PERCENTRANK.INC" | "PERCENTRANK.EXC" => {
                let all = self.sorted_numbers(&args[..1])?;
                let x = num(1)?;
                let digits = self.opt_number(args, 2, 3.)?.trunc();
                if digits < 1. || all.is_empty() {
                    return Err(CellError::Num);
                }
                let (first, last) = (all[0], all[all.len() - 1]);
                if x < first || x > last {
                    return Err(CellError::NA);
                }
                let n = all.len() as f64;
                let exclusive = name == "PERCENTRANK.EXC";
                // The rank of x, interpolated between its neighbours.
                let below = all.partition_point(|v| *v < x) as f64;
                let rank = if all.contains(&x) {
                    below
                } else {
                    let (lo, hi) = (all[below as usize - 1], all[below as usize]);
                    below - 1. + (x - lo) / (hi - lo)
                };
                let fraction = if exclusive && n > 1. {
                    (rank + 1.) / (n + 1.)
                } else if n == 1. {
                    1.
                } else {
                    rank / (n - 1.)
                };
                // Cut, not rounded, to the significant digits asked for.
                let scale = 10f64.powf(digits);
                (fraction * scale).floor() / scale
            }
            "FREQUENCY" => {
                let data = self.sorted_numbers(&args[..1])?;
                let mut bins = Vec::new();
                self.numbers(&args[1..2], |n| bins.push(n))?;
                let mut order: Vec<usize> = (0..bins.len()).collect();
                order.sort_by(|a, b| bins[*a].total_cmp(&bins[*b]));
                let mut counts = vec![0f64; bins.len() + 1];
                let mut previous = f64::NEG_INFINITY;
                for &i in &order {
                    let upper = bins[i];
                    let through = |most: f64| data.partition_point(|d| *d <= most);
                    counts[i] = (through(upper) - through(previous)) as f64;
                    previous = upper;
                }
                counts[bins.len()] = data.iter().filter(|d| **d > previous).count() as f64;
                let array = Array::build(counts.len() as u32, 1, |r, _| {
                    Value::Number(counts[r as usize])
                })?;
                return Ok(array.into_value());
            }
            "MODE.MULT" => {
                let mut all = Vec::new();
                self.numbers(args, |n| all.push(n))?;
                let mut modes: Vec<f64> = Vec::new();
                let mut best = 1usize;
                for (x, count) in counted(&all) {
                    match count.cmp(&best) {
                        std::cmp::Ordering::Greater => {
                            best = count;
                            modes = vec![x];
                        }
                        std::cmp::Ordering::Equal if count > 1 => modes.push(x),
                        _ => {}
                    }
                }
                if modes.is_empty() {
                    return Err(CellError::NA);
                }
                let array = Array::build(modes.len() as u32, 1, |r, _| {
                    Value::Number(modes[r as usize])
                })?;
                return Ok(array.into_value());
            }
            _ => return Err(CellError::Name),
        }))
    }
}
