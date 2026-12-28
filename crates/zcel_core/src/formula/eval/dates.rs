//! Working days (NETWORKDAYS, WORKDAY), YEARFRAC, week numbers (WEEKNUM,
//! ISOWEEKNUM) and reading dates and times from text (DATEVALUE,
//! TIMEVALUE).

use std::collections::BTreeSet;

use super::{Arg, Eval, MAX_DATE, Result, Value};
use crate::CellError;
use crate::entry::{EntryLocale, Kind, Place, read_number};
use crate::format::{DateTime, date_serial, serial_to_datetime, weekday};

/// Which days of the week are weekend days, indexed by `weekday` (0 is
/// Sunday).
type Weekend = [bool; 7];

const SATURDAY_SUNDAY: Weekend = [true, false, false, false, false, false, true];

/// The weekend of NETWORKDAYS.INTL and WORKDAY.INTL: a number 1-7 for two
/// days from Saturday-Sunday round to Friday-Saturday, 11-17 for one day
/// from Sunday round to Saturday, or seven `0`/`1` characters from Monday.
fn weekend_of(v: &Value) -> Result<Weekend> {
    let mut days = [false; 7];
    match v {
        Value::Blank => return Ok(SATURDAY_SUNDAY),
        Value::Text(t) => {
            let chars: Vec<char> = t.chars().collect();
            if chars.len() != 7 || !chars.iter().all(|c| matches!(c, '0' | '1')) {
                return Err(CellError::Value);
            }
            for (i, c) in chars.iter().enumerate() {
                // The string starts on Monday, weekday numbers on Sunday.
                days[(i + 1) % 7] = *c == '1';
            }
        }
        v => {
            let n = v.to_number()?;
            if n.fract() != 0. {
                return Err(CellError::Value);
            }
            match n as i64 {
                k @ 1..=7 => {
                    // 1 is Saturday-Sunday, 2 Sunday-Monday, ... 7 Friday-Saturday.
                    let first = (k as usize + 5) % 7;
                    days[first] = true;
                    days[(first + 1) % 7] = true;
                }
                // 11 is Sunday only, 12 Monday, ... 17 Saturday.
                k @ 11..=17 => days[(k - 11) as usize] = true,
                _ => return Err(CellError::Value),
            }
        }
    }
    Ok(days)
}

pub(super) fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub(super) fn last_of_february(d: &DateTime) -> bool {
    d.month == 2 && d.day == if is_leap(d.year) { 29 } else { 28 }
}

/// The fraction of a year between two dates (`from <= to`) under one of
/// Excel's day-count bases.
pub(super) fn year_fraction(from: f64, to: f64, basis: i64) -> Result<f64> {
    let (a, b) = (
        serial_to_datetime(from).ok_or(CellError::Num)?,
        serial_to_datetime(to).ok_or(CellError::Num)?,
    );
    let days = to - from;
    let thirty_360 = |d1: u32, d2: u32| {
        let months = (b.year - a.year) * 12 + i64::from(b.month) - i64::from(a.month);
        (months * 30 + i64::from(d2) - i64::from(d1)) as f64 / 360.
    };
    Ok(match basis {
        // US (NASD) 30/360, with Excel's rules for the end of February.
        0 => {
            let (mut d1, mut d2) = (a.day, b.day);
            if last_of_february(&a) && last_of_february(&b) {
                d2 = 30;
            }
            if last_of_february(&a) {
                d1 = 30;
            }
            // The 31st stays the 31st after the end of a February: Excel
            // looks at the first date's own day here.
            if d2 == 31 && a.day >= 30 {
                d2 = 30;
            }
            if d1 == 31 {
                d1 = 30;
            }
            thirty_360(d1, d2)
        }
        // Actual/actual: the length of the year(s) the dates fall in.
        1 => {
            let within_a_year =
                a.year == b.year || (b.year == a.year + 1 && (a.month, a.day) >= (b.month, b.day));
            if within_a_year {
                let feb29 = (a.year..=b.year).any(|y| {
                    is_leap(y) && {
                        let leap_day = date_serial(y, 2, 29);
                        (from..=to).contains(&leap_day)
                    }
                });
                let leap = (a.year == b.year && is_leap(a.year)) || feb29;
                days / if leap { 366. } else { 365. }
            } else {
                let years = (b.year - a.year + 1) as f64;
                let span = date_serial(b.year + 1, 1, 1) - date_serial(a.year, 1, 1);
                days / (span / years)
            }
        }
        2 => days / 360.,
        3 => days / 365.,
        // European 30/360.
        4 => thirty_360(a.day.min(30), b.day.min(30)),
        _ => return Err(CellError::Num),
    })
}

/// A date, a time or both read from text, as a serial in the 1900 system.
fn moment(s: &str) -> Result<f64> {
    read_number(s, Place::Function, &EntryLocale::EN_US)
        .filter(|r| r.kind != Kind::Amount)
        .map(|r| r.number)
        .ok_or(CellError::Value)
}

impl Eval<'_> {
    /// The truncated serials of a holidays argument.
    fn holidays(&self, arg: Option<&Arg>) -> Result<BTreeSet<i64>> {
        let mut out = BTreeSet::new();
        if let Some(arg) = arg {
            if matches!(arg, Arg::Value(Value::Blank)) {
                return Ok(out);
            }
            let system = self.cells.date_system();
            self.numbers(std::slice::from_ref(arg), |n| {
                out.insert(system.to_1900(n).trunc() as i64);
            })?;
        }
        Ok(out)
    }

    pub(super) fn dates(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let num = |i: usize| self.arg_scalar(&args[i]).to_number();
        // Dates are worked on as 1900 serials, whatever the book's system.
        let serial = |i: usize| {
            let n = self.to_1900(num(i)?.trunc());
            if (0. ..=MAX_DATE).contains(&n) {
                Ok(n)
            } else {
                Err(CellError::Num)
            }
        };
        let text = |i: usize| match self.arg_scalar(&args[i]).check()? {
            Value::Text(s) => Ok(s),
            _ => Err(CellError::Value),
        };
        Ok(Value::number(match name {
            "NETWORKDAYS" | "NETWORKDAYS.INTL" => {
                let (start, end) = (serial(0)?, serial(1)?);
                let intl = name.ends_with("INTL");
                let weekend = if intl {
                    weekend_of(&args.get(2).map_or(Value::Blank, |a| self.arg_scalar(a)))?
                } else {
                    SATURDAY_SUNDAY
                };
                let off_day = |day: f64| weekend[weekday(day)];
                let holidays = self.holidays(args.get(if intl { 3 } else { 2 }))?;
                let (lo, hi) = (start.min(end), start.max(end));
                let days = hi - lo + 1.;
                let weeks = (days / 7.).floor();
                let per_week = weekend.iter().filter(|w| !**w).count() as f64;
                let mut count = weeks * per_week;
                let mut day = lo + weeks * 7.;
                while day <= hi {
                    count += f64::from(u8::from(!off_day(day)));
                    day += 1.;
                }
                let off = holidays
                    .range(lo as i64..=hi as i64)
                    .filter(|h| !off_day(**h as f64))
                    .count();
                let count = count - off as f64;
                if start > end { -count } else { count }
            }
            "WORKDAY" | "WORKDAY.INTL" => {
                let start = serial(0)?;
                let days = num(1)?.trunc();
                if days.abs() > MAX_DATE {
                    return Err(CellError::Num);
                }
                let intl = name.ends_with("INTL");
                let weekend = if intl {
                    weekend_of(&args.get(2).map_or(Value::Blank, |a| self.arg_scalar(a)))?
                } else {
                    SATURDAY_SUNDAY
                };
                if weekend.iter().all(|w| *w) {
                    return Err(CellError::Value);
                }
                let holidays = self.holidays(args.get(if intl { 3 } else { 2 }))?;
                let step = if days < 0. { -1. } else { 1. };
                if !super::spend(4 * days.abs() as u64) {
                    return Err(CellError::Num);
                }
                let (mut day, mut left) = (start, days.abs());
                while left > 0. {
                    day += step;
                    if self.to_book_serial(day) < 0. || day > MAX_DATE {
                        return Err(CellError::Num);
                    }
                    if !weekend[weekday(day)] && !holidays.contains(&(day as i64)) {
                        left -= 1.;
                    }
                }
                self.to_book_serial(day)
            }
            "DAYS360" => {
                let (a, b) = (
                    serial_to_datetime(serial(0)?).ok_or(CellError::Num)?,
                    serial_to_datetime(serial(1)?).ok_or(CellError::Num)?,
                );
                let european = match args.get(2) {
                    Some(Arg::Value(Value::Blank)) | None => false,
                    Some(arg) => self.arg_scalar(arg).to_bool()?,
                };
                let (mut d1, mut d2) = (a.day, b.day);
                if european {
                    d1 = d1.min(30);
                    d2 = d2.min(30);
                } else {
                    // US (NASD): the last day of February counts as the 30th,
                    // and a 31st at the end moves to the 30th only when the
                    // start already is the 30th.
                    if last_of_february(&a) {
                        d1 = 30;
                    }
                    if d1 == 31 {
                        d1 = 30;
                    }
                    if d2 == 31 && d1 >= 30 {
                        d2 = 30;
                    }
                }
                let months = (b.year - a.year) * 12 + i64::from(b.month) - i64::from(a.month);
                (months * 30 + i64::from(d2) - i64::from(d1)) as f64
            }
            "YEARFRAC" => {
                let (a, b) = (serial(0)?, serial(1)?);
                let basis = self.opt_number(args, 2, 0.)?.trunc() as i64;
                year_fraction(a.min(b), a.max(b), basis)?
            }
            "WEEKNUM" => {
                let day = serial(0)?;
                let kind = self.opt_number(args, 1, 1.)?.trunc() as i64;
                // The day weeks start on, 0 for Sunday.
                let first = match kind {
                    1 | 17 => 0,
                    2 | 11 => 1,
                    12..=16 => kind - 10,
                    21 => return Ok(Value::Number(iso_week(day))),
                    _ => return Err(CellError::Num),
                };
                let year = serial_to_datetime(day).ok_or(CellError::Num)?.year;
                let jan1 = date_serial(year, 1, 1);
                let lead = (weekday(jan1) as i64 - first).rem_euclid(7) as f64;
                ((day - jan1 + lead) / 7.).floor() + 1.
            }
            "ISOWEEKNUM" => iso_week(serial(0)?),
            "DATEVALUE" => {
                let moment = moment(&text(0)?)?;
                // A time alone is on no day.
                match moment < 1. {
                    true => 0.,
                    false => Some(self.to_book_serial(moment.floor()))
                        .filter(|serial| *serial >= 0.)
                        .ok_or(CellError::Value)?,
                }
            }
            "TIMEVALUE" => {
                let n = moment(&text(0)?)?;
                n - n.floor()
            }
            _ => return Err(CellError::Name),
        }))
    }
}

/// The ISO 8601 week of a date: weeks start on Monday, and week 1 holds
/// the year's first Thursday.
fn iso_week(day: f64) -> f64 {
    let monday_based = (weekday(day) + 6) % 7; // 0 is Monday
    let thursday = day - monday_based as f64 + 3.;
    let year = serial_to_datetime(thursday).map_or(1900, |d| d.year);
    ((thursday - date_serial(year, 1, 1)) / 7.).floor() + 1.
}
