//! Autofill: extending a block of cells the way a spreadsheet's fill handle
//! does.
//!
//! The source cells along the fill direction are split into runs of the
//! same kind. Runs of two or more numbers or dates continue their linear
//! trend, a lone date steps by a day, text ending in a number counts on,
//! and everything else (including formulas, whose references the caller
//! adjusts) repeats. The whole source block repeats as a pattern, with each
//! run carrying on from where it left off in the previous repetition.

use crate::format::{DateSystem, date_serial, serial_to_datetime};
use crate::{CellValue, format_general};

/// A source cell, as autofill sees it.
#[derive(Debug, Clone, PartialEq)]
pub enum Seed {
    /// Nothing there.
    Empty,
    /// Repeated as is: text without a trailing number, booleans, errors and
    /// formulas (with their references adjusted by the caller).
    Copy,
    /// A constant number.
    Number(f64),
    /// A constant number shown as a date.
    Date(f64),
    /// Text ending in a number, such as `Item 1`, as typed.
    Counted {
        prefix: String,
        n: u64,
        width: usize,
    },
}

impl Seed {
    /// Classifies a cell from its input, its value and whether its format
    /// shows a date.
    pub fn of(input: &str, value: Option<&CellValue>, is_date: bool) -> Self {
        if input.is_empty() {
            return Self::Empty;
        }
        if input.starts_with('=') {
            return Self::Copy;
        }
        match value {
            Some(CellValue::Number(n)) if is_date => Self::Date(*n),
            Some(CellValue::Number(n)) => Self::Number(*n),
            Some(CellValue::Text(_)) => counted(input).unwrap_or(Self::Copy),
            _ => Self::Copy,
        }
    }
}

/// `Item 1` as a prefix and a count. The input is used rather than the
/// text so a leading `'` (which keeps `'7` text) carries over.
fn counted(input: &str) -> Option<Seed> {
    let digits = input.len() - input.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    // Longer runs of digits would not count exactly.
    if digits == 0 || digits > 15 {
        return None;
    }
    let (prefix, number) = input.split_at(input.len() - digits);
    Some(Seed::Counted {
        prefix: prefix.to_owned(),
        n: number.parse().ok()?,
        width: if number.starts_with('0') { digits } else { 0 },
    })
}

/// What autofill puts in a target cell.
#[derive(Debug, Clone, PartialEq)]
pub enum Filled {
    /// Leave the cell empty.
    Empty,
    /// The source cell's input, with formula references shifted.
    Copy,
    /// A number continuing a series.
    Number(f64),
    /// Text continuing a counted series, as input.
    Text(String),
}

#[derive(Debug, Clone, PartialEq)]
enum Trend {
    /// Each cell repeats its source cell.
    Repeat,
    /// `a + b·x`.
    Linear { a: f64, b: f64 },
    /// Whole months from a date: the first date's day (or the month's last
    /// day, if shorter), plus the first date's time of day.
    Months {
        year: i64,
        month: i64,
        day: i64,
        time: f64,
        step: i64,
    },
    /// `prefix` and `n + b·x`.
    Count {
        prefix: String,
        n: f64,
        b: f64,
        width: usize,
    },
}

/// A run of source cells that extends together.
#[derive(Debug, Clone, PartialEq)]
struct Run {
    start: usize,
    len: usize,
    trend: Trend,
}

/// The series a block of source cells (along the fill direction) extends.
#[derive(Debug, Clone)]
pub struct Series {
    seeds: Vec<Seed>,
    runs: Vec<Run>,
    /// The run each seed belongs to.
    run_of: Vec<usize>,
    /// The date system the date seeds' serials are in.
    system: DateSystem,
}

impl Series {
    /// Detects the series in `seeds`, which run in the fill direction's
    /// order (top to bottom or left to right), with dates in the 1900
    /// system.
    pub fn new(seeds: Vec<Seed>) -> Self {
        Self::new_in(seeds, DateSystem::From1900)
    }

    /// Like [`Series::new`], with date seeds as serials in `system`.
    pub fn new_in(seeds: Vec<Seed>, system: DateSystem) -> Self {
        let mut runs: Vec<Run> = Vec::new();
        let mut run_of = Vec::with_capacity(seeds.len());
        let mut i = 0;
        while i < seeds.len() {
            let len = 1 + seeds[i + 1..]
                .iter()
                .take_while(|s| same_run(&seeds[i], s))
                .count();
            run_of.extend(std::iter::repeat_n(runs.len(), len));
            runs.push(Run {
                start: i,
                len,
                trend: trend(&seeds[i..i + len], system),
            });
            i += len;
        }
        Self {
            seeds,
            runs,
            run_of,
            system,
        }
    }

    /// Copies only: every cell repeats its source cell (Fill Down and
    /// Fill Right).
    pub fn repeat(seeds: Vec<Seed>) -> Self {
        let len = seeds.len();
        Self {
            seeds,
            runs: vec![Run {
                start: 0,
                len,
                trend: Trend::Repeat,
            }],
            run_of: vec![0; len],
            system: DateSystem::From1900,
        }
    }

    /// The cell `pos` steps from the first source cell (negative for cells
    /// before it), and the index of the source cell it repeats.
    ///
    /// # Panics
    ///
    /// If the series has no seeds.
    pub fn at(&self, pos: i64) -> (usize, Filled) {
        let len = self.seeds.len() as i64;
        let (index, cycle) = (pos.rem_euclid(len) as usize, pos.div_euclid(len));
        let run = &self.runs[self.run_of[index]];
        let x = (cycle * run.len as i64 + (index - run.start) as i64) as f64;
        let filled = match &run.trend {
            Trend::Repeat => match self.seeds[index] {
                Seed::Empty => Filled::Empty,
                _ => Filled::Copy,
            },
            Trend::Linear { a, b } => Filled::Number(round(a + b * x)),
            Trend::Months {
                year,
                month,
                day,
                time,
                step,
            } => {
                let month = month + step * x as i64;
                let first = date_serial(*year, month, 1);
                let days = date_serial(*year, month + 1, 1) - first;
                Filled::Number(
                    self.system
                        .from_1900(first + (*day as f64).min(days) - 1. + time),
                )
            }
            Trend::Count {
                prefix,
                n,
                b,
                width,
            } => {
                // Counting back past zero counts up again, as in other
                // spreadsheets.
                let n = (n + b * x).round().abs();
                Filled::Text(format!("{prefix}{n:0width$}"))
            }
        };
        (index, filled)
    }
}

/// Whether `next` continues the run that `first` starts.
fn same_run(first: &Seed, next: &Seed) -> bool {
    match (first, next) {
        (Seed::Number(_), Seed::Number(_)) | (Seed::Date(_), Seed::Date(_)) => true,
        (Seed::Counted { prefix: a, .. }, Seed::Counted { prefix: b, .. }) => a == b,
        _ => false,
    }
}

fn trend(run: &[Seed], system: DateSystem) -> Trend {
    let numbers: Vec<f64> = run
        .iter()
        .filter_map(|s| match s {
            Seed::Number(n) | Seed::Date(n) => Some(*n),
            Seed::Counted { n, .. } => Some(*n as f64),
            _ => None,
        })
        .collect();
    match &run[0] {
        Seed::Number(_) if run.len() >= 2 => linear(&numbers),
        Seed::Date(d) if run.len() == 1 => Trend::Linear { a: *d, b: 1. },
        Seed::Date(_) => months(&numbers, system).unwrap_or_else(|| linear(&numbers)),
        Seed::Counted { prefix, width, .. } => {
            let (n, b) = match linear(&numbers) {
                Trend::Linear { a, b } => (a, b),
                _ => (numbers[0], 1.),
            };
            Trend::Count {
                prefix: prefix.clone(),
                n,
                b,
                width: *width,
            }
        }
        _ => Trend::Repeat,
    }
}

/// The least-squares line through `ys` at `x = 0, 1, …`, which for an
/// evenly spaced series is the series itself. A single value counts by one.
fn linear(ys: &[f64]) -> Trend {
    if ys.len() < 2 {
        return Trend::Linear {
            a: ys.first().copied().unwrap_or_default(),
            b: 1.,
        };
    }
    let n = ys.len() as f64;
    let mean_x = (n - 1.) / 2.;
    let mean_y = ys.iter().sum::<f64>() / n;
    let (mut num, mut den) = (0., 0.);
    for (x, y) in ys.iter().enumerate() {
        let dx = x as f64 - mean_x;
        num += dx * (y - mean_y);
        den += dx * dx;
    }
    let b = num / den;
    Trend::Linear {
        a: mean_y - b * mean_x,
        b,
    }
}

/// Dates on the same day of the month, a constant number of months apart.
fn months(dates: &[f64], system: DateSystem) -> Option<Trend> {
    let parts: Vec<_> = dates
        .iter()
        .map(|d| serial_to_datetime(system.to_1900(*d)))
        .collect::<Option<_>>()?;
    let first = parts[0];
    let index = |p: &crate::format::DateTime| p.year * 12 + i64::from(p.month);
    let step = index(&parts[1]) - index(&first);
    let regular = parts.windows(2).all(|w| {
        w[1].day == first.day
            && (w[1].hour, w[1].minute, w[1].second) == (first.hour, first.minute, first.second)
            && index(&w[1]) - index(&w[0]) == step
    });
    (step != 0 && regular).then(|| Trend::Months {
        year: first.year,
        month: i64::from(first.month),
        day: i64::from(first.day),
        time: dates[0] - dates[0].floor(),
        step,
    })
}

/// Rounds to the 15 significant digits spreadsheets keep, so `0.1, 0.2`
/// continues with `0.3` rather than `0.30000000000000004`.
fn round(n: f64) -> f64 {
    format!("{n:.14e}").parse().unwrap_or(n)
}

/// Input text for a number written by a fill.
pub fn number_input(n: f64) -> String {
    format_general(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn num(n: f64) -> Seed {
        Seed::Number(n)
    }

    fn text(s: &str) -> Seed {
        Seed::of(s, Some(&CellValue::Text(s.into())), false)
    }

    /// The fill at positions `range`, as strings for compact assertions.
    fn fill(seeds: Vec<Seed>, range: std::ops::Range<i64>) -> Vec<String> {
        let series = Series::new(seeds);
        range
            .map(|pos| match series.at(pos) {
                (_, Filled::Empty) => String::new(),
                (i, Filled::Copy) => format!("copy {i}"),
                (_, Filled::Number(n)) => format_general(n),
                (_, Filled::Text(s)) => s,
            })
            .collect()
    }

    #[test]
    fn a_single_number_copies() {
        assert_eq!(fill(vec![num(5.)], 1..4), ["copy 0"; 3]);
    }

    #[test]
    fn numbers_extend_their_step_both_ways() {
        assert_eq!(fill(vec![num(1.), num(3.)], 2..5), ["5", "7", "9"]);
        assert_eq!(fill(vec![num(1.), num(3.)], -2..0), ["-3", "-1"]);
        assert_eq!(fill(vec![num(0.1), num(0.2)], 2..4), ["0.3", "0.4"]);
        // Uneven steps follow the best-fit line, as in other spreadsheets.
        assert_eq!(
            fill(vec![num(1.), num(2.), num(4.)], 3..4),
            ["5.33333333333333"]
        );
    }

    #[test]
    fn dates_step_by_a_day_or_the_detected_step() {
        let d = date_serial(2026, 11, 7);
        let dates = |v: Vec<String>| -> Vec<String> {
            v.iter()
                .map(|s| {
                    let dt = serial_to_datetime(s.parse().unwrap()).unwrap();
                    format!("{}-{:02}-{:02}", dt.year, dt.month, dt.day)
                })
                .collect()
        };
        assert_eq!(
            dates(fill(vec![Seed::Date(d)], 1..3)),
            ["2026-11-08", "2026-11-09"]
        );
        assert_eq!(dates(fill(vec![Seed::Date(d)], -1..0)), ["2026-11-06"]);
        assert_eq!(
            dates(fill(vec![Seed::Date(d), Seed::Date(d + 7.)], 2..4)),
            ["2026-11-21", "2026-11-28"]
        );
        // Same day of the month: whole months, clamped to short months.
        let jan31 = date_serial(2026, 1, 31);
        let mar31 = date_serial(2026, 3, 31);
        assert_eq!(
            dates(fill(vec![Seed::Date(jan31), Seed::Date(mar31)], 2..5)),
            ["2026-05-31", "2026-07-31", "2026-09-30"]
        );
        let monthly = vec![
            Seed::Date(date_serial(2026, 1, 15)),
            Seed::Date(date_serial(2026, 2, 15)),
        ];
        assert_eq!(
            dates(fill(monthly.clone(), 2..4)),
            ["2026-03-15", "2026-04-15"]
        );
        assert_eq!(dates(fill(monthly, -1..0)), ["2025-12-15"]);
    }

    #[test]
    fn text_with_a_trailing_number_counts() {
        assert_eq!(fill(vec![text("Item 1")], 1..3), ["Item 2", "Item 3"]);
        assert_eq!(fill(vec![text("Q1"), text("Q3")], 2..4), ["Q5", "Q7"]);
        assert_eq!(fill(vec![text("v009")], 1..3), ["v010", "v011"]);
        assert_eq!(fill(vec![text("Item 1")], -2..0), ["Item 1", "Item 0"]);
        // Numbers kept as text stay text.
        assert_eq!(fill(vec![text("'7")], 1..2), ["'8"]);
        // Different prefixes count separately.
        assert_eq!(
            fill(vec![text("a1"), text("b1")], 2..6),
            ["a2", "b2", "a3", "b3"]
        );
    }

    #[test]
    fn other_cells_repeat_the_pattern() {
        let seeds = vec![text("x"), Seed::Empty, Seed::Copy];
        assert_eq!(
            fill(seeds.clone(), 3..7),
            ["copy 0", "", "copy 2", "copy 0"]
        );
        // Filling up, the cell just above is the last of the pattern.
        assert_eq!(fill(seeds, -2..0), ["", "copy 2"]);
    }

    #[test]
    fn runs_in_a_mixed_pattern_carry_on() {
        let seeds = vec![num(1.), num(2.), text("total")];
        assert_eq!(fill(seeds, 3..9), ["3", "4", "copy 2", "5", "6", "copy 2"]);
    }

    #[test]
    fn repeat_only_copies() {
        let series = Series::repeat(vec![num(1.), num(2.), Seed::Empty]);
        assert_eq!(series.at(3), (0, Filled::Copy));
        assert_eq!(series.at(5), (2, Filled::Empty));
    }

    #[test]
    fn seeds_from_cells() {
        let n = CellValue::Number(3.);
        assert_eq!(Seed::of("", None, false), Seed::Empty);
        assert_eq!(Seed::of("=A1", Some(&n), false), Seed::Copy);
        assert_eq!(Seed::of("3", Some(&n), false), Seed::Number(3.));
        assert_eq!(Seed::of("3", Some(&n), true), Seed::Date(3.));
        assert_eq!(
            Seed::of("TRUE", Some(&CellValue::Bool(true)), false),
            Seed::Copy
        );
        assert_eq!(text("plain"), Seed::Copy);
    }
}
