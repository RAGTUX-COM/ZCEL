//! What the formula bar shows of a constant, which is what editing the
//! cell starts from: not what was typed, but the value written the way
//! the cell's format is entered.

use super::{EntryLocale, general_edit};
use crate::NumberFormat;
use crate::format::{DateSystem, serial_to_datetime};

/// `n` as the formula bar shows it in a cell with `format`: a percentage
/// with its sign, a date as the system's short date, a time to the
/// second, and any other number in full, whatever its format.
pub fn edit_number(
    n: f64,
    format: Option<&NumberFormat>,
    locale: &EntryLocale,
    system: DateSystem,
) -> String {
    let Some(format) = format else {
        return general_edit(n);
    };
    if format.is_date() {
        if let Some(text) = edit_moment(n, format, locale, system) {
            return text;
        }
    } else if format.is_percent() {
        return general_edit(n * 100.) + "%";
    }
    general_edit(n)
}

/// A serial as a date, a time or both. `None` for a number that is no
/// date, which shows as a number.
fn edit_moment(
    n: f64,
    format: &NumberFormat,
    locale: &EntryLocale,
    system: DateSystem,
) -> Option<String> {
    let (shows_date, shows_time) = format.shows_date_and_time();
    // A time of day has no date, unless its format shows one: that is
    // January 1 of 1904 in a workbook that counts from there.
    let serial = if (0. ..1.).contains(&n) && !shows_date {
        n
    } else {
        system.to_1900(n)
    };
    // The time is rounded to the second, within the day it is on.
    let day = serial.floor();
    let seconds = whole_seconds(serial - day) % 86_400;
    serial_to_datetime(day)?;
    let mut out = String::new();
    if shows_date || serial >= 1. {
        out = NumberFormat::new(locale.short_date).format(day);
    }
    if shows_time || seconds != 0 {
        if !out.is_empty() {
            out.push_str("  ");
        }
        let (hour, minute, second) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
        let half = if hour < 12 { locale.am } else { locale.pm };
        let hour = if hour % 12 == 0 { 12 } else { hour % 12 };
        let colon = locale.time_separator;
        out.push_str(&format!(
            "{hour}{colon}{minute:02}{colon}{second:02} {half}"
        ));
    }
    Some(out)
}

/// A part of a day in seconds, rounded from its exact value: the number
/// for a half second is mostly a little less or more than that, and it is
/// that which decides.
fn whole_seconds(part: f64) -> i64 {
    const DAY: f64 = 86_400.;
    let below = (part * DAY).floor();
    // One rounding for the product and the difference together.
    let past_half = part.mul_add(DAY, -(below + 0.5)) >= 0.;
    below as i64 + i64::from(past_half)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Typed again, `1/0/1900` would be a text.
    #[test]
    fn the_first_day_of_1904_is_edited_as_that_day() {
        let edit = |n, format: &str| {
            let format = NumberFormat::new(format.to_owned());
            edit_number(n, Some(&format), &EntryLocale::EN_US, DateSystem::From1904)
        };
        assert_eq!(edit(0., "m/d/yyyy"), "1/1/1904");
        assert_eq!(edit(0.5, "m/d/yyyy h:mm"), "1/1/1904  12:00:00 PM");
        assert_eq!(edit(0.5, "h:mm"), "12:00:00 PM");
        assert_eq!(edit(1., "m/d/yyyy"), "1/2/1904");
    }
}
