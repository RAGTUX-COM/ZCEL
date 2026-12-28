//! Autofill: extending a block of cells the way a spreadsheet's fill handle
//! does.
//!
//! The source cells along the fill direction are split into runs of the
//! same kind. Runs of two or more numbers or dates continue their linear
//! trend, a lone date steps by a day and a lone time by an hour, a number
//! beside other cells counts by one, text ending in a number counts on,
//! and everything else (a number all by itself too, and formulas, whose
//! references the caller adjusts) repeats, except words from a list (the days of the week and the
//! months, or custom lists) which step through their list. The whole source
//! block repeats as a pattern, with each run carrying on from where it left
//! off in the previous repetition.

use crate::format::{DateSystem, NumberFormat, date_serial, serial_to_datetime};
use crate::series::DateUnit;
use crate::{CellValue, format_general};

mod kinds;

pub use kinds::{FillKind, FillOffers};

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
    /// A constant number shown as a time of day alone.
    Time(f64),
    /// Text ending in a number, such as `Item 1`, as typed.
    Counted {
        prefix: String,
        n: u64,
        width: usize,
    },
    /// Other text, which steps through a list when it is in one (`Mon`,
    /// `January`) and otherwise repeats.
    Word(String),
}

impl Seed {
    /// Classifies a cell from its input, its value and the format it shows
    /// it in.
    pub fn shown(input: &str, value: Option<&CellValue>, format: Option<&NumberFormat>) -> Self {
        match Self::of(input, value, format.is_some_and(NumberFormat::is_date)) {
            Self::Date(n) if !format.is_some_and(NumberFormat::has_calendar_date) => Self::Time(n),
            seed => seed,
        }
    }

    /// Classifies a cell from its input, its value and whether its format
    /// shows a date.
    fn of(input: &str, value: Option<&CellValue>, is_date: bool) -> Self {
        if input.is_empty() {
            return Self::Empty;
        }
        if input.starts_with('=') {
            return Self::Copy;
        }
        match value {
            Some(CellValue::Number(n)) if is_date => Self::Date(*n),
            Some(CellValue::Number(n)) => Self::Number(*n),
            Some(CellValue::Text(_)) => {
                counted(input).unwrap_or_else(|| Self::Word(input.to_owned()))
            }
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
    /// day, if shorter; or always that), plus the first date's time of day.
    Months {
        year: i64,
        month: i64,
        day: Option<i64>,
        time: f64,
        step: i64,
    },
    /// Numbers worked out elsewhere (Fill > Series), by position from
    /// the source cell; nothing past them.
    Values(Vec<f64>),
    /// `prefix` and `n + b·x`.
    Count {
        prefix: String,
        n: f64,
        b: f64,
        width: usize,
    },
    /// Dates going on by a unit of the calendar, in the 1900 system (see
    /// [`kinds::date_at`]).
    Dates {
        dates: Vec<f64>,
        monthly: Option<i64>,
        unit: DateUnit,
    },
    /// Names of days `step` weekdays apart, from the one of the day `from`.
    Weekdays {
        list: usize,
        from: f64,
        step: i64,
        case: Case,
    },
    /// `eᵃ⁺ᵇˣ`.
    Growth { a: f64, b: f64 },
    /// Entry `start + step·x` of a list, wrapping around, in the case of
    /// the first source cell.
    List {
        list: usize,
        start: i64,
        step: i64,
        case: Case,
    },
}

/// How list entries are written in the source cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Case {
    AsListed,
    Upper,
    Lower,
}

impl Case {
    fn of(word: &str) -> Self {
        let letters: Vec<char> = word.chars().filter(|c| c.is_alphabetic()).collect();
        if letters.len() > 1 && letters.iter().all(|c| c.is_uppercase()) {
            Self::Upper
        } else if letters.iter().all(|c| c.is_lowercase()) {
            Self::Lower
        } else {
            Self::AsListed
        }
    }

    fn apply(self, entry: &str) -> String {
        match self {
            Self::AsListed => entry.to_owned(),
            Self::Upper => entry.to_uppercase(),
            Self::Lower => entry.to_lowercase(),
        }
    }
}

/// The lists autofill steps through unless told others: the days of the
/// week and the months, short and long.
pub fn default_lists() -> Vec<Vec<String>> {
    [
        &["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][..],
        &[
            "Sunday",
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
        ][..],
        &[
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ][..],
        &[
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ][..],
    ]
    .iter()
    .map(|list| list.iter().map(|s| (*s).to_owned()).collect())
    .collect()
}

/// The list `word` is in (ignoring case) and its place there. The
/// first list that has it wins, so `May` is a short month name.
fn list_position(lists: &[Vec<String>], word: &str) -> Option<(usize, usize)> {
    let word = word.trim();
    lists.iter().enumerate().find_map(|(i, list)| {
        list.iter()
            .position(|entry| entry.eq_ignore_ascii_case(word))
            .map(|pos| (i, pos))
    })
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
    /// The lists words step through.
    lists: Vec<Vec<String>>,
}

impl Series {
    /// Detects the series in `seeds`, which run in the fill direction's
    /// order (top to bottom or left to right), with dates in the 1900
    /// system.
    pub fn new(seeds: Vec<Seed>) -> Self {
        Self::new_in(seeds, DateSystem::From1900)
    }

    /// Like [`Series::new`], with date seeds as serials in `system` and
    /// the default lists.
    pub fn new_in(seeds: Vec<Seed>, system: DateSystem) -> Self {
        Self::with_lists(seeds, system, &default_lists())
    }

    /// Like [`Series::new_in`], stepping words through `lists`.
    pub fn with_lists(seeds: Vec<Seed>, system: DateSystem, lists: &[Vec<String>]) -> Self {
        let mut runs: Vec<Run> = Vec::new();
        let mut run_of = Vec::with_capacity(seeds.len());
        let mut i = 0;
        while i < seeds.len() {
            let len = 1 + seeds[i + 1..]
                .iter()
                .take_while(|s| same_run(&seeds[i], s, lists))
                .count();
            run_of.extend(std::iter::repeat_n(runs.len(), len));
            runs.push(Run {
                start: i,
                len,
                trend: trend(
                    &seeds[i..i + len],
                    seeds[..i]
                        .iter()
                        .chain(&seeds[i + len..])
                        .all(|s| *s == Seed::Empty),
                    system,
                    lists,
                ),
            });
            i += len;
        }
        Self {
            seeds,
            runs,
            run_of,
            system,
            lists: lists.to_vec(),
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
            lists: Vec::new(),
        }
    }

    /// One source cell continued with `values`, which start at the
    /// source cell itself: the cell `n` steps on gets `values[n]`, and
    /// the cells past the last of them nothing.
    pub fn values(seed: Seed, values: Vec<f64>) -> Self {
        Self {
            seeds: vec![seed],
            runs: vec![Run {
                start: 0,
                len: 1,
                trend: Trend::Values(values),
            }],
            run_of: vec![0],
            system: DateSystem::From1900,
            lists: Vec::new(),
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
            Trend::Growth { a, b } => Filled::Number(round((a + b * x).exp())),
            Trend::Dates {
                dates,
                monthly,
                unit,
            } => match kinds::date_at(dates, *monthly, *unit, x as i64) {
                Some(date) => Filled::Number(self.system.from_1900(date)),
                None => Filled::Copy,
            },
            Trend::Weekdays {
                list,
                from,
                step,
                case,
            } => {
                let list = &self.lists[*list];
                Filled::Text(kinds::weekday_name(list, *from, *step, *case, x as i64))
            }
            Trend::Values(values) => match usize::try_from(pos).ok().and_then(|i| values.get(i)) {
                Some(n) => Filled::Number(*n),
                None => Filled::Empty,
            },
            Trend::List {
                list,
                start,
                step,
                case,
            } => {
                let entries = &self.lists[*list];
                let i = (start + step * x as i64).rem_euclid(entries.len() as i64) as usize;
                Filled::Text(case.apply(&entries[i]))
            }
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
                let day = day.map_or(days, |day| (day as f64).min(days));
                Filled::Number(self.system.from_1900(first + day - 1. + time))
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
fn same_run(first: &Seed, next: &Seed, lists: &[Vec<String>]) -> bool {
    match (first, next) {
        (Seed::Number(_), Seed::Number(_))
        | (Seed::Date(_), Seed::Date(_))
        | (Seed::Time(_), Seed::Time(_)) => true,
        (Seed::Counted { prefix: a, .. }, Seed::Counted { prefix: b, .. }) => a == b,
        (Seed::Word(a), Seed::Word(b)) => {
            matches!((list_position(lists, a), list_position(lists, b)),
                (Some((la, _)), Some((lb, _))) if la == lb)
        }
        _ => false,
    }
}

fn trend(run: &[Seed], alone: bool, system: DateSystem, lists: &[Vec<String>]) -> Trend {
    let numbers: Vec<f64> = run
        .iter()
        .filter_map(|s| match s {
            Seed::Number(n) | Seed::Date(n) | Seed::Time(n) => Some(*n),
            Seed::Counted { n, .. } => Some(*n as f64),
            _ => None,
        })
        .collect();
    match &run[0] {
        Seed::Number(_) if run.len() >= 2 || !alone => linear(&numbers),
        Seed::Time(t) if run.len() == 1 => Trend::Linear { a: *t, b: 1. / 24. },
        Seed::Time(_) => linear(&numbers),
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
        Seed::Word(word) => match list_position(lists, word) {
            Some((list, start)) => {
                let len = lists[list].len() as i64;
                let positions: Vec<i64> = run
                    .iter()
                    .filter_map(|s| match s {
                        Seed::Word(w) => list_position(lists, w).map(|(_, p)| p as i64),
                        _ => None,
                    })
                    .collect();
                // The step between the first two, around the list; a
                // step of a whole list is a step of one.
                let step = match positions.get(1) {
                    Some(second) => {
                        let d = (second - positions[0]).rem_euclid(len);
                        if d == 0 { 1 } else { d }
                    }
                    None => 1,
                };
                Trend::List {
                    list,
                    start: start as i64,
                    step,
                    case: Case::of(word),
                }
            }
            None => Trend::Repeat,
        },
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

/// Dates on the same day of the month, or all on its last, a constant number
/// of months apart.
fn months(dates: &[f64], system: DateSystem) -> Option<Trend> {
    let parts: Vec<_> = dates
        .iter()
        .map(|d| serial_to_datetime(system.to_1900(*d)))
        .collect::<Option<_>>()?;
    let first = parts[0];
    let index = |p: &crate::format::DateTime| p.year * 12 + i64::from(p.month);
    let step = index(parts.get(1)?) - index(&first);
    let last = parts.iter().all(|p| {
        date_serial(p.year, index(p) - p.year * 12 + 1, 0)
            == date_serial(p.year, i64::from(p.month), i64::from(p.day))
    });
    let regular = parts.windows(2).all(|w| {
        (last || w[1].day == first.day)
            && (w[1].hour, w[1].minute, w[1].second) == (first.hour, first.minute, first.second)
            && index(&w[1]) - index(&w[0]) == step
    });
    (step != 0 && regular).then(|| Trend::Months {
        year: first.year,
        month: i64::from(first.month),
        day: (!last).then(|| i64::from(first.day)),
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

    fn word(s: &str) -> Seed {
        Seed::Word(s.to_owned())
    }

    #[test]
    fn words_from_lists_step_through_them_in_their_case() {
        let s = Series::new(vec![word("Mon")]);
        assert_eq!(s.at(1), (0, Filled::Text("Tue".into())));
        assert_eq!(s.at(7), (0, Filled::Text("Mon".into())));
        assert_eq!(s.at(-1), (0, Filled::Text("Sun".into())));
        let s = Series::new(vec![word("JAN"), word("MAR")]);
        assert_eq!(s.at(2), (0, Filled::Text("MAY".into())));
        assert_eq!(s.at(3), (1, Filled::Text("JUL".into())));
        let s = Series::new(vec![word("december")]);
        assert_eq!(s.at(1), (0, Filled::Text("january".into())));
        // Words from different lists each carry on their own run; words
        // from none repeat.
        let s = Series::new(vec![word("Mon"), word("Jan")]);
        assert_eq!(s.at(2), (0, Filled::Text("Tue".into())));
        assert_eq!(s.at(3), (1, Filled::Text("Feb".into())));
        let s = Series::new(vec![word("apple")]);
        assert_eq!(s.at(1), (0, Filled::Copy));
        // A custom list.
        let lists = vec![vec!["Low".to_owned(), "Mid".to_owned(), "High".to_owned()]];
        let s = Series::with_lists(vec![word("High")], DateSystem::From1900, &lists);
        assert_eq!(s.at(1), (0, Filled::Text("Low".into())));
        assert_eq!(
            Seed::of("Mon", Some(&CellValue::Text("Mon".into())), false),
            word("Mon")
        );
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
    fn a_number_beside_other_cells_counts() {
        assert_eq!(
            fill(vec![text("a"), num(1.)], 2..6),
            ["copy 0", "2", "copy 0", "3"]
        );
    }

    #[test]
    fn a_time_steps_by_an_hour() {
        let time = NumberFormat::new("hh:mm");
        let nine = CellValue::Number(0.375);
        let seed = Seed::shown("0.375", Some(&nine), Some(&time));
        assert_eq!(seed, Seed::Time(0.375));
        assert_eq!(fill(vec![seed], 3..4), ["0.5"]);
        let day = NumberFormat::new("yyyy-mm-dd hh:mm");
        let seed = Seed::shown("0.375", Some(&nine), Some(&day));
        assert_eq!(seed, Seed::Date(0.375));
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
        assert_eq!(text("plain"), Seed::Word("plain".into()));
    }
}
