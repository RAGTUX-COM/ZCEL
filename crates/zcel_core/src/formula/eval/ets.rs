//! FORECAST.ETS and its three companions: additive triple exponential
//! smoothing as Excel does it.
//!
//! Excel does not document how it fits a series. What is here was worked
//! out from the results it gives and reproduces them: the smoothing
//! parameters are the best of a fixed list, judged on one-step errors
//! over the first part of the series and on a forecast of the rest.
//!
//! Two things are known only in part, and give `#N/A` rather than a
//! number that may differ from Excel's: the season Excel detects, which
//! [`detect`] answers only where the answer is clear, and a timeline
//! without a constant step ([`Axis::new`]). The evaluation is marked
//! declined then, so a file's own value for the formula is kept (see
//! [`crate::Book::keep_declined`]).

use std::sync::{Arc, Mutex, OnceLock};

use super::distributions::normal_inv;
use super::{Arg, Eval, Result, Value};
use crate::format::{DateSystem, date_serial, serial_to_datetime};
use crate::{CellError, CellRange, SheetId};

/// Smoothing parameters: level, trend, season.
type Parameters = (f64, f64, f64);

/// What Excel reports as gamma for a series without a season.
const NO_GAMMA: f64 = f64::EPSILON;

/// The parameters tried for a series without a season. The first of
/// equally good ones is taken, which is why the first is out of order.
const PLAIN: [Parameters; 25] = [
    (0.9, 0.001, 0.),
    (0.002, 0.001, 0.),
    (0.1, 0.001, 0.),
    (0.1, 0.099, 0.),
    (0.126, 0.001, 0.),
    (0.126, 0.125, 0.),
    (0.166667, 0.0833333, 0.),
    (0.25, 0.001, 0.),
    (0.25, 0.249, 0.),
    (0.333333, 0.166667, 0.),
    (0.5, 0.001, 0.),
    (0.5, 0.25, 0.),
    (0.5, 0.499, 0.),
    (0.666667, 0.166667, 0.),
    (0.666667, 0.5, 0.),
    (0.75, 0.001, 0.),
    (0.75, 0.749, 0.),
    (0.833333, 0.0833333, 0.),
    (0.833333, 0.75, 0.),
    (0.9, 0.899, 0.),
    (0.998, 0.099, 0.),
    (0.998, 0.249, 0.),
    (0.998, 0.499, 0.),
    (0.998, 0.749, 0.),
    (0.998, 0.899, 0.),
];

/// The parameters tried for a series with a season; see [`PLAIN`].
const SEASONAL: [Parameters; 39] = [
    (0.751, 0.001, 0.001),
    (0.002, 0.001, 0.125),
    (0.002, 0.001, 0.25),
    (0.002, 0.001, 0.5),
    (0.002, 0.001, 0.75),
    (0.1, 0.001, 0.899),
    (0.1, 0.099, 0.899),
    (0.126, 0.001, 0.001),
    (0.126, 0.125, 0.001),
    (0.166667, 0.0833333, 0.0833333),
    (0.166667, 0.0833333, 0.75),
    (0.25, 0.001, 0.749),
    (0.25, 0.249, 0.749),
    (0.251, 0.001, 0.001),
    (0.251, 0.001, 0.25),
    (0.251, 0.25, 0.001),
    (0.251, 0.25, 0.25),
    (0.333333, 0.166667, 0.166667),
    (0.333333, 0.166667, 0.5),
    (0.5, 0.001, 0.499),
    (0.5, 0.25, 0.001),
    (0.5, 0.25, 0.25),
    (0.5, 0.499, 0.499),
    (0.501, 0.001, 0.001),
    (0.501, 0.5, 0.001),
    (0.666667, 0.166667, 0.166667),
    (0.666667, 0.5, 0.166667),
    (0.75, 0.001, 0.249),
    (0.75, 0.749, 0.249),
    (0.751, 0.75, 0.001),
    (0.833333, 0.0833333, 0.0833333),
    (0.833333, 0.75, 0.0833333),
    (0.9, 0.001, 0.099),
    (0.9, 0.899, 0.099),
    (0.998, 0.099, 0.001),
    (0.998, 0.249, 0.001),
    (0.998, 0.499, 0.001),
    (0.998, 0.749, 0.001),
    (0.998, 0.899, 0.001),
];

/// The longest season Excel takes: the hours of a leap year.
const LONGEST_SEASON: f64 = 8784.;

/// The most whole steps after the last point a forecast is for.
const FARTHEST: f64 = i32::MAX as f64;

/// The most points a season is looked for in; the search takes time with
/// the square of them.
const MOST_DETECTED: usize = 10_000;

fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len() as f64
}

/// The least-squares slope of values over their positions.
fn slope(v: &[f64]) -> f64 {
    let middle = (v.len() as f64 - 1.) / 2.;
    let (mut xy, mut xx) = (0., 0.);
    for (i, y) in v.iter().enumerate() {
        let x = i as f64 - middle;
        xy += x * y;
        xx += x * x;
    }
    xy / xx
}

/// How many of the last points the errors are taken over and a fit is
/// tried on; 0 for a short series, which uses them all.
fn held_out(n: usize, season: usize) -> usize {
    if n <= 10 {
        0
    } else {
        (2 * season).max(10).min(2 * n / 5).max(n.div_ceil(5))
    }
}

/// The state of the smoothing after some points.
struct Smoothed {
    level: f64,
    trend: f64,
    seasonal: Vec<f64>,
}

impl Smoothed {
    /// Takes `v` in point by point, calling `each` with every one-step
    /// error and the trend after it.
    fn run(&mut self, v: &[f64], (a, b, g): Parameters, mut each: impl FnMut(f64, f64)) {
        let season = self.seasonal.len();
        for (i, y) in v.iter().enumerate() {
            let s = &mut self.seasonal[i % season];
            let e = y - (self.level + self.trend + *s);
            self.level += self.trend + a * e;
            self.trend += b * e;
            *s += g * e;
            each(e, self.trend);
        }
    }
}

/// A series fitted.
#[derive(Debug)]
struct Fit {
    n: usize,
    /// 1 for none.
    season: usize,
    /// As Excel reports them and widens its interval by.
    parameters: Parameters,
    level: f64,
    trend: f64,
    seasonal: Vec<f64>,
    /// The spread of the one-step errors over the whole series.
    sigma: f64,
    mase: f64,
    smape: f64,
    mae: f64,
    rmse: f64,
}

impl Fit {
    fn new(v: &[f64], season: usize) -> Self {
        let n = v.len();
        // Excel ignores a season the series is too short for.
        let season = if season >= 2 && 10 * (season + 1) <= 7 * n {
            season
        } else {
            1
        };
        // A short series is lengthened for the fitting.
        let mut z = v.to_vec();
        if season > 1 {
            let wanted = (7 * season).div_ceil(2);
            if n < wanted {
                let step = (0..season)
                    .map(|p| {
                        let phase: Vec<f64> = v[p..].iter().step_by(season).copied().collect();
                        if phase.len() > 1 { slope(&phase) } else { 0. }
                    })
                    .sum::<f64>()
                    / (season * season) as f64;
                z.extend((n..wanted).map(|i| v[i % season] + (i - i % season) as f64 * step));
            }
        } else if (4..7).contains(&n) {
            let step = slope(v);
            z.extend((n..7).map(|i| v[i % 2] + (i - i % 2) as f64 * step));
        }

        let first = Self::start(&z, season);
        let start = || Smoothed {
            level: v[0] - first.seasonal[0] - first.trend,
            trend: first.trend,
            seasonal: first.seasonal.clone(),
        };

        let mut chosen = Self::choose(&z, season, start);
        if n == 3 && chosen != PLAIN[0] {
            chosen = (0.1, 0.099, 0.);
        }

        let mut state = start();
        let (mut errors, mut trends) = (Vec::with_capacity(n), Vec::with_capacity(n));
        state.run(v, chosen, |e, t| {
            errors.push(e);
            trends.push(t);
        });

        // A trend that wanders more than it leads anywhere is given up
        // for the one the series started with.
        let (tail, over) = if n <= 10 {
            (&trends[1..], n)
        } else {
            (&trends[n / 2 + 1..], n / 2)
        };
        let middle = mean(tail);
        let spread = mean(
            &tail
                .iter()
                .map(|t| (t - middle).powi(2))
                .collect::<Vec<_>>(),
        )
        .sqrt();
        let mut beta = chosen.1;
        if spread * over as f64 > tail.iter().sum::<f64>().abs() {
            state.level = v[n - 1] - state.seasonal[(n - 1) % season];
            state.trend = first.trend;
            beta = 0.001;
        }

        let held = held_out(n, season);
        let (late, train) = if held == 0 {
            (0, v)
        } else {
            (n - held, &v[..n - held])
        };
        let last = &errors[late..];
        let absolute = |e: &[f64]| e.iter().map(|e| e.abs()).sum::<f64>() / e.len() as f64;
        let mae = absolute(last);
        let steps: Vec<f64> = train.windows(2).map(|w| w[1] - w[0]).collect();
        let step = absolute(&steps);
        let shares: Vec<f64> = last
            .iter()
            .zip(&v[late..])
            .map(|(e, y)| {
                let size = y.abs() + (y - e).abs();
                if size == 0. { 0. } else { 2. * e.abs() / size }
            })
            .collect();
        let squares = |e: &[f64]| (e.iter().map(|e| e * e).sum::<f64>() / e.len() as f64).sqrt();
        Self {
            n,
            season,
            parameters: (chosen.0, beta, if season > 1 { chosen.2 } else { NO_GAMMA }),
            level: state.level,
            trend: state.trend,
            seasonal: state.seasonal,
            sigma: squares(&errors),
            mase: if step == 0. { 0. } else { mae / step },
            smape: mean(&shares),
            mae,
            rmse: squares(last),
        }
    }

    /// The season's parts and the trend the smoothing starts from.
    fn start(z: &[f64], season: usize) -> Smoothed {
        let mut seasonal = vec![0.; season];
        if season > 1 {
            // How far each point is from the mean of the two seasons
            // around it, averaged over the points of each phase.
            let mut count = vec![0u32; season];
            let middle = season / 2 - 1;
            let mut window: f64 = z[..2 * season].iter().sum();
            for j in 0..(z.len() - 2 * season).min(3 * season) {
                let i = j + middle;
                seasonal[i % season] += z[i] - window / (2 * season) as f64;
                count[i % season] += 1;
                window += z[j + 2 * season] - z[j];
            }
            for (s, c) in seasonal.iter_mut().zip(count) {
                *s /= f64::from(c);
            }
        }
        let rest: Vec<f64> = z
            .iter()
            .enumerate()
            .map(|(i, y)| y - seasonal[i % season])
            .collect();
        Smoothed {
            level: 0.,
            trend: slope(&rest),
            seasonal,
        }
    }

    /// The best of the parameters tried: least one-step errors over the
    /// first part of the series and errors forecasting the rest from its
    /// end, squared.
    fn choose(z: &[f64], season: usize, start: impl Fn() -> Smoothed) -> Parameters {
        let (train, test) = z.split_at(z.len() - held_out(z.len(), season));
        let tried: &[Parameters] = if season > 1 { &SEASONAL } else { &PLAIN };
        let mut best = (f64::INFINITY, tried[0]);
        for p in tried {
            let mut state = start();
            let mut sum = 0.;
            state.run(train, *p, |e, _| sum += e * e);
            for (h, y) in test.iter().enumerate() {
                let s = state.seasonal[(train.len() + h) % season];
                sum += (y - state.level - (h + 1) as f64 * state.trend - s).powi(2);
            }
            if sum < best.0 {
                best = (sum, *p);
            }
        }
        best.1
    }

    /// The forecast a whole number of steps after the last point, or
    /// before it.
    fn at(&self, h: f64) -> f64 {
        let phase = (self.n as f64 + h - 1.).rem_euclid(self.season as f64) as usize;
        self.level + h * self.trend + self.seasonal[phase]
    }

    /// The forecast `h` steps after the last point. Between two steps it
    /// is on the line through them; before the last point, on the line of
    /// the step after.
    fn forecast(&self, h: f64) -> f64 {
        let whole = h.trunc();
        let from = self.at(whole);
        if h == whole {
            from
        } else {
            from + (h - whole) * (self.at(whole + 1.) - from)
        }
    }

    /// How much wider than one step's the error is after a whole number
    /// of steps, squared.
    fn widening(&self, h: f64) -> f64 {
        if h < 1. {
            return 0.;
        }
        // 1 + the sum for j = 1..h-1 of (a + jb + (g where a season
        // ends))², with the sums of 1, j and j² written out.
        let (a, b, g) = self.parameters;
        let sums = |n: f64| (n, n * (n + 1.) / 2., n * (n + 1.) * (2. * n + 1.) / 6.);
        let (n0, n1, n2) = sums(h - 1.);
        let mut sum = 1. + a * a * n0 + 2. * a * b * n1 + b * b * n2;
        if self.season > 1 {
            let m = self.season as f64;
            let (k0, k1, _) = sums(((h - 1.) / m).floor());
            sum += (2. * g * a + g * g) * k0 + 2. * g * b * m * k1;
        }
        sum
    }

    /// Half the width of the interval `h` steps after the last point.
    fn interval(&self, h: f64, confidence: f64) -> Option<f64> {
        let z = if confidence == 0. {
            0.
        } else {
            normal_inv(0.5 + confidence / 2.)?
        };
        let whole = h.trunc();
        let from = self.widening(whole);
        let wide = from + (h - whole) * (self.widening(whole + 1.) - from);
        Some(z * self.sigma * wide.sqrt())
    }
}

/// How the points of a timeline follow each other.
#[derive(Debug, PartialEq)]
enum Step {
    Even(f64),
    /// By the calendar, in months.
    Months(i64),
}

/// A timeline: a constant step with some points missing.
#[derive(Debug)]
struct Axis {
    last: f64,
    step: Step,
    /// The step as STAT reports it.
    size: f64,
    /// The place of each date, from 0.
    places: Vec<usize>,
}

/// The value most of `diffs` have, if more than half do; the first of
/// them, of nearly equal ones.
fn majority(diffs: &[f64]) -> Option<f64> {
    // In order, those nearly equal to one are next to each other.
    let mut sorted = diffs.to_vec();
    sorted.sort_by(f64::total_cmp);
    diffs.iter().copied().find(|d| {
        let near = d.abs() * 1e-6;
        let below = sorted.partition_point(|e| d - e > near);
        let same = sorted[below..].partition_point(|e| e - d <= near);
        2 * same > diffs.len()
    })
}

/// The date `months` after another; a day the month does not have runs on
/// into the next.
fn month_after(from: &crate::format::DateTime, months: i64) -> f64 {
    date_serial(
        from.year,
        i64::from(from.month) + months,
        i64::from(from.day),
    )
}

impl Axis {
    /// The timeline of dates in order, none twice, as 1900 serials.
    /// `#N/A` when they do not lie on a constant step.
    fn new(dates: &[f64]) -> Result<Self> {
        let diffs: Vec<f64> = dates.windows(2).map(|w| w[1] - w[0]).collect();
        // Where no number of days is that of most steps, Excel reports the
        // fewest.
        let most = majority(&diffs);
        let fewest = || diffs.iter().copied().fold(f64::INFINITY, f64::min);
        let size = most.unwrap_or_else(fewest);
        let (step, unit, diffs) = match Self::months(dates) {
            Some(months) => {
                let steps: Vec<f64> = months.windows(2).map(|w| w[1] - w[0]).collect();
                let unit = majority(&steps).ok_or(CellError::NA)?;
                // Excel counts by the calendar where the days are those of
                // months, quarters, half years or years, and in days for
                // two months. The few series of other lengths, those with
                // a February in them mostly, were not worked out.
                let step = match (unit as i64, size as i64) {
                    (1, 30 | 31) | (3, 90..=92) | (6, 182..=184) | (12, 365 | 366) => {
                        Step::Months(unit as i64)
                    }
                    (6, 181) if most.is_none() && dates.len() >= 6 => Step::Months(6),
                    (2, _) if most.is_some() => Step::Even(size),
                    _ => return Err(CellError::NA),
                };
                (step, unit, steps)
            }
            None => {
                let step = most.ok_or(CellError::NA)?;
                // Steps near a month, a quarter or half a year count by
                // the calendar while they keep to it, and those near a
                // year or longer always do.
                let near = [30., 31., 90., 91., 92., 182., 183., 184.].contains(&step);
                if (near && dates.len() < 6) || step > 345. {
                    return Err(CellError::NA);
                }
                (Step::Even(step), step, diffs)
            }
        };
        let mut places = vec![0];
        let mut place = 0.;
        for d in diffs {
            let steps = (d / unit).round();
            if steps < 1. || (d / unit - steps).abs() > 1e-6 * steps {
                return Err(CellError::NA);
            }
            place += steps;
            // Up to three points in ten may be missing.
            if place > 1e7 {
                return Err(CellError::Num);
            }
            places.push(place as usize);
        }
        let slots = place as usize + 1;
        if 10 * (slots - places.len()) > 3 * slots {
            return Err(CellError::Num);
        }
        Ok(Self {
            last: dates[dates.len() - 1],
            step,
            size,
            places,
        })
    }

    /// The month of each date counted from year 0, when all are on one
    /// day of the month, or on the last of a month without it.
    fn months(dates: &[f64]) -> Option<Vec<f64>> {
        let mut found = Vec::with_capacity(dates.len());
        for d in dates {
            if d.fract() != 0. {
                return None;
            }
            let date = serial_to_datetime(*d)?;
            found.push((date.year * 12 + i64::from(date.month), i64::from(date.day)));
        }
        let day = found.iter().map(|f| f.1).max()?;
        let mut last = i64::MIN;
        for (month, d) in &found {
            let first = date_serial(0, *month, 1);
            let days = date_serial(0, *month + 1, 1) - first;
            if *month <= last || *d as f64 != (day as f64).min(days) {
                return None;
            }
            last = *month;
        }
        Some(found.iter().map(|f| f.0 as f64).collect())
    }

    /// How many steps after the last date a date is.
    fn steps_to(&self, date: f64) -> Result<f64> {
        let months = match self.step {
            Step::Even(d) => return Ok((date - self.last) / d),
            Step::Months(m) => m,
        };
        let from = serial_to_datetime(self.last).ok_or(CellError::Num)?;
        let to = serial_to_datetime(date).ok_or(CellError::Num)?;
        let at = |k: i64| month_after(&from, k * months);
        let apart = (to.year - from.year) * 12 + i64::from(to.month) - i64::from(from.month);
        let mut k = apart.div_euclid(months);
        while at(k) > date {
            k -= 1;
        }
        Ok(k as f64 + (date - at(k)) / (at(k + 1) - at(k)))
    }

    /// The date `k` steps after the last one.
    fn date(&self, k: i64) -> Result<f64> {
        match self.step {
            Step::Even(d) => Ok(self.last + k as f64 * d),
            Step::Months(m) => serial_to_datetime(self.last)
                .map(|from| month_after(&from, k * m))
                .ok_or(CellError::Num),
        }
    }

    /// The values of every place, those of missing ones on the line
    /// between their neighbours, or zero.
    fn fill(&self, values: &[f64], complete: bool) -> Vec<f64> {
        let mut out = vec![values[0]];
        for (p, v) in self.places.windows(2).zip(values.windows(2)) {
            let gap = p[1] - p[0];
            for i in 1..gap {
                out.push(if complete {
                    v[0] + (v[1] - v[0]) * i as f64 / gap as f64
                } else {
                    0.
                });
            }
            out.push(v[1]);
        }
        out
    }
}

/// How the values of a repeated date are made one.
fn aggregated(kind: usize, v: &mut [f64]) -> f64 {
    match kind {
        2 | 3 => v.len() as f64,
        4 => v.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        5 => {
            v.sort_by(f64::total_cmp);
            let half = v.len() / 2;
            if v.len().is_multiple_of(2) {
                (v[half - 1] + v[half]) / 2.
            } else {
                v[half]
            }
        }
        6 => v.iter().copied().fold(f64::INFINITY, f64::min),
        7 => v.iter().sum(),
        _ => mean(v),
    }
}

/// The likeness of a series to itself at which a lag may be its season.
const ALIKE: f64 = 0.45;

/// A frequency with more power than the mean, by the whole period nearest
/// it, a half going down.
struct Hint {
    frequency: usize,
    power: f64,
    period: usize,
}

/// What a season is looked for in: the power of the series at each
/// frequency and how it goes with itself at each lag.
struct Spectrum {
    n: usize,
    power: Vec<f64>,
    alike: Vec<f64>,
}

/// How many lags [`products`] takes at once.
const LAGS: usize = 8;

/// The sums of the products of a series with itself moved by `first`
/// places and by each of the lags after it: together, for the processor to
/// do several in a step, and each the same to the last bit as alone.
fn products(v: &[f64], first: usize) -> [f64; LAGS] {
    let mut sums = [0.; LAGS];
    for (moved, x) in v[first..].windows(LAGS).zip(v) {
        for (sum, y) in sums.iter_mut().zip(moved) {
            *sum += y * x;
        }
    }
    // The last terms of the lags short of the longest.
    let together = (v.len() - first + 1).saturating_sub(LAGS);
    for (j, sum) in sums.iter_mut().enumerate() {
        let moved = v.get(first + j + together..).unwrap_or_default();
        for (y, x) in moved.iter().zip(&v[together..]) {
            *sum += y * x;
        }
    }
    sums
}

impl Spectrum {
    /// `None` for a series that is a straight line.
    fn new(v: &[f64]) -> Option<Self> {
        let n = v.len();
        let (level, trend) = (mean(v), slope(v));
        let middle = (n as f64 - 1.) / 2.;
        let rest: Vec<f64> = v
            .iter()
            .enumerate()
            .map(|(i, y)| y - level - trend * (i as f64 - middle))
            .collect();
        let size: f64 = rest.iter().map(|r| r * r).sum();
        if size <= 1e-20 * v.iter().map(|y| y * y).sum::<f64>() {
            return None;
        }
        // A tenth of the series is faded in and out before the transform.
        let mut faded = rest.clone();
        let edge = n / 10;
        for i in 0..edge {
            let turn = std::f64::consts::PI * (2 * i + 1) as f64 / (2 * edge) as f64;
            let w = (1. - turn.cos()) / 2.;
            faded[i] *= w;
            faded[n - 1 - i] *= w;
        }
        let wave: Vec<(f64, f64)> = (0..n)
            .map(|i| (std::f64::consts::TAU * i as f64 / n as f64).sin_cos())
            .collect();
        // The sums are taken term by term, not by a fast transform: series
        // that repeat exactly are told by likenesses exactly equal.
        let mut power = vec![0.; n / 2 + 1];
        for (k, p) in power.iter_mut().enumerate().skip(1) {
            let (mut re, mut im) = (0., 0.);
            // Where term `i` is in the wave, `i * k % n`.
            let mut at = 0;
            for x in &faded {
                let (sin, cos) = wave[at];
                re += x * cos;
                im += x * sin;
                at += k;
                if at >= n {
                    at -= n;
                }
            }
            *p = re * re + im * im;
        }
        let mut alike = vec![1.];
        for first in (1..n - 1).step_by(LAGS) {
            let lags = first..(first + LAGS).min(n - 1);
            let sums = products(&rest, first);
            alike.extend(
                (lags.zip(sums)).map(|(lag, sum)| sum * n as f64 / (n - lag) as f64 / size),
            );
        }
        Some(Self { n, power, alike })
    }

    /// The lags looked at for a season of `period`, and `None` where they
    /// go past the series.
    fn window(&self, period: usize) -> Option<(usize, usize)> {
        let (n, p) = (self.n as f64, period as f64);
        let round = |x: f64| (x + 0.5).floor() as usize;
        if period >= self.n {
            return None;
        }
        let from = round((n * p / (n + p) - 1.).max(1.));
        let to = round(n * p / (n - p) + 1.);
        (to <= self.n - 2).then_some((from, to))
    }

    /// How far the likeness is from not being a hill over lags
    /// `from..=to`: the lesser of its rise to the top and its fall after
    /// it, a lag, against its trend over the lags at both ends. `None`
    /// when there are too few lags for two lines.
    fn hill(&self, from: usize, to: usize) -> Option<f64> {
        if to > self.n - 2 || to < from + 4 {
            return None;
        }
        // The slope of the line through lags, and its mean squared miss.
        let line = |from: usize, to: usize| {
            let y = &self.alike[from..=to];
            let (rise, level) = (slope(y), mean(y));
            let middle = (y.len() as f64 - 1.) / 2.;
            let miss = |(i, y): (usize, &f64)| (y - level - rise * (i as f64 - middle)).powi(2);
            let sum: f64 = y.iter().enumerate().map(miss).sum();
            (rise, sum / y.len() as f64)
        };
        let (_, top) = (from + 2..to - 1)
            .map(|t| (line(from, t).1 + line(t, to).1, t))
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))?;
        let around: Vec<f64> = (from.saturating_sub(3)..from)
            .chain(to - 1..=to + 1)
            .filter(|q| (2..=self.n - 2).contains(q))
            .map(|q| q as f64)
            .collect();
        let middle = mean(&around);
        let (mut xy, mut xx) = (0., 0.);
        for q in &around {
            xy += (q - middle) * self.alike[*q as usize];
            xx += (q - middle).powi(2);
        }
        let trend = if around.len() > 1 { xy / xx } else { 0. };
        Some((line(from, top).0 - trend).min(trend - line(top, to).0))
    }

    /// Whether the likeness is higher at `lag` than on both its sides.
    fn peak(&self, lag: usize) -> bool {
        self.alike[lag] > self.alike[lag - 1].max(self.alike[lag + 1])
    }

    /// The lags of the windows of `hints` that a season fits in three
    /// times.
    fn hinted<'a>(&'a self, hints: impl Iterator<Item = &'a Hint>) -> impl Iterator<Item = usize> {
        hints
            .filter(|h| h.period >= 3 && 3 * h.period <= self.n)
            .filter_map(|h| self.window(h.period))
            .flat_map(|(from, to)| from.max(3)..=to)
    }

    /// Whether a hint longer than `period` is as alike.
    fn longer(&self, hints: &[Hint], period: usize) -> bool {
        hints
            .iter()
            .filter(|h| h.period > period && 2 * h.period <= self.n)
            .filter_map(|h| self.window(h.period))
            .flat_map(|(from, to)| from.max(period + 2)..=to)
            .any(|q| self.peak(q) && self.alike[q] > self.alike[period] - 0.08)
    }

    /// The first hint whose period is the top of a hill, as its place
    /// among `hints` and the lag of the top. `Err` when it cannot be told
    /// whether Excel takes one.
    fn on_hill(&self, hints: &[Hint]) -> std::result::Result<Option<(usize, usize)>, ()> {
        let mut periods: Vec<usize> = Vec::new();
        for (place, hint) in hints.iter().enumerate() {
            let p = hint.period;
            if !periods.contains(&p) {
                periods.push(p);
            }
            // Excel never takes a season of two or three this way.
            if p < 4 {
                continue;
            }
            let Some((from, to)) = self.window(p) else {
                continue;
            };
            let top = (from..=to).fold(
                from,
                |b, q| {
                    if self.alike[q] > self.alike[b] { q } else { b }
                },
            );
            let height = self.alike[top];
            if height <= ALIKE - 0.02 || top == from || top == to || 5 * top > 2 * self.n {
                continue;
            }
            // The hill may be the one at twice the period.
            let hills = [1, 2, 3].map(|m| self.hill(m * from, m * to));
            let taken = hills[..2].iter().flatten().any(|h| *h > 0.);
            if p < 6 {
                if hills[1].is_none() || hills.iter().flatten().any(|h| *h > -0.02) {
                    // Only the strongest hint is sure to be taken.
                    let sure = taken
                        && place == 0
                        && top == p
                        && 2 * self.n >= 7 * p
                        && (hills[1].is_some() || hills[0].is_some_and(|h| h > 0.));
                    return if sure { Ok(Some((0, top))) } else { Err(()) };
                }
                continue;
            }
            if !taken {
                if hills[..2].iter().all(Option::is_none)
                    || hills[..2].iter().flatten().any(|h| *h > -1e-3)
                {
                    return Err(());
                }
                continue;
            }
            // Excel looks no further than some five periods.
            let sure = periods.len() <= 5
                && hills[..2].iter().flatten().any(|h| *h > 0.005)
                && height >= ALIKE + 0.02
                && (hills[1].is_some() || self.n >= 3 * p);
            return if sure {
                Ok(Some((place, top)))
            } else {
                Err(())
            };
        }
        Ok(None)
    }

    /// Whether `season`, the top of a hill at the hint at `place`, is
    /// clear of what makes Excel give another.
    fn is_clear(&self, hints: &[Hint], place: usize, season: usize, stands_out: bool) -> bool {
        let (hint, first) = (&hints[place], &hints[0]);
        let (n, height) = (self.n, self.alike[season]);
        // The strongest of the hints of two and three.
        let short = hints
            .iter()
            .find(|h| h.period < 4)
            .map_or(0., |h| h.power / hint.power);
        // How high the likeness stands at other hinted lags, those in
        // step with the season and those not.
        let (mut in_step, mut apart) = (0f64, false);
        for q in self.hinted(hints.iter()).filter(|q| self.peak(*q)) {
            let off = (q % season).min(season - q % season);
            if off > 1 {
                apart |= self.alike[q] > ALIKE - 0.02;
            } else if q != season && (q % season == 0 || season.is_multiple_of(q)) {
                in_step = in_step.max(self.alike[q]);
            }
        }
        if apart {
            return false;
        }
        if hint.period < 6 {
            return height > 0.6 && short < 0.5 && in_step <= height;
        }
        if stands_out && first.period < 6 {
            return height > 0.8
                && first.frequency.is_multiple_of(hint.frequency)
                && n < 90
                && season == hint.period
                && place <= 2
                && first.power < 5. * hints[1].power;
        }
        let off = season.abs_diff(hint.period);
        off <= 1
            && (off == 0
                || (height >= self.alike[hint.period] + 0.05
                    && height >= 0.6
                    && place == 0
                    && season < 14))
            && (n > 30 || short < 0.5)
            && (height >= 0.85 || in_step <= height)
            && (place < 3 || hints[..place].iter().all(|h| h.period < 6))
            && (place < 4 || height >= 0.8)
            && (place < 2 || hint.power >= 2.5)
            && !(place > 0 && stands_out && first.period >= n / 2 && hint.power < 6.)
    }
}

/// The season Excel finds in a series, 0 for none; `None` when it cannot
/// be told.
///
/// Excel takes the frequencies with more power than the mean as hints,
/// the strongest first, and keeps the first whose period is the top of a
/// hill in the likeness of the series to itself moved by that much. With
/// none, it takes the strongest frequency if it is well above the next, or
/// if it is of six or more and stands out from them all. What it does when
/// hints compete is known only in part, so this answers where that does
/// not matter. The margins were set on some 85,000 series made for it;
/// on 12,000 new ones, half of them shaped like sales by month and quarter
/// and counts by day and hour, it answered 58%, five of those (0.07%) not
/// as Excel does, and the margins were then drawn in once more.
fn detect(v: &[f64]) -> Option<usize> {
    let n = v.len();
    if n < 5 {
        return Some(0);
    }
    if n > MOST_DETECTED {
        return None;
    }
    let Some(s) = Spectrum::new(v) else {
        return Some(0);
    };
    let average = s.power.iter().sum::<f64>() / (n / 2) as f64;
    let mut all: Vec<Hint> = (1..=n / 2)
        .map(|k| Hint {
            frequency: k,
            power: s.power[k] / average,
            period: (2 * n + k - 1) / (2 * k),
        })
        .collect();
    all.sort_by(|a, b| b.power.total_cmp(&a.power));
    let (top, period) = (all[0].frequency, all[0].period);
    let ratio = all[0].power / all[1].power;
    let needed = 2. - 3. / n as f64;
    let stands_out = ratio > needed;
    if n <= 10 {
        if (ratio / needed - 1.).abs() <= 1e-9 {
            return None;
        }
        let kept = stands_out && (top >= 3 || (n == 5 && top == 2));
        return Some(if kept { period } else { 0 });
    }
    let hints = &all[..all.iter().take_while(|h| h.power > 1.).count()];
    // The strongest frequency, when it is well above the next and its
    // period a clear likeness: the same season by either way.
    let both = || {
        let likeness = |q: usize| s.alike[q];
        let highest = (2..=n / 2).map(likeness).fold(0., f64::max);
        let clear = ratio > needed + 0.03
            && top >= 4
            && (4..=n - 3).contains(&period)
            && s.peak(period)
            && likeness(period) >= 0.5
            && highest <= likeness(period) + 0.02
            && !s.longer(hints, period);
        clear.then_some(period)
    };
    match s.on_hill(hints) {
        Err(()) => return both(),
        Ok(Some((place, season))) if s.is_clear(hints, place, season, stands_out) => {
            return Some(season);
        }
        Ok(Some(_)) => return both(),
        Ok(None) => {}
    }
    if (ratio - needed).abs() < 0.01 {
        return None;
    }
    // Whether a hinted lag other than those of `skip` is a bump.
    let bumpy = |skip: usize| {
        let u = &s.alike;
        s.hinted(hints.iter().skip(skip))
            .any(|q| u[q] > ALIKE - 0.02 && 2. * u[q] > u[q - 1] + u[q + 1])
    };
    if top >= 3 && stands_out {
        // Few points, or a stronger likeness at another lag.
        let apart = |q: usize| (q % period).min(period - q % period) > 1;
        let other = |q: usize| {
            s.peak(q)
                && ((apart(q) && s.alike[q] > ALIKE - 0.02)
                    || (period < 6
                        && q != period
                        && (q.is_multiple_of(period) || period.is_multiple_of(q)))
                    || s.alike[q] > s.alike[period].max(ALIKE - 0.02))
        };
        let near = (period == 4 && all[1].period == 3) || (period < 4 && s.alike[period] < 0.4);
        return (n > 26 && !near && !s.hinted(hints.iter()).any(other)).then_some(period);
    }
    let spread = all.iter().map(|h| h.power * h.power).sum::<f64>() / ((n / 2) as f64 - 1.) - 1.;
    let score = (all[0].power - 1.) / spread.sqrt();
    if top >= 3 && period >= 6 && score > 2.48 {
        return (score > 2.52 && !bumpy(1)).then_some(period);
    }
    (!bumpy(0)).then_some(0)
}

/// The dates of points in order, each once, and the values, those of a
/// repeated date made one.
fn in_order(points: &mut [(f64, f64)], aggregation: usize) -> (Vec<f64>, Vec<f64>) {
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    points
        .chunk_by(|a, b| a.0 == b.0)
        .map(|same| {
            let mut of: Vec<f64> = same.iter().map(|p| p.1).collect();
            (same[0].0, aggregated(aggregation, &mut of))
        })
        .unzip()
}

/// Points laid out on their timeline: a date and value for every step,
/// the missing ones filled in as the functions do.
pub(crate) struct Laid {
    pub points: Vec<(f64, f64)>,
    axis: Axis,
}

impl Laid {
    /// Of points by date (1900 serials); see [`Axis::new`] for the errors.
    pub(crate) fn new(
        mut points: Vec<(f64, f64)>,
        aggregation: usize,
        complete: bool,
    ) -> Result<Self> {
        let (dates, values) = in_order(&mut points, aggregation);
        if dates.len() < 2 {
            return Err(CellError::Num);
        }
        let axis = Axis::new(&dates)?;
        let filled = axis.fill(&values, complete);
        let last = axis.places[axis.places.len() - 1];
        let mut points = Vec::with_capacity(filled.len());
        for (place, value) in filled.into_iter().enumerate() {
            let date = match axis.places.binary_search(&place) {
                Ok(given) => dates[given],
                Err(_) => axis.date(place as i64 - last as i64)?,
            };
            points.push((date, value));
        }
        Ok(Self { points, axis })
    }

    /// The dates of the steps after the last point as far as `end`, which
    /// is one itself whether or not a step falls on it.
    pub(crate) fn after(&self, end: f64, most: usize) -> Result<Vec<f64>> {
        let mut out = Vec::new();
        if end <= self.axis.last {
            return Ok(out);
        }
        loop {
            let date = self.axis.date(out.len() as i64 + 1)?;
            if date >= end || out.len() >= most {
                out.push(end);
                return Ok(out);
            }
            out.push(date);
        }
    }

    /// The date `steps` after the last point.
    pub(crate) fn ahead(&self, steps: usize) -> Option<f64> {
        self.axis.date(steps as i64).ok()
    }

    /// The season found, 0 for none; `None` when it is not known what
    /// Excel finds.
    pub(crate) fn season(&self) -> Option<usize> {
        let values: Vec<f64> = self.points.iter().map(|p| p.1).collect();
        detect(&values)
    }
}

/// How near a point of the timeline, in steps, a target is taken for it.
const SNAP: f64 = 1e-3;

/// The series a call is given, ready to fit.
struct Series {
    axis: Axis,
    values: Vec<f64>,
    season: usize,
}

/// What a series is made of: the dates and values as given, and how they
/// are to be read. Two calls with the same are of the same series.
#[derive(PartialEq)]
struct Given {
    dates: Vec<u64>,
    values: Vec<u64>,
    season: usize,
    complete: bool,
    aggregation: usize,
}

/// A series made ready, or why it cannot be (and whether that is zcel
/// declining to answer), with its fit once one is asked for.
struct Fitted {
    given: Given,
    series: std::result::Result<Series, (CellError, bool)>,
    fit: OnceLock<Fit>,
}

impl Fitted {
    fn new(given: Given, dates: Vec<f64>, values: Vec<f64>) -> Self {
        let series = (|| {
            let mut points: Vec<(f64, f64)> = dates.into_iter().zip(values).collect();
            let (dates, values) = in_order(&mut points, given.aggregation);
            if dates.len() < 2 {
                return Err((CellError::Num, false));
            }
            // `#N/A` from these two is zcel's own, not Excel's.
            let declined = |e: CellError| (e, e == CellError::NA);
            let axis = Axis::new(&dates).map_err(declined)?;
            let values = axis.fill(&values, given.complete);
            let season = match given.season {
                1 => detect(&values).ok_or((CellError::NA, true))?,
                m => m,
            };
            Ok(Series {
                axis,
                values,
                season,
            })
        })();
        Self {
            given,
            series,
            fit: OnceLock::new(),
        }
    }

    /// The fit of the series, worked out the first time it is asked for.
    fn fit(&self, series: &Series) -> &Fit {
        self.fit
            .get_or_init(|| Fit::new(&series.values, series.season))
    }
}

/// The series fitted last. A column of forecasts, as Forecast Sheet
/// writes it, asks for the same series in every cell, and finding the
/// season and the fit of a long one takes a moment each time. A series
/// is known by its dates and values themselves, and while its cells do not
/// change by where they are, so that each forecast need not read them all
/// again: [`EtsCache::invalidate`] is told when they do.
#[derive(Default)]
pub(super) struct EtsCache {
    fitted: Mutex<Vec<Arc<Fitted>>>,
    placed: Mutex<Vec<(Place, Arc<Fitted>)>>,
}

/// Where the series of a call is, and how it is to be read.
#[derive(Clone, PartialEq)]
struct Place {
    timeline: (SheetId, CellRange),
    values: (SheetId, CellRange),
    dates: DateSystem,
    season: usize,
    complete: bool,
    aggregation: usize,
}

impl EtsCache {
    /// Series kept, and the longest that is.
    const KEPT: usize = 4;
    const LONGEST: usize = 200_000;

    fn fitted(&self, given: Given, build: impl FnOnce(Given) -> Fitted) -> Arc<Fitted> {
        if given.dates.len() > Self::LONGEST {
            return Arc::new(build(given));
        }
        let lock = || self.fitted.lock().unwrap_or_else(|e| e.into_inner());
        // The lock is not held while a series is fitted.
        let found = lock().iter().find(|f| f.given == given).cloned();
        if let Some(found) = found {
            return found;
        }
        let made = Arc::new(build(given));
        let mut kept = lock();
        kept.insert(0, made.clone());
        kept.truncate(Self::KEPT);
        made
    }

    fn at(&self, place: &Place) -> Option<Arc<Fitted>> {
        let placed = self.placed.lock().unwrap_or_else(|e| e.into_inner());
        let found = placed.iter().find(|(p, _)| p == place);
        found.map(|(_, fitted)| fitted.clone())
    }

    fn put(&self, place: Place, fitted: Arc<Fitted>) {
        let mut placed = self.placed.lock().unwrap_or_else(|e| e.into_inner());
        placed.retain(|(p, _)| *p != place);
        placed.insert(0, (place, fitted));
        placed.truncate(Self::KEPT);
    }

    /// Forgets where the series are that have cells `changed` says are not
    /// what they were.
    pub(super) fn invalidate(&mut self, changed: impl Fn(SheetId, CellRange) -> bool) {
        let placed = self.placed.get_mut().unwrap_or_else(|e| e.into_inner());
        placed.retain(|(p, _)| {
            ![p.timeline, p.values]
                .into_iter()
                .any(|(sheet, range)| changed(sheet, range))
        });
    }

    pub(super) fn clear(&mut self) {
        self.invalidate(|_, _| true);
        self.fitted
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
}

impl Eval<'_> {
    /// Reads the values, timeline, season, completion and aggregation of
    /// a call. `season` is `None` for FORECAST.ETS.SEASONALITY, which
    /// always looks for one. `valid` is whether the function's other
    /// arguments are in range, which counts only once the lists match.
    fn ets_series(
        &self,
        values: &Arg,
        timeline: &Arg,
        season: Option<f64>,
        completion: f64,
        aggregation: f64,
        valid: bool,
    ) -> Result<Arc<Fitted>> {
        let season = season.unwrap_or(1.);
        let valid = valid
            && season.fract() == 0.
            && (0. ..=LONGEST_SEASON).contains(&season)
            && (completion == 0. || completion == 1.)
            && aggregation.fract() == 0.
            && (1. ..=7.).contains(&aggregation);
        let cache = self.cells.lookup_cache();
        let place = match (timeline, values) {
            (Arg::Range(s, timeline), Arg::Range(t, values)) if valid => Some(Place {
                timeline: (*s, *timeline),
                values: (*t, *values),
                dates: self.cells.date_system(),
                season: season as usize,
                complete: completion == 1.,
                aggregation: aggregation as usize,
            }),
            _ => None,
        };
        if let Some(found) = place.as_ref().zip(cache).and_then(|(p, c)| c.ets().at(p)) {
            return self.ets_known(found);
        }
        let (dates, values) = self.pairs(timeline, values)?;
        if !valid {
            return Err(CellError::Num);
        }
        if dates.len() < 2 {
            return Err(CellError::Div0);
        }
        let dates: Vec<f64> = dates.into_iter().map(|d| self.to_1900(d)).collect();
        let given = Given {
            dates: dates.iter().map(|d| d.to_bits()).collect(),
            values: values.iter().map(|v| v.to_bits()).collect(),
            season: season as usize,
            complete: completion == 1.,
            aggregation: aggregation as usize,
        };
        let build = |given: Given| Fitted::new(given, dates, values);
        let fitted = match cache {
            Some(cache) => cache.ets().fitted(given, build),
            None => Arc::new(build(given)),
        };
        if let Some((place, cache)) = place.zip(cache) {
            cache.ets().put(place, fitted.clone());
        }
        self.ets_known(fitted)
    }

    /// A series made ready, or the error of the call that is given it.
    fn ets_known(&self, fitted: Arc<Fitted>) -> Result<Arc<Fitted>> {
        if let Err((e, declined)) = fitted.series {
            if declined {
                self.declined.set(true);
            }
            return Err(e);
        }
        Ok(fitted)
    }

    /// FORECAST.ETS(target, values, timeline, [seasonality],
    /// [completion], [aggregation]), FORECAST.ETS.CONFINT (a confidence
    /// after the timeline), FORECAST.ETS.SEASONALITY (no target and no
    /// season) and FORECAST.ETS.STAT (the statistic after the timeline).
    pub(super) fn ets(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let optional = |i: usize, default: f64| self.opt_number(args, i, default);
        let number = |x: f64| {
            if x.is_finite() {
                Ok(Value::number(x))
            } else {
                Err(CellError::Num)
            }
        };
        match name {
            "FORECAST.ETS" | "FORECAST.ETS.CONFINT" => {
                let target = self.to_1900(self.arg_scalar(&args[0]).to_number()?);
                let interval = name == "FORECAST.ETS.CONFINT";
                let at = usize::from(interval);
                let confidence = if interval { optional(3, 0.95)? } else { 0. };
                let fitted = self.ets_series(
                    &args[1],
                    &args[2],
                    Some(optional(3 + at, 1.)?),
                    optional(4 + at, 1.)?,
                    optional(5 + at, 1.)?,
                    (0. ..1.).contains(&confidence),
                )?;
                let Ok(series) = &fitted.series else {
                    return Err(CellError::Num);
                };
                let axis = &series.axis;
                let h = axis.steps_to(target)?;
                // A target within a thousandth of a step of a point is that
                // point to Excel: the cell of a date need not hold quite
                // what the timeline's arithmetic comes to.
                let h = match (h - h.round()).abs() < SNAP {
                    true => h.round(),
                    false => h,
                };
                // A forecast goes back to less than a step before the
                // first date.
                if h <= -(series.values.len() as f64)
                    || (interval && h <= 0.)
                    || h.trunc() > FARTHEST
                {
                    return Err(CellError::Num);
                }
                let fit = fitted.fit(series);
                number(if interval {
                    fit.interval(h, confidence).ok_or(CellError::Num)?
                } else {
                    fit.forecast(h)
                })
            }
            "FORECAST.ETS.SEASONALITY" => {
                let (completion, aggregation) = (optional(2, 1.)?, optional(3, 1.)?);
                let fitted =
                    self.ets_series(&args[0], &args[1], None, completion, aggregation, true)?;
                let Ok(series) = &fitted.series else {
                    return Err(CellError::Num);
                };
                number(series.season as f64)
            }
            _ => {
                let statistic = self.arg_scalar(&args[2]).to_number()?;
                let fitted = self.ets_series(
                    &args[0],
                    &args[1],
                    Some(optional(3, 1.)?),
                    optional(4, 1.)?,
                    optional(5, 1.)?,
                    statistic.fract() == 0. && (1. ..=8.).contains(&statistic),
                )?;
                let Ok(series) = &fitted.series else {
                    return Err(CellError::Num);
                };
                if statistic == 8. {
                    return number(series.axis.size);
                }
                let fit = fitted.fit(series);
                number(match statistic as u8 {
                    1 => fit.parameters.0,
                    2 => fit.parameters.1,
                    3 => fit.parameters.2,
                    4 => fit.mase,
                    5 => fit.smape,
                    6 => fit.mae,
                    _ => fit.rmse,
                })
            }
        }
    }
}
