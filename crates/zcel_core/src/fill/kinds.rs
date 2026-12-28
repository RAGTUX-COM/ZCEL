//! The choices of the AutoFill menus: a fill that copies, counts, goes by
//! days, weekdays, months or years, or follows a trend whatever the cells
//! hold. What each gives was read from Excel
//! (`tools/oracle/windows/cell-helpers.ps1`); what a choice does not fit is
//! copied.

use super::{
    Case, Run, Seed, Series, Trend, dates_of, default_lists, evenly_apart, line_through, linear,
    list_of, months,
};
use crate::DateSystem;
use crate::format::{date_serial, serial_to_datetime};
use crate::series::{DateUnit, add_weekdays};

/// How a fill goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FillKind {
    /// As the fill handle does by itself: series go on, and a number alone
    /// is copied.
    #[default]
    Auto,
    Copy,
    /// The same, but a number alone counts too.
    Series,
    Days,
    Weekdays,
    Months,
    Years,
    Linear,
    Growth,
}

/// Which choices give anything but a copy of some cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FillOffers {
    pub series: bool,
    /// Fill Days and Fill Weekdays.
    pub days: bool,
    pub months: bool,
    pub years: bool,
    pub linear: bool,
    pub growth: bool,
    /// What the fill handle does by itself is Fill Series.
    pub counts: bool,
}

impl FillOffers {
    /// Those of the cells of one lane, a number by itself being copied when
    /// it is `alone` (see [`Series::of_kind`]).
    pub fn of(seeds: &[Seed], lists: &[Vec<String>], alone: bool) -> Self {
        let mut offers = Self::default();
        for (i, seed) in seeds.iter().enumerate() {
            let number = matches!(seed, Seed::Number(_));
            let date = matches!(seed, Seed::Date(_));
            let word = match seed {
                Seed::Word(word) => list_of(lists, &[word]).map(|list| &lists[list]),
                _ => None,
            };
            let counted = matches!(seed, Seed::Counted(_) | Seed::Time(_));
            let days = word.is_some_and(|list| is_days(list));
            offers.series |= number || date || counted || word.is_some();
            offers.counts |= date
                || counted
                || word.is_some()
                || (number && (!alone || matches!(seeds.get(i + 1), Some(Seed::Number(_)))));
            offers.days |= date || days;
            offers.months |= date || word.is_some_and(|list| is_months(list));
            offers.years |= date;
            offers.linear |= number;
            offers.growth |= number && matches!(seeds.get(i + 1), Some(Seed::Number(_)));
        }
        offers
    }

    /// What either offers.
    pub fn or(self, other: Self) -> Self {
        Self {
            series: self.series || other.series,
            days: self.days || other.days,
            months: self.months || other.months,
            years: self.years || other.years,
            linear: self.linear || other.linear,
            growth: self.growth || other.growth,
            counts: self.counts || other.counts,
        }
    }
}

fn is_days(list: &[String]) -> bool {
    default_lists()[..2].iter().any(|l| l == list)
}

fn is_months(list: &[String]) -> bool {
    default_lists()[2..].iter().any(|l| l == list)
}

impl Series {
    /// The series `seeds` start, one lane of the cells filled from, going
    /// on as `kind` says. A number that is no series with those next to it
    /// counts all the same, unless it is `alone`: the only cell there is, or
    /// one of several lanes with numbers.
    pub fn of_kind(
        seeds: Vec<Seed>,
        system: DateSystem,
        lists: &[Vec<String>],
        kind: FillKind,
        alone: bool,
    ) -> Self {
        if kind == FillKind::Copy {
            return Self::repeat(seeds);
        }
        let mut series = Self::lane(seeds, system, lists, alone);
        for run in &mut series.runs {
            let seeds: Vec<Seed> = run.cells.iter().map(|i| series.seeds[*i].clone()).collect();
            run.trend = trend_of(run, &seeds, system, &series.lists, kind);
        }
        series.go_through(|_| match kind {
            FillKind::Linear => Some(line_through),
            FillKind::Growth => Some(growth),
            _ => None,
        });
        series
    }
}

fn trend_of(
    run: &Run,
    seeds: &[Seed],
    system: DateSystem,
    lists: &[Vec<String>],
    kind: FillKind,
) -> Trend {
    let numbers: Vec<f64> = match seeds[0] {
        // Going by the calendar, dates lose their time.
        Seed::Date(_) => dates_of(seeds).iter().map(|d| d.floor()).collect(),
        _ => seeds
            .iter()
            .filter_map(|s| match s {
                Seed::Number(n) => Some(*n),
                _ => None,
            })
            .collect(),
    };
    let by = |unit| Trend::Dates {
        dates: numbers.iter().map(|d| system.to_1900(*d)).collect(),
        monthly: match months(&numbers, system) {
            Some(Trend::Months { step, .. }) => Some(step),
            _ => None,
        },
        unit,
    };
    let list = match &run.trend {
        Trend::List { list, .. } => Some(&lists[*list]),
        _ => None,
    };
    let own = || run.trend.clone();
    match (kind, &seeds[0]) {
        (FillKind::Auto, _) => own(),
        (FillKind::Series, Seed::Number(_)) if seeds.len() == 1 => linear(&numbers),
        (FillKind::Series, _) => own(),
        (FillKind::Linear, Seed::Number(_)) => linear(&numbers),
        (FillKind::Growth, Seed::Number(_)) if seeds.len() > 1 => {
            let points = numbers.iter().enumerate();
            growth(&points.map(|(x, y)| (x as f64, *y)).collect::<Vec<_>>())
        }
        (
            FillKind::Days | FillKind::Weekdays | FillKind::Months | FillKind::Years,
            Seed::Date(_),
        ) if own() == Trend::Repeat => Trend::Repeat,
        // Three months in a row are no days in a row.
        (FillKind::Days, Seed::Date(_)) if evenly_apart(&numbers) => linear(&numbers),
        (FillKind::Days, Seed::Date(_)) => months(&numbers, system).unwrap_or(Trend::Repeat),
        (FillKind::Weekdays, Seed::Date(_)) => by(DateUnit::Weekday),
        (FillKind::Months, Seed::Date(_)) => by(DateUnit::Month),
        (FillKind::Years, Seed::Date(_)) => by(DateUnit::Year),
        (FillKind::Days, _) if list.is_some_and(|l| is_days(l)) => own(),
        (FillKind::Months, _) if list.is_some_and(|l| is_months(l)) => own(),
        (FillKind::Weekdays, _) if list.is_some_and(|l| is_days(l)) => weekday_names(own()),
        _ => Trend::Repeat,
    }
}

/// Names of days going on over weekdays alone, the first two as many of
/// them apart as they are.
fn weekday_names(days: Trend) -> Trend {
    let Trend::List {
        list,
        start,
        step: apart,
        case,
    } = days
    else {
        return days;
    };
    let from = day_named(start);
    let second = (start + apart).rem_euclid(7);
    let step = (1..=5)
        .find(|n| name_of_day(add_weekdays(from, *n)) == second)
        .unwrap_or(1);
    Trend::Weekdays {
        list,
        from,
        step,
        case,
    }
}

/// A day whose name is the one at `at` of a list from Sunday on. Serial 1
/// is a Sunday.
fn day_named(at: i64) -> f64 {
    (7_001 + at) as f64
}

/// Where the name of a day is in such a list.
pub(super) fn name_of_day(serial: f64) -> i64 {
    (serial as i64 - 1).rem_euclid(7)
}

/// The curve `a·bˣ` nearest to the numbers. With one of them not above zero
/// there is none, and Excel fills in zeros.
fn growth(points: &[(f64, f64)]) -> Trend {
    if points.iter().any(|(_, y)| *y <= 0.) {
        return Trend::Linear { a: 0., b: 0. };
    }
    let logs: Vec<(f64, f64)> = points.iter().map(|(x, y)| (*x, y.ln())).collect();
    match line_through(&logs) {
        Trend::Linear { a, b } => Trend::Growth { a, b },
        other => other,
    }
}

/// The last day of the month `date` is in, for one on that day.
fn is_month_end(year: i64, month: i64, day: i64) -> bool {
    date_serial(year, month, day + 1) == date_serial(year, month + 1, 1)
}

/// `serial` moved on by `n` months: the last day of a month to the last day
/// of another, and any other to the same day, or the last where there is
/// none such. With `past`, the days a short month lacks are counted on into
/// the next instead.
fn by_months(serial: f64, n: i64, past: bool) -> Option<f64> {
    let d = serial_to_datetime(serial)?;
    let (month, day) = (i64::from(d.month), i64::from(d.day));
    let last = date_serial(d.year, month + n + 1, 1) - 1.;
    let same = date_serial(d.year, month + n, day);
    let to = match is_month_end(d.year, month, day) {
        true => last,
        false if past => same,
        false => same.min(last),
    };
    Some(to + (serial - serial.floor()))
}

/// The `x`th date, counted from the first of `dates` (in the 1900 system),
/// which are `monthly` months apart when they are whole months apart.
pub(super) fn date_at(dates: &[f64], monthly: Option<i64>, unit: DateUnit, x: i64) -> Option<f64> {
    let (first, len) = (*dates.first()?, dates.len() as i64);
    let (cycle, i) = (x.div_euclid(len), x.rem_euclid(len));
    if unit == DateUnit::Weekday {
        // A weekend gives way to the Friday before it.
        let weekday = |date: f64| match name_of_day(date.floor()) {
            0 => date - 2.,
            6 => date - 1.,
            _ => date,
        };
        if let Some(step) = monthly {
            return by_months(first, step * x, false).map(weekday);
        }
        for (step, way) in [(1., 1), (-1., -1)] {
            if dates.windows(2).all(|d| d[1] - d[0] == step) {
                return Some(add_weekdays(first, way * x));
            }
        }
        // The same days a week on, or those more than a week apart a month.
        let date = dates[i as usize];
        return match (dates.last()? - first).abs() {
            0. => Some(date),
            apart if apart <= 7. => Some(weekday(date + 7. * cycle as f64)),
            _ => by_months(date, cycle, false).map(weekday),
        };
    }
    let months = if unit == DateUnit::Year { 12 } else { 1 };
    match monthly {
        Some(step) if step % months == 0 => by_months(first, step * x, false),
        Some(step) => by_months(first, months * cycle + step * i, false),
        None if i == 0 => by_months(first, months * cycle, false),
        // As many days after the first as they were.
        None => Some(by_months(first, months * cycle, true)? + dates[i as usize] - first),
    }
}

/// An entry of a list of days, `step` weekdays at a time.
pub(super) fn weekday_name(list: &[String], from: f64, step: i64, case: Case, x: i64) -> String {
    case.apply(&list[name_of_day(add_weekdays(from, step * x)) as usize])
}

#[cfg(test)]
mod tests {
    use super::super::Filled;
    use super::*;
    use crate::{Book, CellRef, NumberFormat};

    const EXCEL: &str = include_str!("../../tests/oracle/fill-kinds.txt");
    const MORE: &str = include_str!("../../tests/oracle/fill-more.txt");

    /// Every fill Excel was watched at: what was in the cells, the choice,
    /// down or up, and what came of it, cell after cell away from them.
    #[test]
    fn each_choice_fills_as_excel_does() {
        let mut cases = 0;
        for line in EXCEL.lines().filter(|l| !l.starts_with('#')) {
            let parts: Vec<&str> = line.split('|').collect();
            let [way, format, cells, kind, wanted] = parts[..] else {
                panic!("{line}");
            };
            let kind = match kind {
                "default" => FillKind::Auto,
                "copy" => FillKind::Copy,
                "series" => FillKind::Series,
                "days" => FillKind::Days,
                "weekdays" => FillKind::Weekdays,
                "months" => FillKind::Months,
                "years" => FillKind::Years,
                "linear" => FillKind::Linear,
                "growth" => FillKind::Growth,
                other => panic!("{other}"),
            };
            let mut book = Book::new();
            let sheet = book.first_sheet();
            let seeds: Vec<Seed> = cells
                .split(',')
                .enumerate()
                .map(|(row, input)| {
                    let at = CellRef::new(row as u32, 0);
                    book.set_input(sheet, at, input).unwrap();
                    let value = book.get(sheet, at);
                    let format = matches!(value, Some(crate::CellValue::Number(_)))
                        .then(|| NumberFormat::new(format));
                    Seed::shown(input, value, format.as_ref())
                })
                .collect();
            let len = seeds.len() as i64;
            let series = Series::of_kind(
                seeds,
                DateSystem::From1900,
                &default_lists(),
                kind,
                len == 1,
            );
            for (i, wanted) in wanted.split(',').enumerate() {
                let i = i as i64;
                let at = if way == "up" { -1 - i } else { len + i };
                let got = match series.at(at) {
                    (from, Filled::Copy) => cells.split(',').nth(from).unwrap().to_owned(),
                    (_, Filled::Number(n)) => n.to_string(),
                    (_, Filled::Text(text)) => text,
                    (_, Filled::Empty) => String::new(),
                };
                match (got.parse::<f64>(), wanted.parse::<f64>()) {
                    (Ok(got), Ok(wanted)) => assert!(
                        (got - wanted).abs() <= 1e-12 * wanted.abs().max(1.),
                        "{line}: {got} for {wanted}"
                    ),
                    _ => assert_eq!(got, wanted, "{line}"),
                }
                cases += 1;
            }
        }
        assert!(cases > 900, "{cases}");
    }

    /// More of them, among them what counts in texts, lists out of step,
    /// dates with a time, going back past zero, and blocks of several
    /// lanes.
    #[test]
    fn more_cells_fill_as_excel_does() {
        let lists = default_lists();
        let seed = |cell: &str| {
            let (format, input) = match cell.split_at_checked(1) {
                Some(("d", n)) if n.starts_with(|c: char| c.is_ascii_digit()) => ("yyyy-mm-dd", n),
                Some(("D", n)) if n.starts_with(|c: char| c.is_ascii_digit()) => {
                    ("yyyy-mm-dd hh:mm", n)
                }
                Some(("t", n)) if n.starts_with(['0', '.']) => ("hh:mm", n),
                Some(("T", n)) if n.contains('.') || n == "2" => ("[h]:mm", n),
                _ => ("General", cell),
            };
            let mut book = Book::new();
            let (sheet, at) = (book.first_sheet(), CellRef::new(0, 0));
            book.set_input(sheet, at, input).unwrap();
            let value = book.get(sheet, at);
            let number = matches!(value, Some(crate::CellValue::Number(_)));
            let format = number.then(|| NumberFormat::new(format));
            (input.to_owned(), Seed::shown(input, value, format.as_ref()))
        };
        let mut wrong = Vec::new();
        let mut cases = 0;
        for line in MORE.lines().filter(|l| !l.starts_with('#')) {
            let parts: Vec<&str> = line.split('|').collect();
            let [way, kind, block, wanted] = parts[..] else {
                panic!("{line}");
            };
            let kind = match kind {
                "default" => FillKind::Auto,
                "copy" => FillKind::Copy,
                "series" => FillKind::Series,
                "days" => FillKind::Days,
                "weekdays" => FillKind::Weekdays,
                "months" => FillKind::Months,
                "years" => FillKind::Years,
                "linear" => FillKind::Linear,
                "growth" => FillKind::Growth,
                other => panic!("{other}"),
            };
            type Lane = Vec<(String, Seed)>;
            let lanes = block
                .split(';')
                .map(|lane| lane.split(',').map(seed).collect());
            let lanes: Vec<Lane> = lanes.collect();
            let number = |lane: &Lane| lane.iter().any(|(_, s)| matches!(s, Seed::Number(_)));
            let numbers = lanes.iter().filter(|lane| number(lane)).count();
            let deep = lanes.iter().map(Vec::len).max().unwrap() as i64;
            for (lane, wanted) in lanes.iter().zip(wanted.split(';')) {
                let mut seeds: Vec<Seed> = lane.iter().map(|(_, s)| s.clone()).collect();
                seeds.resize(deep as usize, Seed::Empty);
                let alone = numbers > usize::from(number(lane));
                let alone = alone || (lanes.len() == 1 && deep == 1);
                let series = Series::of_kind(seeds, DateSystem::From1900, &lists, kind, alone);
                let got = (0..wanted.split(',').count() as i64).map(|i| {
                    let at = if way == "up" { -1 - i } else { deep + i };
                    match series.at(at) {
                        (from, Filled::Copy) => lane[from].0.clone(),
                        (_, Filled::Number(n)) => crate::format_general(n),
                        (_, Filled::Text(text)) => text,
                        (_, Filled::Empty) => String::new(),
                    }
                });
                let got: Vec<String> = got.collect();
                let same = got.iter().zip(wanted.split(',')).all(|(got, wanted)| {
                    match (got.parse::<f64>(), wanted.parse::<f64>()) {
                        (Ok(got), Ok(wanted)) => {
                            (got - wanted).abs() <= 1e-12 * wanted.abs().max(1.)
                        }
                        _ => got == wanted,
                    }
                });
                if !same {
                    wrong.push(format!("{line}\n    {}", got.join(",")));
                }
                cases += 1;
            }
        }
        assert!(
            wrong.is_empty(),
            "{} of {cases}:\n{}",
            wrong.len(),
            wrong.join("\n")
        );
        assert!(cases > 800, "{cases}");
    }

    #[test]
    fn what_a_choice_does_not_fit_is_not_offered() {
        let lists = default_lists();
        let of = |seeds: &[Seed]| FillOffers::of(seeds, &lists, seeds.len() == 1);
        let word = |w: &str| Seed::Word(w.to_owned());
        assert_eq!(
            of(&[word("x"), Seed::Copy, Seed::Empty]),
            FillOffers::default()
        );
        let one = of(&[Seed::Number(1.)]);
        assert!(one.series && one.linear && !one.counts && !one.growth && !one.days);
        let two = of(&[Seed::Number(1.), Seed::Number(2.)]);
        assert!(two.counts && two.growth);
        let date = of(&[Seed::Date(46_000.)]);
        assert!(date.days && date.months && date.years && !date.linear);
        let day = of(&[word("mon")]);
        assert!(day.days && !day.months && !day.years);
        assert!(of(&[word("January")]).months);
        assert!(one.or(day).days);
    }
}
