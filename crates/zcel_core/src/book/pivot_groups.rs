//! Grouped pivot fields: a field whose items are groups of another
//! field's values (or of its own), as Excel's Group command makes them:
//! dates and times by a unit, numbers in ranges, and items put together
//! by hand. Each value is put in its group by where the group comes
//! among the field's names, which are those Excel writes (`groupItems`).

use crate::format::{date_serial, serial_to_datetime};
use crate::{CellValue, format_general};

/// A field whose items are groups of the values of field `base`.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldGroup {
    pub base: usize,
    pub by: GroupBy,
}

/// How a field's values are put into groups.
#[derive(Debug, Clone, PartialEq)]
pub enum GroupBy {
    /// Numbers in ranges `interval` wide from `start` up to `end`, with a
    /// group for those below and one for those above (`rangePr startNum
    /// endNum groupInterval`).
    Numbers {
        start: f64,
        end: f64,
        interval: f64,
        /// The start and end were the data's own (`autoStart`,
        /// `autoEnd`), and follow it.
        auto_start: bool,
        auto_end: bool,
    },
    /// Dates and times by `unit` (`rangePr groupBy`), from `start` to
    /// `end` (serials), days `interval` at a time.
    Dates {
        unit: DateUnit,
        start: f64,
        end: f64,
        interval: f64,
        auto_start: bool,
        auto_end: bool,
    },
    /// Each of the base field's values, as its cache lists them, in the
    /// group at that place among the field's names (`discretePr`).
    Items(Vec<usize>),
}

/// What dates are grouped by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateUnit {
    Seconds,
    Minutes,
    Hours,
    Days,
    Months,
    Quarters,
    Years,
}

impl DateUnit {
    /// In the order Excel's Grouping dialog lists them.
    pub const ALL: [Self; 7] = [
        Self::Seconds,
        Self::Minutes,
        Self::Hours,
        Self::Days,
        Self::Months,
        Self::Quarters,
        Self::Years,
    ];

    /// The name a file gives it (`groupBy`).
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Seconds => "seconds",
            Self::Minutes => "minutes",
            Self::Hours => "hours",
            Self::Days => "days",
            Self::Months => "months",
            Self::Quarters => "quarters",
            Self::Years => "years",
        }
    }

    pub fn from_file(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|u| u.file_name() == name)
    }

    /// What Excel calls it, in the Grouping dialog and in the names of the
    /// fields grouping makes ("Months (Date)").
    pub const fn label(self) -> &'static str {
        match self {
            Self::Seconds => "Seconds",
            Self::Minutes => "Minutes",
            Self::Hours => "Hours",
            Self::Days => "Days",
            Self::Months => "Months",
            Self::Quarters => "Quarters",
            Self::Years => "Years",
        }
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// The days of each month in a leap year, which grouping by days lists.
const MONTH_DAYS: [u32; 12] = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

/// A date as Excel's grouping labels write it: `1/15/2024`.
fn short_date(serial: f64) -> String {
    match serial_to_datetime(serial) {
        Some(d) => format!("{}/{}/{}", d.month, d.day, d.year),
        None => format_general(serial),
    }
}

impl GroupBy {
    /// How many ranges there are from the start to the end.
    fn ranges(start: f64, end: f64, interval: f64) -> usize {
        if interval <= 0. || end < start {
            return 1;
        }
        ((end - start) / interval).floor() as usize + 1
    }

    /// Where `value` goes among the groups' names, as [`Self::names`]
    /// lists them (or, for items, the field's names): `None` for a value
    /// no group takes (text among numbers, a blank, an item never seen).
    /// `base_items` are the base field's values as its cache lists them.
    pub fn index(&self, value: Option<&CellValue>, base_items: &[String]) -> Option<usize> {
        let number = match value {
            Some(CellValue::Number(n)) => Some(*n),
            _ => None,
        };
        match self {
            Self::Items(of) => {
                let text = super::pivots::item_text(value);
                let at = base_items.iter().position(|i| *i == text)?;
                of.get(at).copied()
            }
            Self::Numbers {
                start,
                end,
                interval,
                ..
            } => {
                let n = number?;
                let count = Self::ranges(*start, *end, *interval);
                Some(if n < *start {
                    0
                } else if n > *end {
                    count + 1
                } else {
                    (((n - start) / interval).floor() as usize).min(count - 1) + 1
                })
            }
            Self::Dates {
                unit,
                start,
                end,
                interval,
                ..
            } => {
                let n = number?;
                let last = self.names().len() - 1;
                if n < *start {
                    return Some(0);
                }
                if n.floor() > end.floor() {
                    return Some(last);
                }
                let d = serial_to_datetime(n)?;
                let first = serial_to_datetime(*start)?;
                let at = match unit {
                    DateUnit::Seconds => 1 + d.second as usize,
                    DateUnit::Minutes => 1 + d.minute as usize,
                    DateUnit::Hours => 1 + d.hour as usize,
                    DateUnit::Months => d.month as usize,
                    DateUnit::Quarters => 1 + (d.month as usize - 1) / 3,
                    DateUnit::Years => 1 + (d.year - first.year).max(0) as usize,
                    DateUnit::Days if *interval > 1. => {
                        1 + ((n.floor() - start.floor()) / interval).floor() as usize
                    }
                    DateUnit::Days => {
                        // The day of the year, counted as in a leap year.
                        let before =
                            date_serial(2000, i64::from(d.month), 1) - date_serial(2000, 1, 1);
                        before as usize + d.day as usize
                    }
                };
                Some(at.min(last))
            }
        }
    }

    /// The groups' names, as Excel writes them (`groupItems`): one for the
    /// values below the start, one for each group, one for those above
    /// the end. Items grouped by hand are named by the field.
    pub fn names(&self) -> Vec<String> {
        match self {
            Self::Items(_) => Vec::new(),
            Self::Numbers {
                start,
                end,
                interval,
                ..
            } => {
                // Whole numbers end a range one short of the next's start
                // (1-4, 5-8); others at it (0.5-1, 1-1.5).
                let whole = start.fract() == 0. && interval.fract() == 0.;
                let count = Self::ranges(*start, *end, *interval);
                let mut out = vec![format!("<{}", format_general(*start))];
                let mut top = *start;
                for k in 0..count {
                    let from = start + k as f64 * interval;
                    top = if whole {
                        from + interval - 1.
                    } else {
                        from + interval
                    };
                    out.push(format!("{}-{}", format_general(from), format_general(top)));
                }
                let above = if whole { top + 1. } else { top };
                out.push(format!(">{}", format_general(above)));
                out
            }
            Self::Dates {
                unit,
                start,
                end,
                interval,
                ..
            } => {
                let mut out = vec![format!("<{}", short_date(*start))];
                match unit {
                    DateUnit::Seconds | DateUnit::Minutes => {
                        out.extend((0..60).map(|m| format!(":{m:02}")));
                    }
                    DateUnit::Hours => out.extend((0..24).map(|h| {
                        let half = if h < 12 { "AM" } else { "PM" };
                        format!("{} {half}", if h % 12 == 0 { 12 } else { h % 12 })
                    })),
                    DateUnit::Months => out.extend(MONTHS.iter().map(|m| (*m).to_owned())),
                    DateUnit::Quarters => out.extend((1..=4).map(|q| format!("Qtr{q}"))),
                    DateUnit::Years => {
                        let year = |s: f64| serial_to_datetime(s).map_or(1900, |d| d.year);
                        out.extend((year(*start)..=year(*end)).map(|y| y.to_string()));
                    }
                    DateUnit::Days if *interval > 1. => {
                        let mut from = start.floor();
                        while from <= end.floor() {
                            let to = (from + interval - 1.).min(end.floor());
                            out.push(format!("{} - {}", short_date(from), short_date(to)));
                            from += interval;
                        }
                    }
                    DateUnit::Days => {
                        for (name, days) in MONTHS.iter().zip(MONTH_DAYS) {
                            out.extend((1..=days).map(|d| format!("{d}-{name}")));
                        }
                    }
                }
                out.push(format!(">{}", short_date(*end)));
                out
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i64, m: i64, d: i64) -> CellValue {
        CellValue::Number(date_serial(y, m, d))
    }

    #[test]
    fn numbers_fall_in_ranges_named_as_excel_names_them() {
        let by = GroupBy::Numbers {
            start: 1.,
            end: 12.,
            interval: 4.,
            auto_start: false,
            auto_end: false,
        };
        // Excel's groupItems for Units grouped 1 to 12 by 4.
        assert_eq!(by.names(), ["<1", "1-4", "5-8", "9-12", ">13"]);
        let at = |n: f64| by.index(Some(&CellValue::Number(n)), &[]);
        assert_eq!(
            [at(0.5), at(1.), at(4.), at(5.), at(12.), at(13.)],
            [Some(0), Some(1), Some(1), Some(2), Some(3), Some(4)]
        );
        assert_eq!(by.index(Some(&CellValue::Text("x".into())), &[]), None);
    }

    #[test]
    fn dates_go_by_month_quarter_year_and_runs_of_days() {
        let (start, end) = (date_serial(2024, 1, 15), date_serial(2025, 11, 12));
        let dates = |unit, interval| GroupBy::Dates {
            unit,
            start,
            end,
            interval,
            auto_start: true,
            auto_end: true,
        };
        let months = dates(DateUnit::Months, 1.);
        assert_eq!(months.names().len(), 14);
        assert_eq!(months.names()[0], "<1/15/2024");
        assert_eq!(months.names()[13], ">11/12/2025");
        assert_eq!(months.index(Some(&date(2025, 3, 14)), &[]), Some(3));
        let years = dates(DateUnit::Years, 1.);
        assert_eq!(years.names(), ["<1/15/2024", "2024", "2025", ">11/12/2025"]);
        assert_eq!(years.index(Some(&date(2025, 3, 14)), &[]), Some(2));
        let quarters = dates(DateUnit::Quarters, 1.);
        assert_eq!(quarters.index(Some(&date(2024, 8, 19)), &[]), Some(3));
        // Sixty days at a time, the last run cut short at the end, as in
        // Excel's pivot-group-days.xlsx.
        let days = dates(DateUnit::Days, 60.);
        let names = days.names();
        assert_eq!(names[1], "1/15/2024 - 3/14/2024");
        assert_eq!(names[12], "11/5/2025 - 11/12/2025");
        assert_eq!(names.len(), 14);
        assert_eq!(days.index(Some(&date(2024, 4, 3)), &[]), Some(2));
        let each_day = dates(DateUnit::Days, 1.);
        assert_eq!(each_day.names().len(), 368);
        assert_eq!(each_day.index(Some(&date(2025, 3, 1)), &[]), Some(61));
        assert_eq!(each_day.names()[61], "1-Mar");
    }

    #[test]
    fn items_go_in_the_group_they_were_put_in() {
        let by = GroupBy::Items(vec![1, 1, 0]);
        let items = ["Apples".to_owned(), "Pears".to_owned(), "Figs".to_owned()];
        let at = |t: &str| by.index(Some(&CellValue::Text(t.into())), &items);
        assert_eq!(
            [at("Apples"), at("Figs"), at("Kiwis")],
            [Some(1), Some(0), None]
        );
    }
}
