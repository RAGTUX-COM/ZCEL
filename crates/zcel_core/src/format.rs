//! Number formats in spreadsheet format-code syntax, and date serials.
//!
//! Supported: up to four `;` sections (positive; negative; zero; text),
//! digit placeholders `0 # ?`, `.`, thousands `,`, `%`, scientific `E+00`,
//! quoted or `\`-escaped literals, `[Color]` tags (ignored), `@`, `General`,
//! and the date/time tokens `y m d h s AM/PM A/P [h] [m] [s]`.
//! Literals inside a run of digit placeholders (as in phone-number formats)
//! are not supported; literals before and after the number are.
//!
//! Dates are serial day numbers in the 1900 date system, where `1` is
//! 1900-01-01 and, as in other spreadsheets, `60` is the nonexistent
//! 1900-02-29 so serials stay compatible with existing files.

use std::fmt;

use crate::value::format_general;

/// A parsed number format.
#[derive(Clone)]
pub struct NumberFormat {
    code: String,
    sections: Vec<Section>,
}

impl PartialEq for NumberFormat {
    fn eq(&self, other: &Self) -> bool {
        self.code == other.code
    }
}

impl Eq for NumberFormat {}

impl fmt::Debug for NumberFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "NumberFormat({:?})", self.code)
    }
}

impl fmt::Display for NumberFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.code)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DatePart {
    Year2,
    Year4,
    Month,
    Month2,
    MonthShort,
    MonthLong,
    MonthLetter,
    Day,
    Day2,
    DayShort,
    DayLong,
    Hour,
    Hour2,
    Minute,
    Minute2,
    Second,
    Second2,
    ElapsedHours,
    ElapsedMinutes,
    ElapsedSeconds,
    AmPm,
    AP,
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Literal(String),
    /// `0`, `#` or `?`.
    Digit(char),
    Point,
    Comma,
    Percent,
    /// `E+` / `E-` followed by this many exponent digits.
    Exponent {
        always_sign: bool,
        digits: usize,
    },
    Date(DatePart),
    Text,
    General,
}

#[derive(Debug, Clone, Default)]
struct Section {
    tokens: Vec<Token>,
}

impl Section {
    fn is_date(&self) -> bool {
        self.tokens.iter().any(|t| matches!(t, Token::Date(_)))
    }

    fn is_general(&self) -> bool {
        self.tokens.iter().any(|t| matches!(t, Token::General))
    }

    /// A section that shows values as text (`@` with literals, nothing
    /// numeric).
    fn is_text(&self) -> bool {
        self.tokens.iter().any(|t| matches!(t, Token::Text))
            && !self.tokens.iter().any(|t| {
                matches!(
                    t,
                    Token::Digit(_) | Token::General | Token::Date(_) | Token::Exponent { .. }
                )
            })
    }
}

const MONTHS: [&str; 12] = [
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
];
const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// The largest serial a date format can show: 9999-12-31.
const MAX_DATE_SERIAL: f64 = 2_958_465.0;

impl NumberFormat {
    pub fn new(code: impl Into<String>) -> Self {
        let code = code.into();
        let sections = split_sections(&code)
            .iter()
            .map(|s| parse_section(s))
            .collect();
        Self { code, sections }
    }

    pub fn general() -> Self {
        Self::new("General")
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn is_general(&self) -> bool {
        self.sections.first().is_none_or(Section::is_general)
    }

    pub fn is_date(&self) -> bool {
        self.sections.first().is_some_and(Section::is_date)
    }

    /// Whether this is the Text format (`@`), which shows a number as
    /// typed and, in other spreadsheets, on the left like text.
    pub fn is_text(&self) -> bool {
        self.sections.first().is_some_and(Section::is_text)
    }

    /// Formats a number for display, dates in the 1900 date system.
    pub fn format(&self, n: f64) -> String {
        self.format_in(n, DateSystem::From1900)
    }

    /// Formats a number for display, reading date serials in `system`.
    pub fn format_in(&self, n: f64, system: DateSystem) -> String {
        let (section, value, signed) = match (self.sections.len(), n) {
            (0, _) => return format_general(n),
            (_, n) if n < 0. && self.sections.len() >= 2 => (&self.sections[1], -n, false),
            (len, n) if n == 0. && len >= 3 => (&self.sections[2], n, false),
            _ => (&self.sections[0], n, true),
        };
        if section.is_general() || section.is_text() {
            let text = format_general(if signed { value } else { value.abs() });
            return with_literals(section, &text);
        }
        if section.is_date() {
            return format_date(section, value, system);
        }
        let text = format_number(section, value.abs());
        let negative = signed && value < 0. && text.chars().any(|c| c.is_ascii_digit() && c != '0');
        if negative { format!("-{text}") } else { text }
    }

    /// The same format with `delta` more (or fewer) decimal places in every
    /// numeric section, or `None` for formats without decimals to change
    /// (dates, text, General).
    pub fn with_decimals(&self, delta: i32) -> Option<Self> {
        if self.is_general() || self.is_date() {
            return None;
        }
        let sections: Vec<String> = split_sections(&self.code)
            .iter()
            .map(|s| adjust_decimals(s, delta))
            .collect();
        Some(Self::new(sections.join(";")))
    }
}

/// Splits a format code at `;` outside quotes, brackets and escapes.
fn split_sections(code: &str) -> Vec<String> {
    let mut sections = vec![String::new()];
    let mut chars = code.chars();
    let (mut quoted, mut bracketed) = (false, false);
    while let Some(c) = chars.next() {
        let current = sections.last_mut().expect("never empty");
        match c {
            '"' => quoted = !quoted,
            '[' if !quoted => bracketed = true,
            ']' if !quoted => bracketed = false,
            '\\' if !quoted => {
                current.push(c);
                if let Some(next) = chars.next() {
                    current.push(next);
                }
                continue;
            }
            ';' if !quoted && !bracketed => {
                sections.push(String::new());
                continue;
            }
            _ => {}
        }
        current.push(c);
    }
    sections
}

fn parse_section(code: &str) -> Section {
    let chars: Vec<char> = code.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    let lower = |c: char| c.to_ascii_lowercase();
    let run = |i: usize, c: char| chars[i..].iter().take_while(|ch| lower(**ch) == c).count();
    while i < chars.len() {
        let c = chars[i];
        let rest: String = chars[i..].iter().collect();
        let rest_lower = rest.to_ascii_lowercase();
        if rest_lower.starts_with("general") {
            tokens.push(Token::General);
            i += 7;
            continue;
        }
        if rest_lower.starts_with("am/pm") {
            tokens.push(Token::Date(DatePart::AmPm));
            i += 5;
            continue;
        }
        if rest_lower.starts_with("a/p") {
            tokens.push(Token::Date(DatePart::AP));
            i += 3;
            continue;
        }
        match c {
            '"' => {
                let end = chars[i + 1..]
                    .iter()
                    .position(|c| *c == '"')
                    .map_or(chars.len(), |p| i + 1 + p);
                tokens.push(Token::Literal(chars[i + 1..end].iter().collect()));
                i = end + 1;
            }
            '\\' => {
                if let Some(next) = chars.get(i + 1) {
                    tokens.push(Token::Literal(next.to_string()));
                }
                i += 2;
            }
            '[' => {
                let end = chars[i..]
                    .iter()
                    .position(|c| *c == ']')
                    .map_or(chars.len(), |p| i + p);
                let inner: String = chars[i + 1..end]
                    .iter()
                    .collect::<String>()
                    .to_ascii_lowercase();
                match inner.as_str() {
                    "h" | "hh" => tokens.push(Token::Date(DatePart::ElapsedHours)),
                    "m" | "mm" => tokens.push(Token::Date(DatePart::ElapsedMinutes)),
                    "s" | "ss" => tokens.push(Token::Date(DatePart::ElapsedSeconds)),
                    // `[$€-407]` currency tags show their symbol.
                    s if s.starts_with('$') => {
                        let symbol: String = chars[i + 2..end]
                            .iter()
                            .take_while(|c| **c != '-')
                            .collect();
                        tokens.push(Token::Literal(symbol));
                    }
                    _ => {} // colours and conditions
                }
                i = end + 1;
            }
            '0' | '#' | '?' => {
                tokens.push(Token::Digit(c));
                i += 1;
            }
            '.' => {
                tokens.push(Token::Point);
                i += 1;
            }
            ',' => {
                tokens.push(Token::Comma);
                i += 1;
            }
            '%' => {
                tokens.push(Token::Percent);
                i += 1;
            }
            '@' => {
                tokens.push(Token::Text);
                i += 1;
            }
            'E' | 'e' if matches!(chars.get(i + 1), Some('+' | '-')) => {
                let always_sign = chars[i + 1] == '+';
                let digits = chars[i + 2..]
                    .iter()
                    .take_while(|c| matches!(c, '0' | '#'))
                    .count();
                tokens.push(Token::Exponent {
                    always_sign,
                    digits: digits.max(1),
                });
                i += 2 + digits;
            }
            '_' => {
                // `_x` reserves the width of x: render as a space.
                tokens.push(Token::Literal(" ".into()));
                i += 2;
            }
            '*' => i += 2, // fill character: ignored
            c if matches!(lower(c), 'y' | 'm' | 'd' | 'h' | 's') => {
                let n = run(i, lower(c));
                let part = match (lower(c), n) {
                    ('y', 1..=2) => DatePart::Year2,
                    ('y', _) => DatePart::Year4,
                    ('d', 1) => DatePart::Day,
                    ('d', 2) => DatePart::Day2,
                    ('d', 3) => DatePart::DayShort,
                    ('d', _) => DatePart::DayLong,
                    ('h', 1) => DatePart::Hour,
                    ('h', _) => DatePart::Hour2,
                    ('s', 1) => DatePart::Second,
                    ('s', _) => DatePart::Second2,
                    ('m', 1) => DatePart::Month,
                    ('m', 2) => DatePart::Month2,
                    ('m', 3) => DatePart::MonthShort,
                    ('m', 4) => DatePart::MonthLong,
                    _ => DatePart::MonthLetter,
                };
                tokens.push(Token::Date(part));
                i += n;
            }
            c => {
                tokens.push(Token::Literal(c.to_string()));
                i += 1;
            }
        }
    }
    resolve_minutes(&mut tokens);
    Section { tokens }
}

/// `m`/`mm` mean minutes right after hours or right before seconds.
fn resolve_minutes(tokens: &mut [Token]) {
    let date_parts: Vec<usize> = tokens
        .iter()
        .enumerate()
        .filter(|(_, t)| matches!(t, Token::Date(_)))
        .map(|(i, _)| i)
        .collect();
    for (k, &i) in date_parts.iter().enumerate() {
        let Token::Date(part @ (DatePart::Month | DatePart::Month2)) = tokens[i] else {
            continue;
        };
        let prev = k.checked_sub(1).map(|k| &tokens[date_parts[k]]);
        let next = date_parts.get(k + 1).map(|&j| &tokens[j]);
        let after_hour = matches!(
            prev,
            Some(Token::Date(
                DatePart::Hour | DatePart::Hour2 | DatePart::ElapsedHours
            ))
        );
        let before_second = matches!(
            next,
            Some(Token::Date(DatePart::Second | DatePart::Second2))
        );
        if after_hour || before_second {
            tokens[i] = Token::Date(if part == DatePart::Month {
                DatePart::Minute
            } else {
                DatePart::Minute2
            });
        }
    }
}

/// Literal tokens of a General section wrapped around `text`.
fn with_literals(section: &Section, text: &str) -> String {
    let mut out = String::new();
    for token in &section.tokens {
        match token {
            Token::General | Token::Text => out.push_str(text),
            Token::Literal(s) => out.push_str(s),
            _ => {}
        }
    }
    out
}

fn format_number(section: &Section, value: f64) -> String {
    let tokens = &section.tokens;
    let first_digit = tokens.iter().position(|t| matches!(t, Token::Digit(_)));
    let last_digit = tokens.iter().rposition(|t| matches!(t, Token::Digit(_)));
    let percents = tokens.iter().filter(|t| **t == Token::Percent).count();
    let value = value * 100f64.powi(percents as i32);

    let Some((first, last)) = first_digit.zip(last_digit) else {
        // No digits: just the literals (and percent signs).
        return tokens
            .iter()
            .filter_map(|t| match t {
                Token::Literal(s) => Some(s.clone()),
                Token::Percent => Some("%".into()),
                _ => None,
            })
            .collect();
    };

    let exponent = tokens
        .iter()
        .position(|t| matches!(t, Token::Exponent { .. }));
    let number_end = exponent.unwrap_or(last);
    let point = tokens[first..=number_end]
        .iter()
        .position(|t| *t == Token::Point)
        .map(|p| first + p);
    let int_end = point.unwrap_or(number_end + 1);
    let digits = |range: std::ops::Range<usize>| -> Vec<char> {
        tokens[range]
            .iter()
            .filter_map(|t| match t {
                Token::Digit(c) => Some(*c),
                _ => None,
            })
            .collect()
    };
    let int_digits = digits(first..int_end);
    let frac_digits = point.map_or_else(Vec::new, |p| digits(p + 1..number_end + 1));
    // A comma between integer placeholders groups thousands; commas right
    // after the last integer placeholder divide by 1000 each.
    let int_last = tokens[first..int_end]
        .iter()
        .rposition(|t| matches!(t, Token::Digit(_)))
        .map_or(first, |p| first + p);
    let grouping = tokens[first..int_last].contains(&Token::Comma);
    let scale_commas = tokens[int_last + 1..]
        .iter()
        .take_while(|t| **t == Token::Comma)
        .count();
    let value = value / 1000f64.powi(scale_commas as i32);

    let (mantissa, exp_text) = match exponent.map(|i| &tokens[i]) {
        Some(Token::Exponent {
            always_sign,
            digits,
        }) => {
            let int_places = int_digits.len().max(1) as i32;
            let exp = if value == 0. {
                0
            } else {
                value.abs().log10().floor() as i32 - (int_places - 1)
            };
            let mut mantissa = value / 10f64.powi(exp);
            let mut exp = exp;
            // Rounding can carry the mantissa up a digit (9.999 -> 10.00).
            let rounded = round_to(mantissa, frac_digits.len());
            if rounded >= 10f64.powi(int_places) {
                mantissa /= 10.;
                exp += 1;
            }
            let sign = match (exp < 0, always_sign) {
                (true, _) => "-",
                (false, true) => "+",
                (false, false) => "",
            };
            (
                mantissa,
                Some(format!("E{sign}{:0width$}", exp.abs(), width = *digits)),
            )
        }
        _ => (value, None),
    };

    let decimals = frac_digits.len();
    let fixed = format!("{:.*}", decimals, round_to(mantissa, decimals));
    let (int_part, frac_part) = fixed.split_once('.').unwrap_or((&fixed, ""));

    // Integer part: at least as many digits as there are `0` placeholders.
    let min_int = int_digits.iter().filter(|c| **c == '0').count();
    let mut int_text = if int_part == "0" && min_int == 0 {
        String::new()
    } else {
        int_part.to_owned()
    };
    while int_text.len() < min_int {
        int_text.insert(0, '0');
    }
    if grouping {
        int_text = group_thousands(&int_text);
    }

    // Fraction: drop trailing zeros that fall on `#` placeholders; `?`
    // placeholders become spaces.
    let mut frac: Vec<char> = frac_part.chars().collect();
    for (k, placeholder) in frac_digits.iter().enumerate().rev() {
        if frac[k] != '0' {
            break;
        }
        match placeholder {
            '#' => {
                frac.pop();
            }
            '?' => frac[k] = ' ',
            _ => break,
        }
    }
    let frac: String = frac.into_iter().collect();

    let mut out = String::new();
    for token in &tokens[..first] {
        push_literal(&mut out, token);
    }
    out.push_str(&int_text);
    if point.is_some() && (!frac.is_empty() || frac_digits.is_empty()) {
        out.push('.');
    }
    out.push_str(&frac);
    if let Some(exp_text) = exp_text {
        out.push_str(&exp_text);
    }
    let after = exponent.map_or(last + 1, |e| e + 1);
    for token in &tokens[after.min(tokens.len())..] {
        push_literal(&mut out, token);
    }
    out
}

fn push_literal(out: &mut String, token: &Token) {
    match token {
        Token::Literal(s) => out.push_str(s),
        Token::Percent => out.push('%'),
        _ => {}
    }
}

fn round_to(n: f64, decimals: usize) -> f64 {
    let scale = 10f64.powi(decimals as i32);
    // Trim to 15 significant digits first so 1.005 rounds like people expect.
    let trimmed: f64 = format!("{:.14e}", n * scale).parse().unwrap_or(n * scale);
    trimmed.round() / scale
}

fn group_thousands(digits: &str) -> String {
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Changes the number of decimal places in one section's code.
fn adjust_decimals(code: &str, delta: i32) -> String {
    let chars: Vec<char> = code.chars().collect();
    let in_literal = literal_mask(&chars);
    let digit_at = |i: usize| !in_literal[i] && matches!(chars[i], '0' | '#' | '?');
    let Some(last) = (0..chars.len()).rev().find(|&i| {
        digit_at(i)
            && !(i >= 2 && matches!(chars[i - 1], '+' | '-') && matches!(chars[i - 2], 'E' | 'e'))
    }) else {
        return code.to_owned();
    };
    // Exponent digits come after the mantissa; find the mantissa's end.
    let mantissa_end = (0..chars.len())
        .find(|&i| {
            !in_literal[i]
                && matches!(chars[i], 'E' | 'e')
                && matches!(chars.get(i + 1), Some('+' | '-'))
        })
        .map_or(last, |e| {
            (0..e).rev().find(|&i| digit_at(i)).unwrap_or(last)
        });
    let point = (0..=mantissa_end)
        .rev()
        .find(|&i| !in_literal[i] && chars[i] == '.');
    let mut out: Vec<char> = chars.clone();
    if delta > 0 {
        let insert: Vec<char> = std::iter::repeat_n('0', delta as usize).collect();
        let at = mantissa_end + 1;
        if point.is_none() {
            out.splice(at..at, std::iter::once('.').chain(insert));
        } else {
            out.splice(at..at, insert);
        }
    } else if let Some(p) = point {
        let decimals = mantissa_end - p;
        let remove = (delta.unsigned_abs() as usize).min(decimals);
        let start = mantissa_end + 1 - remove;
        // Drop the point too once no decimals remain.
        let start = if remove == decimals { p } else { start };
        out.drain(start..=mantissa_end);
    }
    out.into_iter().collect()
}

/// Which characters sit inside quotes or after a backslash.
fn literal_mask(chars: &[char]) -> Vec<bool> {
    let mut mask = vec![false; chars.len()];
    let (mut quoted, mut i) = (false, 0);
    while i < chars.len() {
        match chars[i] {
            '"' => {
                quoted = !quoted;
                mask[i] = true;
            }
            '\\' if !quoted => {
                mask[i] = true;
                if i + 1 < chars.len() {
                    mask[i + 1] = true;
                }
                i += 1;
            }
            _ => mask[i] = quoted,
        }
        i += 1;
    }
    mask
}

// ---- Dates ---------------------------------------------------------------

/// Which day a workbook's date serials count from. Serial 1 is 1900-01-01
/// in the 1900 system, which most files use, and 1904-01-02 in the 1904
/// system, which Excel for Mac used by default for years. Serials in the
/// two systems differ by 1462 days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DateSystem {
    #[default]
    From1900,
    From1904,
}

impl DateSystem {
    /// Days to add to a serial in this system to get the 1900 serial.
    pub const fn offset(self) -> f64 {
        match self {
            Self::From1900 => 0.,
            Self::From1904 => 1462.,
        }
    }

    /// A serial in this system as a 1900-system serial, which the date
    /// arithmetic here works in.
    pub fn to_1900(self, serial: f64) -> f64 {
        serial + self.offset()
    }

    /// A 1900-system serial as a serial in this system.
    pub fn from_1900(self, serial: f64) -> f64 {
        serial - self.offset()
    }
}

/// A calendar date and time of day split out of a serial number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DateTime {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

/// The local date and time now, for entering today's date or the time.
pub fn local_now() -> DateTime {
    use chrono::{Datelike, Timelike};
    let now = chrono::Local::now().naive_local();
    DateTime {
        year: i64::from(now.year()),
        month: now.month(),
        day: now.day(),
        hour: now.hour(),
        minute: now.minute(),
        second: now.second(),
    }
}

/// Days from 1970-01-01 to a civil date (proleptic Gregorian).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The civil date `z` days after 1970-01-01.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// 1899-12-30 as days from 1970-01-01: serial 0 for dates after the
/// fictional 1900-02-29.
const SERIAL_EPOCH: i64 = -25_569;

/// The serial number of a date. Months and days outside their usual range
/// roll over, as in `DATE(2026, 13, 1)` = 2027-01-01.
pub fn date_serial(year: i64, month: i64, day: i64) -> f64 {
    let months = year * 12 + month - 1;
    let (y, m) = (months.div_euclid(12), months.rem_euclid(12) as u32 + 1);
    let first = days_from_civil(y, m, 1) - SERIAL_EPOCH;
    // Months before March 1900 start one serial lower, so that the days
    // counted on from them run through the fake leap day: both
    // `DATE(1900, 2, 29)` and `DATE(1900, 1, 60)` are 60, as in Excel.
    let first = if first < 61 { first - 1 } else { first };
    (first + day - 1) as f64
}

/// Splits a serial into date and time, or `None` outside 1900..=9999.
pub fn serial_to_datetime(serial: f64) -> Option<DateTime> {
    if !(0. ..MAX_DATE_SERIAL + 1.).contains(&serial) {
        return None;
    }
    // Round to the nearest second, carrying into the next day.
    let total_seconds = (serial * 86_400.).round() as i64;
    let (days, secs) = (
        total_seconds.div_euclid(86_400),
        total_seconds.rem_euclid(86_400),
    );
    let (year, month, day) = match days {
        0 => (1900, 1, 0),
        60 => (1900, 2, 29),
        d if d < 60 => civil_from_days(d + SERIAL_EPOCH + 1),
        d => civil_from_days(d + SERIAL_EPOCH),
    };
    Some(DateTime {
        year,
        month,
        day,
        hour: (secs / 3600) as u32,
        minute: (secs / 60 % 60) as u32,
        second: (secs % 60) as u32,
    })
}

/// The day of the week of a serial, `0` for Sunday.
pub(crate) fn weekday(serial: f64) -> usize {
    // Serial 1 (1900-01-01) is shown as a Sunday, matching existing files.
    (serial.floor() as i64 - 1).rem_euclid(7) as usize
}

/// Formats a date serial in `system`. Elapsed times (`[h]`) are spans, so
/// they read the serial as it is.
fn format_date(section: &Section, serial: f64, system: DateSystem) -> String {
    let day = system.to_1900(serial);
    let Some(mut dt) = serial_to_datetime(day) else {
        return "#####".to_owned();
    };
    // `ss.0`: fractions of a second after the seconds, which are then
    // rounded to that many places rather than to whole seconds.
    let tokens = &section.tokens;
    let frac_at = tokens.windows(2).position(|pair| {
        matches!(
            pair,
            [
                Token::Date(DatePart::Second | DatePart::Second2),
                Token::Point
            ]
        )
    });
    let frac_digits = frac_at.map_or(0, |i| {
        tokens[i + 2..]
            .iter()
            .take_while(|t| matches!(t, Token::Digit('0')))
            .count()
    });
    let mut fraction = String::new();
    if frac_digits > 0 {
        let scale = 10f64.powi(frac_digits as i32);
        let seconds = (day.fract() * 86_400. * scale).round() / scale;
        let whole = seconds.floor();
        dt.hour = (whole as u32 / 3600) % 24;
        dt.minute = (whole as u32 / 60) % 60;
        dt.second = whole as u32 % 60;
        let tenths = ((seconds - whole) * scale).round() as u64;
        fraction = format!(".{tenths:0frac_digits$}");
    }
    let twelve_hour = section
        .tokens
        .iter()
        .any(|t| matches!(t, Token::Date(DatePart::AmPm | DatePart::AP)));
    let hour = if twelve_hour {
        match dt.hour % 12 {
            0 => 12,
            h => h,
        }
    } else {
        dt.hour
    };
    let mut out = String::new();
    // The `.0` tokens of a fraction of a second, drawn with the seconds.
    let frac_tokens = frac_at.map(|i| i + 1..i + 2 + frac_digits);
    for (i, token) in section.tokens.iter().enumerate() {
        if frac_tokens.as_ref().is_some_and(|r| r.contains(&i)) {
            continue;
        }
        match token {
            Token::Literal(s) => out.push_str(s),
            Token::Date(part) => {
                let text = match part {
                    DatePart::Year2 => format!("{:02}", dt.year.rem_euclid(100)),
                    DatePart::Year4 => format!("{:04}", dt.year),
                    DatePart::Month => dt.month.to_string(),
                    DatePart::Month2 => format!("{:02}", dt.month),
                    DatePart::MonthShort => MONTHS[dt.month as usize - 1][..3].to_owned(),
                    DatePart::MonthLong => MONTHS[dt.month as usize - 1].to_owned(),
                    DatePart::MonthLetter => MONTHS[dt.month as usize - 1][..1].to_owned(),
                    DatePart::Day => dt.day.to_string(),
                    DatePart::Day2 => format!("{:02}", dt.day),
                    DatePart::DayShort => WEEKDAYS[weekday(day)][..3].to_owned(),
                    DatePart::DayLong => WEEKDAYS[weekday(day)].to_owned(),
                    DatePart::Hour => hour.to_string(),
                    DatePart::Hour2 => format!("{hour:02}"),
                    DatePart::Minute => dt.minute.to_string(),
                    DatePart::Minute2 => format!("{:02}", dt.minute),
                    DatePart::Second => format!("{}{fraction}", dt.second),
                    DatePart::Second2 => format!("{:02}{fraction}", dt.second),
                    DatePart::ElapsedHours => ((serial * 24.).floor() as i64).to_string(),
                    DatePart::ElapsedMinutes => ((serial * 1440.).floor() as i64).to_string(),
                    DatePart::ElapsedSeconds => ((serial * 86_400.).round() as i64).to_string(),
                    DatePart::AmPm => if dt.hour < 12 { "AM" } else { "PM" }.to_owned(),
                    DatePart::AP => if dt.hour < 12 { "A" } else { "P" }.to_owned(),
                };
                out.push_str(&text);
            }
            Token::Digit(c) => out.push(*c),
            Token::Point => out.push('.'),
            Token::Comma => out.push(','),
            Token::Percent => out.push('%'),
            _ => {}
        }
    }
    out
}

// ---- Typed input -------------------------------------------------------

/// Recognises input typed with a format, such as `12%`, `$1,234.50`,
/// `1,000`, `2026-11-07`, `11/7/2026` or `2:30 PM`, returning the number
/// and the format it implies. Plain numbers return `None`.
pub fn parse_formatted(input: &str) -> Option<(f64, NumberFormat)> {
    let s = input.trim();
    parse_percent(s)
        .or_else(|| parse_currency(s))
        .or_else(|| parse_grouped(s))
        .or_else(|| parse_date_time(s))
}

/// Like [`parse_formatted`], with dates as serials in `system`. A date
/// before the system's first day (1904-01-01 in the 1904 system) is not a
/// date there, so it comes back `None`, to be kept as text.
pub fn parse_formatted_in(input: &str, system: DateSystem) -> Option<(f64, NumberFormat)> {
    let (n, format) = parse_formatted(input)?;
    // Times of day have no date part to move.
    if !format.is_date() || n < 1. {
        return Some((n, format));
    }
    let serial = system.from_1900(n);
    (serial >= 0.).then_some((serial, format))
}

fn decimals_of(s: &str) -> usize {
    s.split_once('.').map_or(0, |(_, f)| f.len())
}

/// `base`, plus two decimal places if the typed number had any.
fn fixed_code(base: &str, decimals: usize) -> String {
    if decimals == 0 {
        base.to_owned()
    } else {
        format!("{base}.00")
    }
}

fn parse_percent(s: &str) -> Option<(f64, NumberFormat)> {
    let number = s.strip_suffix('%')?.trim_end();
    let n = crate::value::parse_number(number)?;
    let code = fixed_code("0", decimals_of(number)) + "%";
    Some((n / 100., NumberFormat::new(code)))
}

/// Digits with correctly placed thousands separators: `1,234,567.8`.
fn parse_grouped_number(s: &str) -> Option<f64> {
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    let groups: Vec<&str> = int.split(',').collect();
    let well_grouped = groups.len() > 1
        && (1..=3).contains(&groups[0].len())
        && groups[1..].iter().all(|g| g.len() == 3)
        && groups.iter().all(|g| g.bytes().all(|b| b.is_ascii_digit()))
        && frac.bytes().all(|b| b.is_ascii_digit());
    if !well_grouped {
        return None;
    }
    s.replace(',', "").parse().ok()
}

fn parse_grouped(s: &str) -> Option<(f64, NumberFormat)> {
    let (sign, digits) = match s.strip_prefix('-') {
        Some(rest) => (-1., rest),
        None => (1., s),
    };
    let n = parse_grouped_number(digits)?;
    Some((
        sign * n,
        NumberFormat::new(fixed_code("#,##0", decimals_of(digits))),
    ))
}

fn parse_currency(s: &str) -> Option<(f64, NumberFormat)> {
    let (sign, rest) = match s.strip_prefix('-') {
        Some(rest) => (-1., rest.trim_start()),
        None => (1., s),
    };
    let amount = rest.strip_prefix('$')?.trim_start();
    let (sign, amount) = match amount.strip_prefix('-') {
        Some(a) => (-sign, a),
        None => (sign, amount),
    };
    let n = parse_grouped_number(amount).or_else(|| {
        let plain = amount.bytes().all(|b| b.is_ascii_digit() || b == b'.');
        plain.then(|| crate::value::parse_number(amount)).flatten()
    })?;
    let code = fixed_code("$#,##0", decimals_of(amount));
    Some((sign * n, NumberFormat::new(code)))
}

fn parse_time(s: &str) -> Option<(f64, String)> {
    let (clock, meridiem) = match s.rsplit_once(' ') {
        Some((clock, m)) if matches!(m.to_ascii_uppercase().as_str(), "AM" | "PM") => {
            (clock, Some(m.eq_ignore_ascii_case("PM")))
        }
        _ => (s, None),
    };
    let parts: Vec<&str> = clock.split(':').collect();
    if !(2..=3).contains(&parts.len())
        || parts
            .iter()
            .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let mut hour: u32 = parts[0].parse().ok()?;
    let minute: u32 = parts[1].parse().ok()?;
    let second: u32 = parts.get(2).map_or(Some(0), |s| s.parse().ok())?;
    if minute > 59 || second > 59 || parts[1].len() != 2 {
        return None;
    }
    match meridiem {
        Some(pm) => {
            if !(1..=12).contains(&hour) {
                return None;
            }
            hour = hour % 12 + if pm { 12 } else { 0 };
        }
        None if hour > 23 => return None,
        None => {}
    }
    let seconds = if parts.len() == 3 { ":ss" } else { "" };
    let code = match meridiem {
        Some(_) => format!("h:mm{seconds} AM/PM"),
        None => format!("h:mm{seconds}"),
    };
    Some((
        f64::from(hour * 3600 + minute * 60 + second) / 86_400.,
        code,
    ))
}

fn valid_date(y: i64, m: u32, d: u32) -> bool {
    if !(1900..=9999).contains(&y) || !(1..=12).contains(&m) || d == 0 {
        return false;
    }
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    let days_in_month = days_from_civil(ny, nm, 1) - days_from_civil(y, m, 1);
    i64::from(d) <= days_in_month
}

fn parse_date(s: &str) -> Option<(f64, &'static str)> {
    let num = |p: &str| -> Option<i64> {
        (!p.is_empty() && p.len() <= 4 && p.bytes().all(|b| b.is_ascii_digit()))
            .then(|| p.parse().ok())
            .flatten()
    };
    let (y, m, d, code) = if let [y, m, d] = s.split('-').collect::<Vec<_>>()[..] {
        if y.len() != 4 {
            return None;
        }
        (num(y)?, num(m)?, num(d)?, "yyyy-mm-dd")
    } else if let [m, d, y] = s.split('/').collect::<Vec<_>>()[..] {
        let year = num(y)?;
        // Two-digit years: 00-29 are 2000s, 30-99 are 1900s.
        let year = match y.len() {
            1 | 2 if year < 30 => 2000 + year,
            1 | 2 => 1900 + year,
            4 => year,
            _ => return None,
        };
        (year, num(m)?, num(d)?, "m/d/yyyy")
    } else {
        return None;
    };
    let (m, d) = (u32::try_from(m).ok()?, u32::try_from(d).ok()?);
    valid_date(y, m, d).then(|| (date_serial(y, i64::from(m), i64::from(d)), code))
}

fn parse_date_time(s: &str) -> Option<(f64, NumberFormat)> {
    if let Some((serial, code)) = parse_date(s) {
        return Some((serial, NumberFormat::new(code)));
    }
    if let Some((time, code)) = parse_time(s) {
        return Some((time, NumberFormat::new(code)));
    }
    let (date, time) = s.split_once(' ')?;
    let (serial, date_code) = parse_date(date)?;
    let (time, time_code) = parse_time(time.trim())?;
    Some((
        serial + time,
        NumberFormat::new(format!("{date_code} {time_code}")),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(code: &str, n: f64) -> String {
        NumberFormat::new(code).format(n)
    }

    #[test]
    fn text_format_shows_numbers_as_typed() {
        // As Excel 16.114 shows them (checked with the oracle).
        assert_eq!(f("@", 1234.567), "1234.567");
        assert_eq!(f("@", -1234.567), "-1234.567");
        assert_eq!(f("@", 0.), "0");
        assert_eq!(f("\"ID \"@", 42.), "ID 42");
        assert!(NumberFormat::new("@").is_text());
        assert!(NumberFormat::new("\"ID \"@").is_text());
        assert!(
            !NumberFormat::new("0;-0;0;@").is_text(),
            "a text section alone is not"
        );
        assert!(!NumberFormat::new("General").is_text());
    }

    #[test]
    fn fractions_of_a_second() {
        // Excel: 1234.567 is 13:36:28.8, not :29.0.
        assert_eq!(f("mm:ss.0", 1234.567), "36:28.8");
        assert_eq!(f("mm:ss", 1234.567), "36:29");
        assert_eq!(f("mm:ss.0", 0.), "00:00.0");
        assert_eq!(f("mm:ss.0", 45000.6), "24:00.0");
        assert_eq!(f("h:mm:ss.00", 45000.6), "14:24:00.00");
        assert_eq!(f("s.000", 0.5 + 1.2346 / 86_400.), "1.235");
        // Rounding the fraction up carries into the seconds.
        assert_eq!(f("ss.0", 59.96 / 86_400.), "00.0");
    }

    #[test]
    fn numeric_formats() {
        for (code, n, want) in [
            ("General", 0.1 + 0.2, "0.3"),
            ("0", 2.5, "3"),
            ("0.00", 1.23456, "1.23"),
            ("0.00", -0.001, "0.00"),
            ("#,##0", 1234567.0, "1,234,567"),
            ("#,##0.00", -1234.5, "-1,234.50"),
            ("$#,##0.00", 1234.5, "$1,234.50"),
            ("$#,##0.00;($#,##0.00)", -5.0, "($5.00)"),
            ("0;-0;\"zero\"", 0.0, "zero"),
            ("0%", 0.125, "13%"),
            ("0.0%", 0.125, "12.5%"),
            ("#.##", 0.5, ".5"),
            ("0.0#", 2.0, "2.0"),
            ("0.0#", 2.25, "2.25"),
            ("0.00E+00", 12345.0, "1.23E+04"),
            ("0.00E+00", 0.00012, "1.20E-04"),
            ("0.0E+0", 9.99, "1.0E+1"),
            ("#,##0,\"K\"", 12_345.0, "12K"),
            ("[Red]0.0", 1.25, "1.3"),
            ("[$€-407]#,##0.00", 2.0, "€2.00"),
            ("0 \"units\"", 3.0, "3 units"),
            ("\\(0\\)", 7.0, "(7)"),
            ("00000", 42.0, "00042"),
        ] {
            assert_eq!(f(code, n), want, "{code} with {n}");
        }
    }

    #[test]
    fn the_1904_date_system_shifts_serials_by_1462_days() {
        let f = |code: &str, n: f64| NumberFormat::new(code).format_in(n, DateSystem::From1904);
        assert_eq!(f("yyyy-mm-dd", 0.), "1904-01-01");
        assert_eq!(f("yyyy-mm-dd", 44871.), "2026-11-07");
        assert_eq!(f("dddd d mmmm yyyy", 44871.), "Saturday 7 November 2026");
        assert_eq!(f("h:mm", 0.5), "12:00");
        assert_eq!(f("[h]:mm", 1.5), "36:00", "elapsed times are spans");
        assert_eq!(
            parse_formatted_in("2026-11-07", DateSystem::From1904).map(|(n, _)| n),
            Some(44871.)
        );
        assert_eq!(
            parse_formatted_in("2026-11-07 12:00", DateSystem::From1904).map(|(n, _)| n),
            Some(44871.5)
        );
        assert_eq!(
            parse_formatted_in("14:30", DateSystem::From1904).map(|(n, _)| n),
            parse_formatted("14:30").map(|(n, _)| n)
        );
        assert_eq!(parse_formatted_in("1903-12-31", DateSystem::From1904), None);
        assert_eq!(
            parse_formatted_in("12%", DateSystem::From1904).map(|(n, _)| n),
            Some(0.12)
        );
    }

    #[test]
    fn dates_and_times() {
        // 2026-11-07 is serial 46333.
        assert_eq!(date_serial(2026, 11, 7), 46333.0);
        for (code, serial, want) in [
            ("yyyy-mm-dd", 46333.0, "2026-11-07"),
            ("m/d/yyyy", 46333.0, "11/7/2026"),
            ("d mmm yy", 46333.0, "7 Nov 26"),
            ("dddd, mmmm d", 46333.0, "Saturday, November 7"),
            ("h:mm", 0.5 + 1.0 / 1440.0, "12:01"),
            ("h:mm AM/PM", 0.75, "6:00 PM"),
            ("hh:mm:ss", 0.25 + 30.0 / 86_400.0, "06:00:30"),
            ("yyyy-mm-dd hh:mm", 46_333.999_999_9, "2026-11-08 00:00"),
            ("[h]:mm", 1.5, "36:00"),
            ("mm:ss", 90.0 / 86_400.0, "01:30"),
            ("yyyy-mm-dd", 1.0, "1900-01-01"),
            ("yyyy-mm-dd", 59.0, "1900-02-28"),
            ("yyyy-mm-dd", 60.0, "1900-02-29"),
            ("yyyy-mm-dd", 61.0, "1900-03-01"),
            ("yyyy-mm-dd", -1.0, "#####"),
        ] {
            assert_eq!(f(code, serial), want, "{code} with {serial}");
        }
        assert_eq!(date_serial(1900, 1, 1), 1.0);
        assert_eq!(date_serial(1900, 3, 1), 61.0);
        assert_eq!(date_serial(2026, 13, 1), date_serial(2027, 1, 1));
        assert_eq!(date_serial(2026, 3, 0), date_serial(2026, 2, 28));
    }

    #[test]
    fn typed_input() {
        // Compare in whole seconds: fractions of a day are not exact in binary.
        let p = |s: &str| {
            parse_formatted(s).map(|(n, f)| ((n * 86_400.).round() / 86_400., f.code().to_owned()))
        };
        let t = |hours: f64| (hours * 3600.).round() / 86_400.;
        assert_eq!(parse_formatted("12%").map(|(n, _)| n), Some(0.12));
        assert_eq!(p("12%").map(|(_, c)| c).as_deref(), Some("0%"));
        assert_eq!(p("12.5%").map(|(_, c)| c).as_deref(), Some("0.00%"));
        assert_eq!(p("$1,234.5"), Some((1234.5, "$#,##0.00".into())));
        assert_eq!(p("-$3"), Some((-3.0, "$#,##0".into())));
        assert_eq!(p("1,000"), Some((1000.0, "#,##0".into())));
        assert_eq!(p("2026-11-07"), Some((46333.0, "yyyy-mm-dd".into())));
        assert_eq!(p("11/7/26"), Some((46333.0, "m/d/yyyy".into())));
        assert_eq!(p("14:30"), Some((t(14.5), "h:mm".into())));
        assert_eq!(p("2:30 pm"), Some((t(14.5), "h:mm AM/PM".into())));
        assert_eq!(
            p("2026-11-07 06:00"),
            Some((46333.25, "yyyy-mm-dd h:mm".into()))
        );
        for text in [
            "1,2",
            "12,34",
            "2026-02-30",
            "13/1/2026",
            "25:00",
            "1:5",
            "$",
            "%",
            "42",
            "a%",
        ] {
            assert_eq!(p(text), None, "{text:?}");
        }
    }

    #[test]
    fn changing_decimals() {
        let d = |code: &str, delta| {
            NumberFormat::new(code)
                .with_decimals(delta)
                .map(|f| f.code().to_owned())
        };
        assert_eq!(d("0", 1).as_deref(), Some("0.0"));
        assert_eq!(d("#,##0.00", 1).as_deref(), Some("#,##0.000"));
        assert_eq!(d("#,##0.00", -2).as_deref(), Some("#,##0"));
        assert_eq!(d("0.0%", -1).as_deref(), Some("0%"));
        assert_eq!(
            d("$#,##0.00;($#,##0.00)", 1).as_deref(),
            Some("$#,##0.000;($#,##0.000)")
        );
        assert_eq!(d("0.00E+00", -1).as_deref(), Some("0.0E+00"));
        assert_eq!(d("0 \"0.0\"", 1).as_deref(), Some("0.0 \"0.0\""));
        assert_eq!(d("yyyy-mm-dd", 1), None);
        assert_eq!(d("General", 1), None);
    }
}
