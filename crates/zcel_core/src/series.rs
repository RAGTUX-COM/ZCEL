//! Fill > Series: the numbers Excel's Series dialog writes along the
//! rows or columns of a selection.
//!
//! The rules were read from Excel for Windows (`Range.DataSeries`; see
//! `tools/oracle/windows/series.ps1` and `tests/series_oracle.rs`). Each
//! row or column is a series of its own, starting from the number in its
//! first cell; one that starts with anything else is left alone. The
//! values are `start + step * n` (linear), `start * step ^ n` (growth) or
//! the start date moved on by `step * n` days, weekdays, months or years.
//! A stop value ends the series at the last value not past it and leaves
//! the cells after it as they were; with a stop value, a series of one
//! cell grows as far as it needs. With Trend the step is not used: the
//! line (or, for growth, the exponential curve) that best fits the
//! numbers already in the series replaces all of its cells.

use crate::format::{date_serial, serial_to_datetime};
use crate::{Book, CellRange, CellRef, CellValue, DateSystem, NumberFormat, SheetId};

/// What a date series steps by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DateUnit {
    #[default]
    Day,
    Weekday,
    Month,
    Year,
}

/// The dialog's Type, but for AutoFill, which is the fill handle's fill
/// ([`crate::fill`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SeriesKind {
    #[default]
    Linear,
    Growth,
    Date(DateUnit),
}

/// The dialog's choices for one series.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SeriesChoices {
    pub kind: SeriesKind,
    pub step: f64,
    pub stop: Option<f64>,
    pub trend: bool,
}

/// Rounds to the 15 significant digits spreadsheets show.
fn round(n: f64) -> f64 {
    format!("{n:.14e}").parse().unwrap_or(n)
}

/// `serial` (in the 1900 system) moved on by `n` weekdays. From a
/// weekend the first step lands on the Monday after, or going back the
/// Friday before.
pub(crate) fn add_weekdays(serial: f64, n: i64) -> f64 {
    let day = serial.floor();
    // Excel's serial 1 is a Sunday; 0 here is a Monday.
    let weekday = (day as i64 - 2).rem_euclid(7);
    let (mut day, mut weekday) = (day as i64, weekday);
    if weekday > 4 && n != 0 {
        // Onto the weekday the count starts from.
        let to = if n > 0 { 4 } else { 7 };
        day += to - weekday;
        weekday = to % 7;
    }
    let total = weekday + n;
    let monday = day - weekday;
    (monday + total.div_euclid(5) * 7 + total.rem_euclid(5)) as f64 + (serial - serial.floor())
}

/// `serial` (in the 1900 system) moved on by `n` months, on the same
/// day of the month or the month's last.
fn add_months(serial: f64, n: i64) -> Option<f64> {
    let date = serial_to_datetime(serial)?;
    let month = i64::from(date.month) + n;
    let first = date_serial(date.year, month, 1);
    let days = date_serial(date.year, month + 1, 1) - first;
    Some(first + f64::from(date.day).min(days) - 1. + (serial - serial.floor()))
}

/// The least-squares line through `points` as (value at 0, slope).
fn fit(points: &[(f64, f64)]) -> (f64, f64) {
    let n = points.len() as f64;
    let (mean_x, mean_y) = (
        points.iter().map(|p| p.0).sum::<f64>() / n,
        points.iter().map(|p| p.1).sum::<f64>() / n,
    );
    let sxx: f64 = points.iter().map(|p| (p.0 - mean_x).powi(2)).sum();
    let sxy: f64 = points.iter().map(|p| (p.0 - mean_x) * (p.1 - mean_y)).sum();
    let slope = sxy / sxx;
    (mean_y - slope * mean_x, slope)
}

/// The values of one series, the first cell's included, given the
/// numbers its cells hold now (`None` for a cell without a number).
/// `room` is how many cells a series of one cell may grow to when it has
/// a stop value. `None` when the series is left alone; the result may be
/// shorter than the cells, the rest of which stay as they are.
pub fn series_values(
    cells: &[Option<f64>],
    choices: &SeriesChoices,
    room: usize,
    system: DateSystem,
) -> Option<Vec<f64>> {
    if choices.trend && !matches!(choices.kind, SeriesKind::Date(_)) {
        return trend_values(cells, choices);
    }
    let start = (*cells.first()?)?;
    let len = match choices.stop {
        Some(_) if cells.len() == 1 => room.max(1),
        _ => cells.len(),
    };
    let step = choices.step;
    let value = |n: f64| -> Option<f64> {
        Some(match choices.kind {
            SeriesKind::Linear | SeriesKind::Date(DateUnit::Day) => round(start + step * n),
            SeriesKind::Growth => round(start * step.powf(n)),
            SeriesKind::Date(unit) => {
                let moved = (step * n).trunc() as i64;
                let from = system.to_1900(start);
                system.from_1900(match unit {
                    DateUnit::Weekday => add_weekdays(from, moved),
                    DateUnit::Month => add_months(from, moved)?,
                    _ => add_months(from, moved.checked_mul(12)?)?,
                })
            }
        })
    };
    // Which way the values go decides the side of the stop value they
    // may not pass.
    let falling = match choices.kind {
        SeriesKind::Growth => (start < 0.) != (step.abs() < 1.),
        _ => step < 0.,
    };
    let mut out = vec![start];
    // A series that stays where it is never comes to its stop value: one
    // cell is not continued to the sheet's edge, as Excel does not.
    let still = match choices.kind {
        SeriesKind::Growth => step.abs() == 1. || start == 0.,
        _ => step == 0.,
    };
    if cells.len() == 1 && still {
        return Some(out);
    }
    for n in 1..len {
        let Some(v) = value(n as f64) else { break };
        if !v.is_finite() {
            break;
        }
        if let Some(stop) = choices.stop {
            let past = match choices.kind {
                SeriesKind::Growth if step < 0. => v.abs() > stop.abs(),
                _ if falling => v < stop,
                _ => v > stop,
            };
            if past {
                break;
            }
        }
        out.push(v);
    }
    Some(out)
}

fn trend_values(cells: &[Option<f64>], choices: &SeriesChoices) -> Option<Vec<f64>> {
    let growth = choices.kind == SeriesKind::Growth;
    let mut points = Vec::new();
    for (i, cell) in cells.iter().enumerate() {
        if let Some(y) = cell {
            if growth && *y <= 0. {
                return None;
            }
            points.push((i as f64, if growth { y.ln() } else { *y }));
        }
    }
    let (at_zero, slope) = match points.as_slice() {
        [] => return None,
        // One number alone steps by the step value.
        [(x, y)] => {
            let slope = if growth {
                choices.step.ln()
            } else {
                choices.step
            };
            if !slope.is_finite() {
                return None;
            }
            (y - slope * x, slope)
        }
        _ => fit(&points),
    };
    Some(
        (0..cells.len())
            .map(|i| {
                let y = at_zero + slope * i as f64;
                if growth { y.exp() } else { y }
            })
            .collect(),
    )
}

/// How the dialog opens for a selection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SeriesOpening {
    /// Series in Rows, rather than Columns.
    pub rows: bool,
    pub kind: SeriesKind,
    pub step: f64,
}

/// The choices Excel's dialog opens with for `selection`: series in
/// columns when it is taller than wide, the Date type when its first
/// cell is a date, and the step from its first cell to the next.
pub fn series_opening(book: &Book, sheet: SheetId, selection: CellRange) -> SeriesOpening {
    let rows = selection.cols() >= selection.rows();
    let first = selection.start;
    let second = if rows {
        CellRef::new(first.row, first.col + 1)
    } else {
        CellRef::new(first.row + 1, first.col)
    };
    let number = |at: CellRef| match book.get(sheet, at) {
        Some(CellValue::Number(n)) => Some(*n),
        _ => None,
    };
    let is_date = |at: CellRef| {
        book.format_at(sheet, at)
            .is_some_and(NumberFormat::has_calendar_date)
    };
    let pair = match (number(first), number(second)) {
        (Some(a), Some(b)) if selection.contains(second) => Some((a, b)),
        _ => None,
    };
    if number(first).is_none() || !is_date(first) {
        let step = pair.map_or(1., |(a, b)| round(b - a));
        return SeriesOpening {
            rows,
            kind: SeriesKind::Linear,
            step,
        };
    }
    let system = book.date_system();
    let months = pair.and_then(|(a, b)| {
        let (a, b) = (
            serial_to_datetime(system.to_1900(a))?,
            serial_to_datetime(system.to_1900(b))?,
        );
        let apart = (b.year * 12 + i64::from(b.month)) - (a.year * 12 + i64::from(a.month));
        let same_day = a.day == b.day
            || add_months(date_serial(a.year, a.month.into(), a.day.into()), apart)
                == Some(date_serial(b.year, b.month.into(), b.day.into()));
        (apart != 0 && same_day).then_some(apart)
    });
    let (unit, step) = match (months, pair) {
        (Some(m), _) if m % 12 == 0 => (DateUnit::Year, (m / 12) as f64),
        (Some(m), _) => (DateUnit::Month, m as f64),
        (None, Some((a, b))) => (DateUnit::Day, round(b - a)),
        (None, None) => (DateUnit::Day, 1.),
    };
    SeriesOpening {
        rows,
        kind: SeriesKind::Date(unit),
        step,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_series_that_does_not_move_stays_in_its_cell() {
        // Range.DataSeries on one cell with a stop value: Excel fills
        // nothing for a growth step of 1 and refuses a linear step of 0.
        let one = |kind, step| {
            let choices = SeriesChoices {
                kind,
                step,
                stop: Some(5.),
                trend: false,
            };
            series_values(&[Some(1.)], &choices, 1_048_576, DateSystem::From1900)
        };
        assert_eq!(one(SeriesKind::Linear, 0.), Some(vec![1.]));
        assert_eq!(one(SeriesKind::Growth, 1.), Some(vec![1.]));
        assert_eq!(one(SeriesKind::Linear, 1.), Some(vec![1., 2., 3., 4., 5.]));
    }
}
