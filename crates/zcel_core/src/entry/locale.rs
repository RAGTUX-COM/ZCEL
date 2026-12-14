//! What a place's way of writing numbers, dates and times is made of, as
//! far as reading a cell entry needs it.
//!
//! Excel reads an entry by the regional settings of the system, not by
//! the language formulas are written in: the decimal and group
//! separators, the order of a date's parts, the names of months and
//! days, the currency symbol and the words for morning and afternoon.
//! [`EntryLocale`] holds those, and the reader in this module takes one,
//! so that nothing in it is written for English alone. Only
//! [`EntryLocale::EN_US`] has been checked against an Excel: it is the
//! one the corpus of `entry/oracle/` was typed into.

use crate::format::{ENGLISH, Names};

/// The order the parts of a date written in numbers come in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateOrder {
    /// Month, day, year: `1/15/2024`.
    MonthDayYear,
    /// Day, month, year: `15/1/2024`.
    DayMonthYear,
    /// Year, month, day: `2024/1/15`.
    YearMonthDay,
}

/// How entries are written where the user is.
#[derive(Debug, Clone, Copy)]
pub struct EntryLocale {
    /// What separates a number's whole part from its fraction.
    pub decimal: char,
    /// What separates the thousands of a number.
    pub group: char,
    /// What separates the items of a list, and the fields of a CSV file.
    pub list: char,
    /// The order of a date's parts when all are numbers.
    pub date_order: DateOrder,
    /// What the system writes between the parts of a short date. A
    /// slash and a hyphen are read in every locale.
    pub date_separator: char,
    /// What separates hours, minutes and seconds.
    pub time_separator: char,
    /// The names of the months and of the days of the week.
    pub names: &'static Names,
    /// The currency symbol of the system. Other symbols Excel knows are
    /// read too, and get a format that names them.
    pub currency: &'static str,
    /// Whether the system writes its currency symbol before the amount.
    pub currency_leads: bool,
    /// The words that mark a time as before and after noon. Their first
    /// letters alone are read too.
    pub am: &'static str,
    pub pm: &'static str,
    /// The last year a two-digit year typed into a cell stands for, a
    /// setting of Windows: with 2049, `49` is 2049 and `50` is 1950.
    pub two_digit_year_max: i64,
    /// The same for text a function or arithmetic reads, where Excel
    /// does not follow the setting.
    pub function_year_max: i64,
    /// The formats an amount with the system's currency symbol gets,
    /// without decimals and with two.
    pub currency_formats: [&'static str; 2],
    /// The format a date typed in numbers gets: the system's short date.
    pub short_date: &'static str,
    /// The format a date typed with a time gets, however it is spelled.
    pub date_and_time: &'static str,
}

impl EntryLocale {
    /// English (United States), the locale every Excel result in the
    /// tests was taken in.
    pub const EN_US: Self = Self {
        decimal: '.',
        group: ',',
        list: ',',
        date_order: DateOrder::MonthDayYear,
        date_separator: '/',
        time_separator: ':',
        names: &ENGLISH,
        currency: "$",
        currency_leads: true,
        am: "AM",
        pm: "PM",
        two_digit_year_max: 2049,
        function_year_max: 2029,
        currency_formats: ["$#,##0_);[Red]($#,##0)", "$#,##0.00_);[Red]($#,##0.00)"],
        short_date: "m/d/yyyy",
        date_and_time: "m/d/yyyy h:mm",
    };
}

impl Default for EntryLocale {
    fn default() -> Self {
        Self::EN_US
    }
}
