//! Reading an entry: what a text stands for, and the format its spelling
//! implies.
//!
//! The rules are Excel's as `oracle/` records them. An amount is read
//! first ([`amount`]): a number, with at most one sign or a pair of
//! parentheses, one currency symbol or percent sign, separators between
//! its thousands, an exponent or a fraction. What is not one is read as a
//! date, a time, or both in either order ([`moment`]). What is neither is
//! text.

use std::borrow::Cow;

use super::{DateOrder, EntryLocale};
use crate::format::{DateSystem, date_serial, is_date_of};
use crate::{CellError, CellValue, NumberFormat};

/// Where a text is read, since Excel does not read it alike everywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Typed into a cell, or a field of a CSV file, which is read alike
    /// but for a leading `'` (see [`read_entry`]). A space before a date
    /// or a time makes it text.
    Cell,
    /// Text where arithmetic wants a number, `="5%"+0`. A space before a
    /// date or a time is refused as in a cell.
    Operand,
    /// The argument of VALUE, DATEVALUE and TIMEVALUE, and what
    /// NUMBERVALUE reads once it has taken the separators out.
    Function,
}

/// The longest text VALUE and arithmetic read as a number.
const LONGEST_ARGUMENT: usize = 255;

/// A number read from text.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// The number; a date is its serial in the 1900 system.
    pub number: f64,
    /// The code of the format the spelling implies, `None` for General.
    pub format: Option<Cow<'static, str>>,
    pub kind: Kind,
}

/// What kind of number a text was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Amount,
    /// A time of day or a duration, with no date.
    Time,
    /// A date, with or without a time.
    Date,
}

/// What an attempt at a number came to.
enum Outcome {
    Number(Reading),
    /// Text, but with the format of the number it nearly was: Excel
    /// gives `1E999` the scientific format and leaves it text.
    Text(Option<&'static str>),
}

const PLAIN: Outcome = Outcome::Text(None);

const SCIENTIFIC: &str = "0.00E+00";
const PERCENT: &str = "0%";
const PERCENT_2: &str = "0.00%";
const DAY_MONTH: &str = "d-mmm";
const DAY_MONTH_YEAR: &str = "d-mmm-yy";
const MONTH_YEAR: &str = "mmm-yy";

/// What a cell holds once `input` is typed into it, when `input` is not
/// a formula, and the number format its spelling implies. `None` for
/// nothing at all. A leading `'` makes text of what follows it. Dates are
/// serials in `system`; one before its first day stays text.
pub fn read_entry(
    input: &str,
    locale: &EntryLocale,
    system: DateSystem,
) -> Option<(CellValue, Option<NumberFormat>)> {
    if input.is_empty() {
        return None;
    }
    if let Some(text) = input.strip_prefix('\'') {
        return Some((CellValue::Text(text.to_owned()), None));
    }
    let text = || CellValue::Text(input.to_owned());
    Some(match outcome(input, Place::Cell, locale) {
        Outcome::Number(r) => {
            let format = r.format.map(NumberFormat::new);
            match r.kind {
                Kind::Date => {
                    let serial = system.from_1900(r.number);
                    if serial < 0. {
                        return Some((text(), None));
                    }
                    (CellValue::Number(serial), format)
                }
                Kind::Amount | Kind::Time => (CellValue::Number(r.number), format),
            }
        }
        Outcome::Text(Some(code)) => (text(), Some(NumberFormat::new(code))),
        Outcome::Text(None) => (read_literal(input).unwrap_or_else(text), None),
    })
}

/// `TRUE`, `FALSE` or an error value, in any letter case.
fn read_literal(input: &str) -> Option<CellValue> {
    match input.len() {
        4 if input.eq_ignore_ascii_case("TRUE") => Some(CellValue::Bool(true)),
        5 if input.eq_ignore_ascii_case("FALSE") => Some(CellValue::Bool(false)),
        _ if input.starts_with('#') => CellError::parse(input)
            // zcel's own name for a circular reference; Excel has none.
            .filter(|e| *e != CellError::Circular)
            .map(CellValue::Error),
        _ => None,
    }
}

/// The number `text` stands for in `place`, or `None` when it is text
/// there.
pub fn read_number(text: &str, place: Place, locale: &EntryLocale) -> Option<Reading> {
    match outcome(text, place, locale) {
        Outcome::Number(r) => Some(r),
        Outcome::Text(_) => None,
    }
}

fn outcome(text: &str, place: Place, locale: &EntryLocale) -> Outcome {
    // Every number has a digit, so most text is told by this alone.
    if !text.bytes().any(|b| b.is_ascii_digit()) {
        return PLAIN;
    }
    if place != Place::Cell && text.len() > LONGEST_ARGUMENT {
        return PLAIN;
    }
    let trimmed = text.trim_matches(' ');
    if let Some(outcome) = amount(trimmed, locale) {
        return outcome;
    }
    if place != Place::Function && text.starts_with(' ') {
        return PLAIN;
    }
    let pivot = match place {
        Place::Cell => locale.two_digit_year_max,
        Place::Operand | Place::Function => locale.function_year_max,
    };
    moment(trimmed, locale, pivot).unwrap_or(PLAIN)
}

// ---- Amounts -----------------------------------------------------------

/// The digits of a number being read: the first fifteen significant ones,
/// which are all Excel keeps, and the power of ten they stand at.
#[derive(Default)]
struct Mantissa {
    digits: u64,
    kept: u32,
    exp: i32,
}

impl Mantissa {
    fn push(&mut self, digit: u8, after_point: bool) {
        if self.kept < 15 {
            if digit != 0 || self.digits != 0 {
                self.kept += 1;
            }
            self.digits = self.digits * 10 + u64::from(digit);
            if after_point {
                self.exp -= 1;
            }
        } else if !after_point {
            self.exp += 1;
        }
    }

    /// The power of ten the first digit stands at, zero for no digits.
    fn magnitude(&self) -> i32 {
        match self.digits {
            0 => 0,
            digits => self.exp + digits.ilog10() as i32,
        }
    }

    /// The number, `exp` powers of ten up.
    fn value(&self, exp: i32) -> f64 {
        const POWERS: [f64; 23] = [
            1., 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
            1e16, 1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
        ];
        let exp = self.exp + exp;
        let digits = self.digits as f64;
        // Fifteen digits and these powers are exact, so one operation on
        // them rounds as reading the whole text would.
        match POWERS.get(exp.unsigned_abs() as usize) {
            Some(power) if exp < 0 => digits / power,
            Some(power) => digits * power,
            None if self.digits == 0 => 0.,
            None => format!("{}e{exp}", self.digits)
                .parse()
                .unwrap_or(f64::INFINITY),
        }
    }
}

/// How an amount's digits were written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spelling {
    /// `5`, or `5.0` when it has a point.
    Plain {
        point: bool,
        grouped: bool,
    },
    Scientific,
    /// `3 1/2`, with a denominator of one digit or more.
    Fraction {
        short: bool,
    },
}

/// The currency symbols read beside the system's own, each with its
/// formats: before and after the amount, without decimals and with two.
const EURO: char = '€';
const EURO_FORMATS: [[&str; 2]; 2] = [
    [
        "[$€-2] #,##0;[Red]-[$€-2] #,##0",
        "[$€-2] #,##0.00;[Red]-[$€-2] #,##0.00",
    ],
    [
        "#,##0 [$€-1];[Red]-#,##0 [$€-1]",
        "#,##0.00 [$€-1];[Red]-#,##0.00 [$€-1]",
    ],
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Currency {
    System,
    EuroBefore,
    EuroAfter,
}

/// Reads `text`, without spaces around it, as an amount. `None` when it
/// is none, and may be a date.
fn amount(text: &str, locale: &EntryLocale) -> Option<Outcome> {
    let mut rest = text;
    let (mut signed, mut negative) = (false, false);
    let (mut open, mut parenthesized) = (false, false);
    let mut percent = false;
    let mut currency = None;
    // What may stand before the digits, each once, in any order but that
    // a sign and parentheses exclude each other.
    loop {
        let c = rest.chars().next()?;
        match c {
            ' ' => {}
            '+' | '-' if !signed && !open => {
                signed = true;
                negative = c == '-';
            }
            '(' if !signed && !open => open = true,
            '%' if !percent && currency.is_none() => percent = true,
            EURO if !percent && currency.is_none() => currency = Some(Currency::EuroBefore),
            _ if c.is_ascii_digit() || c == locale.decimal => break,
            _ => {
                let after = rest
                    .strip_prefix(locale.currency)
                    .filter(|_| locale.currency_leads && !percent && currency.is_none())?;
                currency = Some(Currency::System);
                rest = after;
                continue;
            }
        }
        rest = &rest[c.len_utf8()..];
    }
    let (mantissa, exponent, part, spelling, mut rest) = digits(rest, locale)?;
    // And what may stand after them.
    let mut extra_percent = false;
    while let Some(c) = rest.chars().next() {
        match c {
            ' ' => {}
            ')' if open => {
                open = false;
                parenthesized = true;
            }
            '%' if currency.is_none() => {
                extra_percent |= percent;
                percent = true;
            }
            EURO if !percent && currency.is_none() => currency = Some(Currency::EuroAfter),
            _ => {
                let after = rest
                    .strip_prefix(locale.currency)
                    .filter(|_| !locale.currency_leads && !percent && currency.is_none())?;
                currency = Some(Currency::System);
                rest = after;
                continue;
            }
        }
        rest = &rest[c.len_utf8()..];
    }
    if open {
        return None;
    }
    let format = format_of(spelling, percent, currency, locale);
    if extra_percent {
        // Text that kept the format of what its first `%` made it.
        return Some(Outcome::Text(match spelling {
            Spelling::Scientific => Some(SCIENTIFIC),
            Spelling::Fraction { .. } => Some(PERCENT_2),
            Spelling::Plain { .. } => None,
        }));
    }
    // Excel leaves what is out of a number's reach as text: by the
    // exponent as written above, by the place of the first digit below.
    let out_of_reach = Some(Outcome::Text(
        (spelling == Spelling::Scientific && !signed).then_some(SCIENTIFIC),
    ));
    if exponent > 308 || mantissa.magnitude() + exponent < -309 {
        return out_of_reach;
    }
    let hundredth = if percent { -2 } else { 0 };
    let mut number = match part {
        0. => mantissa.value(exponent + hundredth),
        part if percent => mantissa.value(-2) + part / 100.,
        part => mantissa.value(0) + part,
    };
    if number >= 1e308 {
        return out_of_reach;
    }
    if number < f64::MIN_POSITIVE {
        number = 0.;
    }
    if (negative || parenthesized) && number != 0. {
        number = -number;
    }
    Some(Outcome::Number(Reading {
        number,
        format,
        kind: Kind::Amount,
    }))
}

/// The unsigned digits `text` starts with: the mantissa, the exponent
/// written, the fraction beside a whole number, how it was all written,
/// and what is left of the text.
fn digits<'a>(
    text: &'a str,
    locale: &EntryLocale,
) -> Option<(Mantissa, i32, f64, Spelling, &'a str)> {
    let mut mantissa = Mantissa::default();
    let (mut point, mut grouped) = (false, false);
    // Digits in all, and since the last separator.
    let (mut count, mut run) = (0, 0);
    let mut end = text.len();
    for (i, c) in text.char_indices() {
        if c.is_ascii_digit() {
            mantissa.push(c as u8 - b'0', point);
            count += 1;
            run += 1;
        } else if c == locale.decimal && !point {
            // A group is three digits or more; Excel does not mind more.
            if grouped && run < 3 {
                return None;
            }
            point = true;
        } else if c == locale.group && !point {
            // Nothing but zeros cannot be a group's head.
            if run == 0 || (grouped && run < 3) || mantissa.digits == 0 {
                return None;
            }
            grouped = true;
            run = 0;
        } else {
            end = i;
            break;
        }
    }
    if count == 0 || (grouped && !point && run < 3) {
        return None;
    }
    let rest = &text[end..];
    let plain = Spelling::Plain { point, grouped };
    let mut after = rest.chars();
    match after.next() {
        Some('e' | 'E') => {
            let written = after.as_str();
            let (down, written) = match written.as_bytes().first() {
                Some(b'-') => (true, &written[1..]),
                Some(b'+') => (false, &written[1..]),
                _ => (false, written),
            };
            let (exponent, rest) = leading_digits(written)?;
            // Any exponent out of reach will do for one that is longer.
            let exponent = exponent
                .bytes()
                .fold(0, |n: i32, b| (n * 10 + i32::from(b - b'0')).min(9999));
            let exponent = if down { -exponent } else { exponent };
            Some((mantissa, exponent, 0., Spelling::Scientific, rest))
        }
        // One space, then the fraction. Anything else after the space is
        // for the caller to make sense of.
        Some(' ') if !point => {
            let fraction = || {
                let (n, rest) = leading_digits(after.as_str())?;
                let (d, rest) = leading_digits(rest.strip_prefix('/')?)?;
                let part = |s: &str| s.parse::<u32>().ok().filter(|n| *n <= 32767);
                let (n, d) = (part(n)?, part(d).filter(|d| *d != 0)?);
                Some((n, d, rest))
            };
            Some(match fraction() {
                Some((n, d, rest)) => (
                    mantissa,
                    0,
                    f64::from(n) / f64::from(d),
                    Spelling::Fraction { short: d < 10 },
                    rest,
                ),
                None => (mantissa, 0, 0., plain, rest),
            })
        }
        _ => Some((mantissa, 0, 0., plain, rest)),
    }
}

/// The digits `text` starts with, at least one, and the rest.
fn leading_digits(text: &str) -> Option<(&str, &str)> {
    let end = text
        .bytes()
        .position(|b| !b.is_ascii_digit())
        .unwrap_or(text.len());
    (end > 0).then(|| text.split_at(end))
}

/// The format an amount's spelling implies, `None` for General.
fn format_of(
    spelling: Spelling,
    percent: bool,
    currency: Option<Currency>,
    locale: &EntryLocale,
) -> Option<Cow<'static, str>> {
    let (point, grouped) = match spelling {
        // Either keeps its format beside a currency symbol.
        Spelling::Scientific => return Some(SCIENTIFIC.into()),
        Spelling::Fraction { .. } if percent => return Some(PERCENT_2.into()),
        Spelling::Fraction { short: true } => return Some("# ?/?".into()),
        Spelling::Fraction { short: false } => return Some("# ??/??".into()),
        Spelling::Plain { point, grouped } => (point, grouped),
    };
    if percent {
        return Some(if point { PERCENT_2 } else { PERCENT }.into());
    }
    let two = usize::from(point);
    match currency {
        Some(Currency::EuroBefore) => Some(EURO_FORMATS[0][two].into()),
        Some(Currency::EuroAfter) => Some(EURO_FORMATS[1][two].into()),
        Some(Currency::System) => Some(locale.currency_formats[two].into()),
        None if grouped => Some(if point { "#,##0.00" } else { "#,##0" }.into()),
        None => None,
    }
}

// ---- Dates and times ---------------------------------------------------

/// A piece of a date or a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Piece<'a> {
    Number(&'a str),
    Word(&'a str),
    /// `/`, `-` or the locale's own date separator.
    Separator(char),
    Colon,
    Comma,
    Point,
}

/// The pieces of a text, each with whether a space comes before it. No
/// date and time together have more than these.
struct Pieces<'a> {
    list: [(Piece<'a>, bool); MOST_PIECES],
    len: usize,
}

const MOST_PIECES: usize = 18;

impl<'a> Pieces<'a> {
    fn of(text: &'a str, locale: &EntryLocale) -> Option<Self> {
        let mut pieces = Self {
            list: [(Piece::Comma, false); MOST_PIECES],
            len: 0,
        };
        let (mut rest, mut spaced) = (text, false);
        while let Some(c) = rest.chars().next() {
            if c == ' ' {
                spaced = true;
                rest = &rest[1..];
                continue;
            }
            let (piece, len) = if c.is_ascii_digit() {
                let (number, _) = leading_digits(rest)?;
                (Piece::Number(number), number.len())
            } else if c.is_alphabetic() {
                let end = rest
                    .find(|c: char| !c.is_alphabetic())
                    .unwrap_or(rest.len());
                (Piece::Word(&rest[..end]), end)
            } else if c == locale.time_separator {
                (Piece::Colon, c.len_utf8())
            } else if matches!(c, '/' | '-') || c == locale.date_separator {
                (Piece::Separator(c), c.len_utf8())
            } else if c == locale.decimal {
                (Piece::Point, c.len_utf8())
            } else if c == ',' {
                (Piece::Comma, 1)
            } else {
                return None;
            };
            *pieces.list.get_mut(pieces.len)? = (piece, spaced);
            pieces.len += 1;
            spaced = false;
            rest = &rest[len..];
        }
        Some(pieces)
    }

    fn get(&self, i: usize) -> Option<Piece<'a>> {
        self.list[..self.len].get(i).map(|(piece, _)| *piece)
    }

    fn number(&self, i: usize) -> Option<&'a str> {
        match self.get(i) {
            Some(Piece::Number(n)) => Some(n),
            _ => None,
        }
    }

    fn word(&self, i: usize) -> Option<&'a str> {
        match self.get(i) {
            Some(Piece::Word(w)) => Some(w),
            _ => None,
        }
    }

    fn is_separator(&self, i: usize) -> bool {
        matches!(self.get(i), Some(Piece::Separator(_)))
    }

    /// Whether a space comes before piece `i`.
    fn spaced(&self, i: usize) -> bool {
        self.list[..self.len].get(i).is_some_and(|(_, s)| *s)
    }
}

/// The value of a part of a date or a time: at most four digits, and no
/// zero in front of one longer than two.
fn part(digits: &str) -> Option<u32> {
    (digits.len() <= 4 && !(digits.len() > 2 && digits.starts_with('0')))
        .then(|| digits.parse().ok())
        .flatten()
}

/// Reads dates and times out of the pieces of a text.
struct Reader<'a> {
    pieces: Pieces<'a>,
    locale: &'a EntryLocale,
    /// The last year a two-digit year stands for.
    pivot: i64,
}

/// A date read, and the piece after it.
struct Date {
    serial: f64,
    format: &'static str,
    end: usize,
}

/// A time read, and the piece after it.
struct Time {
    /// `None` when it is written as a time and is none: `24:60`.
    milliseconds: Option<i64>,
    style: TimeStyle,
    end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TimeStyle {
    /// A time of day, with its format.
    Clock(&'static str),
    /// With a fraction of a second.
    Fine,
    /// 24 hours or more.
    Long,
    /// With sixty or more minutes or seconds, which is shown as a number.
    Carried,
}

impl Time {
    fn days(&self) -> Option<f64> {
        self.milliseconds
            .map(|ms| ((ms / 1000) as f64 + (ms % 1000) as f64 / 1000.) / 86_400.)
    }
}

/// Reads `text`, without spaces around it, as a date, a time, or both.
fn moment(text: &str, locale: &EntryLocale, pivot: i64) -> Option<Outcome> {
    let first = text.chars().next()?;
    if !(first.is_ascii_digit() || first.is_alphabetic()) {
        return None;
    }
    let reader = Reader {
        pieces: Pieces::of(text, locale)?,
        locale,
        pivot,
    };
    let len = reader.pieces.len;
    if let Some(time) = reader.time(0) {
        if time.end == len {
            let format = match time.style {
                TimeStyle::Clock(code) => Some(code),
                TimeStyle::Fine => Some("mm:ss.0"),
                TimeStyle::Long => Some("[h]:mm:ss"),
                TimeStyle::Carried => None,
            };
            return Some(Outcome::Number(Reading {
                number: time.days()?,
                format: format.map(Cow::Borrowed),
                kind: Kind::Time,
            }));
        }
        // Then a date, after a comma perhaps. One that starts with a
        // separator has lost its first number to the time.
        let at = match reader.pieces.get(time.end) {
            Some(Piece::Comma) if reader.pieces.spaced(time.end + 1) => time.end + 1,
            Some(Piece::Separator(_)) => time.end + 1,
            _ => time.end,
        };
        let date = reader.date(at).filter(|d| d.end == len)?;
        return reader.both(&date, &time);
    }
    let date = reader.date(0)?;
    if date.end == len {
        return Some(Outcome::Number(Reading {
            number: date.serial,
            format: Some(date.format.into()),
            kind: Kind::Date,
        }));
    }
    if !reader.pieces.spaced(date.end) {
        return None;
    }
    let time = reader.time(date.end).filter(|t| t.end == len)?;
    reader.both(&date, &time)
}

impl Reader<'_> {
    /// A date and a time together.
    fn both(&self, date: &Date, time: &Time) -> Option<Outcome> {
        let Some(days) = time.days() else {
            // The date is in, so its format stays though the text does.
            return Some(Outcome::Text(Some(date.format)));
        };
        let format = match time.style {
            TimeStyle::Clock(_) => Some(Cow::Borrowed(self.locale.date_and_time)),
            TimeStyle::Fine => Some("mm:ss.0".into()),
            TimeStyle::Long | TimeStyle::Carried => None,
        };
        Some(Outcome::Number(Reading {
            number: date.serial + days,
            format,
            kind: Kind::Date,
        }))
    }

    /// Whether the word at `i` marks morning or afternoon: `Some(true)`
    /// for afternoon. It stands apart from what it follows.
    fn half_day(&self, i: usize) -> Option<bool> {
        let word = self.pieces.word(i).filter(|_| self.pieces.spaced(i))?;
        let is = |name: &str| {
            let first = name.chars().next().map_or(0, char::len_utf8);
            word.eq_ignore_ascii_case(name) || word.eq_ignore_ascii_case(&name[..first])
        };
        if is(self.locale.am) {
            Some(false)
        } else if is(self.locale.pm) {
            Some(true)
        } else {
            None
        }
    }

    /// Whether a time starts at piece `i`.
    fn starts_time(&self, i: usize) -> bool {
        self.pieces.number(i).is_some()
            && (self.pieces.get(i + 1) == Some(Piece::Colon) || self.half_day(i + 1).is_some())
    }

    /// The time that starts at piece `i`.
    fn time(&self, i: usize) -> Option<Time> {
        if !self.starts_time(i) {
            return None;
        }
        let p = &self.pieces;
        let mut parts = [part(p.number(i)?)?, 0, 0];
        let (mut count, mut at) = (1, i + 1);
        // Whether the last part is there, or only its colon.
        let mut closed = true;
        while count < 3 && p.get(at) == Some(Piece::Colon) {
            at += 1;
            closed = false;
            if let Some(digits) = p.number(at) {
                parts[count] = part(digits)?;
                closed = true;
                at += 1;
            }
            count += 1;
            if !closed {
                break;
            }
        }
        let mut thousandths = None;
        let mut point = false;
        if closed && count > 1 && p.get(at) == Some(Piece::Point) {
            at += 1;
            point = true;
            if let Some(digits) = p.number(at) {
                thousandths = Some(thousandths_of(digits));
                point = false;
                at += 1;
            }
        }
        let half_day = self.half_day(at).filter(|_| closed && !point);
        if half_day.is_some() {
            at += 1;
            if p.get(at) == Some(Piece::Point) {
                at += 1;
            }
        }
        // A hyphen at the very end is passed over.
        if p.get(at) == Some(Piece::Separator('-')) && at + 1 == p.len && closed {
            at += 1;
        }
        // Two parts with a fraction are minutes and seconds.
        let [h, m, s] = match (count, thousandths) {
            (2, Some(_)) => [0, parts[0], parts[1]],
            _ => parts,
        };
        // One part may run over: the hours past a day, or the minutes
        // or the seconds past sixty.
        let over = usize::from(h > 23) + usize::from(m > 59) + usize::from(s > 59);
        let (hours, valid) = match half_day {
            Some(afternoon) => (
                h % 12 + if afternoon { 12 } else { 0 },
                h <= 12 && over == 0,
            ),
            None => (h, over <= 1),
        };
        let style = if thousandths.is_some() {
            TimeStyle::Fine
        } else if h > 23 {
            TimeStyle::Long
        } else if over > 0 {
            TimeStyle::Carried
        } else {
            TimeStyle::Clock(match (count == 3 && closed, half_day.is_some()) {
                (false, false) => "h:mm",
                (true, false) => "h:mm:ss",
                (false, true) => "h:mm AM/PM",
                (true, true) => "h:mm:ss AM/PM",
            })
        };
        let seconds = i64::from(hours) * 3600 + i64::from(m) * 60 + i64::from(s);
        Some(Time {
            milliseconds: valid.then(|| seconds * 1000 + thousandths.unwrap_or(0)),
            style,
            end: at,
        })
    }

    /// The month `word` names: its name or the start of it, three
    /// letters at least.
    fn month(&self, word: &str) -> Option<i64> {
        let names = self.locale.names;
        let starts = |name: &str| {
            let mut letters = name.chars().flat_map(char::to_lowercase);
            word.chars()
                .flat_map(char::to_lowercase)
                .all(|c| letters.next() == Some(c))
        };
        if word.chars().count() < 3 {
            return None;
        }
        let at = (0..12).find(|i| starts(names.months[*i]))?;
        Some(at as i64 + 1)
    }

    /// The year `digits` write: four digits, or one or two in the hundred
    /// years up to the pivot.
    fn year(&self, digits: &str) -> Option<i64> {
        let n = i64::from(part(digits)?);
        match digits.len() {
            1 | 2 => {
                let year = self.pivot - self.pivot.rem_euclid(100) + n;
                Some(if year > self.pivot { year - 100 } else { year })
            }
            4 => (1900..=9999).contains(&n).then_some(n),
            _ => None,
        }
    }

    /// The date that starts at piece `i`.
    fn date(&self, i: usize) -> Option<Date> {
        match self.pieces.get(i)? {
            Piece::Number(first) => {
                let word = i + 1 + usize::from(self.pieces.is_separator(i + 1));
                match self.pieces.word(word).and_then(|w| self.month(w)) {
                    Some(month) => self.day_first(first, month, word + 1),
                    None => self.numeric(first, i),
                }
            }
            Piece::Word(word) => self.month_first(self.month(word)?, i + 1),
            _ => None,
        }
    }

    /// `15-Jan-2024` or `15 Jan`, from what follows the month.
    fn day_first(&self, day: &str, month: i64, at: usize) -> Option<Date> {
        let day = i64::from(part(day)?);
        let separated = self.pieces.is_separator(at);
        let year = at + usize::from(separated);
        match self.pieces.number(year) {
            Some(digits) if !self.starts_time(year) => Some(Date {
                serial: serial(self.year(digits)?, month, day)?,
                format: DAY_MONTH_YEAR,
                end: year + 1,
            }),
            _ if separated => None,
            _ => Some(Date {
                serial: serial(super::this_year(), month, day)?,
                format: DAY_MONTH,
                end: at,
            }),
        }
    }

    /// `Jan 15, 2024`, `Jan 15` or `Jan 2024`, from what follows the
    /// month.
    fn month_first(&self, month: i64, at: usize) -> Option<Date> {
        let at = at + usize::from(self.pieces.is_separator(at));
        let digits = self.pieces.number(at)?;
        if self.pieces.get(at + 1) == Some(Piece::Comma) {
            let year = self
                .pieces
                .number(at + 2)
                .filter(|_| self.pieces.spaced(at + 2))?;
            return Some(Date {
                serial: serial(self.year(year)?, month, i64::from(part(digits)?))?,
                format: DAY_MONTH_YEAR,
                end: at + 3,
            });
        }
        self.in_month(month, digits, at + 1)
    }

    /// A month and one number: a day of this year where there is such a
    /// day, or else a year.
    fn in_month(&self, month: i64, digits: &str, end: usize) -> Option<Date> {
        let day = i64::from(part(digits)?);
        if let Some(serial) = serial(super::this_year(), month, day) {
            return Some(Date {
                serial,
                format: DAY_MONTH,
                end,
            });
        }
        Some(Date {
            serial: serial(self.year(digits)?, month, 1)?,
            format: MONTH_YEAR,
            end,
        })
    }

    /// A date all in numbers, two or three of them.
    fn numeric(&self, a: &str, i: usize) -> Option<Date> {
        let p = &self.pieces;
        if !p.is_separator(i + 1) {
            return None;
        }
        let b = p.number(i + 2)?;
        let n = |digits: &str| part(digits).map(i64::from);
        if p.is_separator(i + 3) {
            let c = p.number(i + 4)?;
            // Four digits in front are a year in every order.
            let (year, month, day) = if a.len() == 4 {
                (a, b, c)
            } else {
                match self.locale.date_order {
                    DateOrder::MonthDayYear => (c, a, b),
                    DateOrder::DayMonthYear => (c, b, a),
                    DateOrder::YearMonthDay => (a, b, c),
                }
            };
            return Some(Date {
                serial: serial(self.year(year)?, n(month)?, n(day)?)?,
                format: self.locale.short_date,
                end: i + 5,
            });
        }
        // Two: a day of this year, or a month and a year.
        if self.locale.date_order == DateOrder::DayMonthYear
            && let Some(serial) = serial(super::this_year(), n(b)?, n(a)?)
        {
            return Some(Date {
                serial,
                format: DAY_MONTH,
                end: i + 3,
            });
        }
        if self.locale.date_order == DateOrder::DayMonthYear {
            return Some(Date {
                serial: serial(self.year(b)?, n(a)?, 1)?,
                format: MONTH_YEAR,
                end: i + 3,
            });
        }
        self.in_month(n(a)?, b, i + 3)
    }
}

/// The serial of a day there is, the 29th of February 1900 among them.
fn serial(year: i64, month: i64, day: i64) -> Option<f64> {
    is_date_of(year, month, day).then(|| date_serial(year, month, day))
}

/// A decimal fraction in thousandths, rounded.
fn thousandths_of(digits: &str) -> i64 {
    let digit = |i: usize| digits.as_bytes().get(i).map_or(0, |b| i64::from(b - b'0'));
    digit(0) * 100 + digit(1) * 10 + digit(2) + i64::from(digit(3) >= 5)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(input: &str, locale: &EntryLocale, system: DateSystem) -> (CellValue, String) {
        let (value, format) = read_entry(input, locale, system).expect("an entry");
        let code = format.map_or_else(|| "General".to_owned(), |f| f.code().to_owned());
        (value, code)
    }

    #[test]
    fn dates_in_a_book_counting_from_1904() {
        let t = |s: &str| typed(s, &EntryLocale::EN_US, DateSystem::From1904).0;
        assert_eq!(t("2026-11-07"), CellValue::Number(44871.));
        assert_eq!(t("2026-11-07 12:00"), CellValue::Number(44871.5));
        assert_eq!(t("36:00"), CellValue::Number(1.5), "a span has no date");
        assert_eq!(t("12%"), CellValue::Number(0.12));
        assert_eq!(t("12/31/1903"), CellValue::Text("12/31/1903".into()));
    }

    /// The reader takes its conventions from the locale. This one is put
    /// together for the test, and no Excel has been asked about it.
    #[test]
    fn another_locale() {
        let locale = EntryLocale {
            decimal: ',',
            group: '.',
            list: ';',
            date_order: DateOrder::DayMonthYear,
            date_separator: '.',
            currency: "kr",
            currency_leads: false,
            currency_formats: ["#,##0 \"kr\"", "#,##0.00 \"kr\""],
            short_date: "dd.mm.yyyy",
            date_and_time: "dd.mm.yyyy h:mm",
            ..EntryLocale::EN_US
        };
        let t = |s: &str| typed(s, &locale, DateSystem::From1900);
        let number = |n: f64, code: &str| (CellValue::Number(n), code.to_owned());
        assert_eq!(t("1,5"), number(1.5, "General"));
        assert_eq!(t("1.234,5"), number(1234.5, "#,##0.00"));
        assert_eq!(t("5 kr"), number(5., "#,##0 \"kr\""));
        assert_eq!(t("15.1.2024"), number(45306., "dd.mm.yyyy"));
        assert_eq!(t("15.1.2024 12:00"), number(45306.5, "dd.mm.yyyy h:mm"));
        assert_eq!(
            t("13/2050"),
            (CellValue::Text("13/2050".into()), "General".into())
        );
        assert_eq!(t("12/2050"), number(55123., "mmm-yy"));
        assert_eq!(t("kr 5").0, CellValue::Text("kr 5".into()));
    }
}
