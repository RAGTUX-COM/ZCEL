use std::fmt;
use std::sync::Arc;

use crate::entry::EntryLocale;
use crate::format::DateSystem;
use crate::{NumberFormat, Picture};

/// A spreadsheet error value, shown in the cell in place of a result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CellError {
    /// `#DIV/0!`: division by zero.
    Div0,
    /// `#VALUE!`: an operand of the wrong type.
    Value,
    /// `#REF!`: a reference outside the sheet.
    Ref,
    /// `#NAME?`: an unknown function or name.
    Name,
    /// `#NUM!`: a numeric result that is not a finite number.
    Num,
    /// `#N/A`: a value is not available.
    NA,
    /// `#CIRC!`: the formula depends on its own result.
    Circular,
    /// `#SPILL!`: an array result has no room to spill into.
    Spill,
    /// `#CALC!`: an array came out empty, as FILTER with no matches.
    Calc,
    /// `#NULL!`: two ranges that do not intersect.
    Null,
    /// `#GETTING_DATA`: a value still being fetched from a data source.
    GettingData,
    /// `#CONNECT!`: a data source could not be reached.
    Connect,
    /// `#BLOCKED!`: a data type or function the workbook may not use.
    Blocked,
    /// `#UNKNOWN!`: a data type this version does not know.
    Unknown,
    /// `#FIELD!`: a field a linked data type does not have.
    Field,
}

impl CellError {
    pub const ALL: [Self; 15] = [
        Self::Div0,
        Self::Value,
        Self::Ref,
        Self::Name,
        Self::Num,
        Self::NA,
        Self::Circular,
        Self::Spill,
        Self::Calc,
        Self::Null,
        Self::GettingData,
        Self::Connect,
        Self::Blocked,
        Self::Unknown,
        Self::Field,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Div0 => "#DIV/0!",
            Self::Value => "#VALUE!",
            Self::Ref => "#REF!",
            Self::Name => "#NAME?",
            Self::Num => "#NUM!",
            Self::NA => "#N/A",
            Self::Circular => "#CIRC!",
            Self::Spill => "#SPILL!",
            Self::Calc => "#CALC!",
            Self::Null => "#NULL!",
            Self::GettingData => "#GETTING_DATA",
            Self::Connect => "#CONNECT!",
            Self::Blocked => "#BLOCKED!",
            Self::Unknown => "#UNKNOWN!",
            Self::Field => "#FIELD!",
        }
    }

    /// Parses an error literal such as `#N/A`, case-insensitively.
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|e| e.as_str().eq_ignore_ascii_case(s))
    }
}

impl fmt::Display for CellError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The value a cell displays: a constant, or a formula's result.
#[derive(Debug, Clone, PartialEq)]
pub enum CellValue {
    Number(f64),
    Text(String),
    Bool(bool),
    Error(CellError),
    /// A picture in the cell. It counts as filled and as nothing else: it
    /// is no error, though a file says `#VALUE!` for it, and it has no
    /// number and no text to work with.
    Picture(Arc<CellPicture>),
}

/// A picture placed in a cell, which shows it as large as fits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellPicture {
    pub image: Arc<Picture>,
    /// What describes it to somebody who does not see it.
    pub alt: String,
}

impl CellPicture {
    /// What stands for it in the formula bar, in lists and in sorting, as
    /// in Excel: its alternative text, or "Picture" without one.
    pub fn label(&self) -> &str {
        match self.alt.as_str() {
            "" => "Picture",
            alt => alt,
        }
    }
}

impl CellValue {
    /// Interprets non-formula user input the way a spreadsheet would.
    ///
    /// A leading `'` forces text, so `'123` stores the text `123`.
    pub fn parse_input(input: &str) -> Option<Self> {
        Self::parse_input_with_format(input).map(|(value, _)| value)
    }

    /// Like [`CellValue::parse_input`], also returning the number format
    /// implied by how a number was typed: `12%`, `$5`, `1,000`, `2026-11-07`.
    /// Dates become serials in the 1900 date system.
    pub fn parse_input_with_format(input: &str) -> Option<(Self, Option<NumberFormat>)> {
        Self::parse_input_in(input, DateSystem::From1900)
    }

    /// Like [`CellValue::parse_input_with_format`], with typed dates as
    /// serials in `system`.
    pub fn parse_input_in(input: &str, system: DateSystem) -> Option<(Self, Option<NumberFormat>)> {
        crate::entry::read_entry(input, &EntryLocale::EN_US, system)
    }

    /// A finite number, or `#NUM!` for NaN and infinities.
    pub fn number(n: f64) -> Self {
        if n.is_finite() {
            Self::Number(n)
        } else {
            Self::Error(CellError::Num)
        }
    }
}

/// Parses a plain decimal number, rejecting Rust-specific spellings such as
/// `inf`, `NaN` or `1_000` that `f64::from_str` would accept.
pub fn parse_number(s: &str) -> Option<f64> {
    let digits = s.strip_prefix(['+', '-']).unwrap_or(s);
    let ok = digits.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        && digits
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-'));
    if !ok {
        return None;
    }
    s.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .map(truncate_to_15_digits)
}

/// `n` with any digits past the fifteenth significant one dropped, the
/// precision spreadsheets keep for numbers as entered: `123456789012345678`
/// becomes `123456789012345000`.
pub fn truncate_to_15_digits(n: f64) -> f64 {
    if n == 0. || !n.is_finite() {
        return n;
    }
    // The shortest text that reads back as `n`, cut after 15 digits.
    let text = format!("{n:e}");
    let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let (sign, mantissa) = match mantissa.strip_prefix('-') {
        Some(m) => ("-", m),
        None => ("", mantissa),
    };
    let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if frac.len() <= 14 {
        return n;
    }
    format!("{sign}{int}.{}e{exponent}", &frac[..14])
        .parse()
        .unwrap_or(n)
}

/// Whether two numbers are equal to the 15 significant digits a
/// spreadsheet compares, so that `0.1 + 0.2 = 0.3` and `4.35 * 100 = 435`.
pub fn nearly_equal(a: f64, b: f64) -> bool {
    if a == b {
        return true;
    }
    let scale = a.abs().max(b.abs());
    if (a - b).abs() > scale * 1e-14 {
        return false;
    }
    let round = |x: f64| -> f64 { format!("{x:.14e}").parse().unwrap_or(x) };
    round(a) == round(b)
}

/// A number as text with all the digits Excel shows of it: fifteen, as a
/// decimal as far as twenty characters go. It is how a number joins text
/// in a formula, and how zcel writes one to be read again. A cell shows
/// fewer: see [`crate::entry::general_shown`].
pub fn format_general(n: f64) -> String {
    crate::entry::general_text(n)
}

impl From<f64> for CellValue {
    fn from(n: f64) -> Self {
        Self::Number(n)
    }
}

impl fmt::Display for CellValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(n) => f.write_str(&format_general(*n)),
            Self::Text(s) => f.write_str(s),
            Self::Bool(true) => f.write_str("TRUE"),
            Self::Bool(false) => f.write_str("FALSE"),
            Self::Error(e) => e.fmt(f),
            // What Excel gives for the text of such a cell.
            Self::Picture(_) => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_parsing() {
        assert_eq!(CellValue::parse_input("42"), Some(CellValue::Number(42.0)));
        assert_eq!(
            CellValue::parse_input("-1.5e3"),
            Some(CellValue::Number(-1500.0))
        );
        assert_eq!(CellValue::parse_input(".5"), Some(CellValue::Number(0.5)));
        assert_eq!(CellValue::parse_input("true"), Some(CellValue::Bool(true)));
        assert_eq!(
            CellValue::parse_input("#n/a"),
            Some(CellValue::Error(CellError::NA))
        );
        for e in CellError::ALL {
            // Excel has no `#CIRC!`, so one typed is text.
            let want = match e {
                CellError::Circular => CellValue::Text(e.to_string()),
                _ => CellValue::Error(e),
            };
            assert_eq!(CellValue::parse_input(e.as_str()), Some(want));
            assert_eq!(CellError::parse(&e.as_str().to_lowercase()), Some(e));
        }
        assert_eq!(CellError::parse("#NULL"), None);
        assert_eq!(
            CellValue::parse_input("'123"),
            Some(CellValue::Text("123".into()))
        );
        assert_eq!(
            CellValue::parse_input_with_format("5%").map(|(_, f)| f.map(|f| f.code().to_owned())),
            Some(Some("0%".to_owned()))
        );
        assert_eq!(
            CellValue::parse_input("$1,000"),
            Some(CellValue::Number(1000.0))
        );
        for text in ["hello", "inf", "NaN", "1_000", "e5"] {
            assert_eq!(
                CellValue::parse_input(text),
                Some(CellValue::Text(text.into())),
                "{text:?}"
            );
        }
        assert_eq!(CellValue::parse_input(""), None);
        assert_eq!(
            CellValue::parse_input("   "),
            Some(CellValue::Text("   ".into()))
        );
    }

    #[test]
    fn fifteen_significant_digits() {
        assert_eq!(
            parse_number("123456789012345678"),
            Some(123_456_789_012_345_000.)
        );
        assert_eq!(parse_number("1.0000000000000005"), Some(1.));
        assert_eq!(
            parse_number("-0.1234567890123456789"),
            Some(-0.123_456_789_012_345)
        );
        assert_eq!(parse_number("0.1"), Some(0.1));
        assert_eq!(parse_number("1e300"), Some(1e300));
        assert!(nearly_equal(0.1 + 0.2, 0.3));
        assert!(nearly_equal(4.35 * 100., 435.));
        assert!(nearly_equal(1. / 3. * 3., 1.));
        assert!(!nearly_equal(1.000_000_000_000_06, 1.));
        assert!(nearly_equal(1.000_000_000_000_004, 1.));
        assert!(!nearly_equal(1., 1.1));
        assert!(!nearly_equal(0., 1e-20));
    }

    #[test]
    fn general_format() {
        assert_eq!(format_general(3.0), "3");
        assert_eq!(format_general(-0.5), "-0.5");
        assert_eq!(format_general(0.1 + 0.2), "0.3");
        assert_eq!(format_general(1.0 / 3.0), "0.333333333333333");
        assert_eq!(format_general(123456789012.0), "123456789012");
        assert_eq!(format_general(1.5e20), "1.5E+20");
        assert_eq!(format_general(2e-12), "0.000000000002");
    }
}
