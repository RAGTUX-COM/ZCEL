//! What Function Arguments says beside its boxes: each argument's value,
//! the call's, and the whole formula's, worked out without entering it.

use super::Book;
use crate::formula::{self, Evaluation, Expr};
use crate::{CellError, CellRange, CellRef, CellValue, SheetId};

/// How many rows and columns of a reference are looked at for its value:
/// more than fit the line it is shown on.
const SHOWN: u32 = 64;
/// How long a value is written at most.
const MAX_CHARS: usize = 255;
/// General's digits in a cell of the standard width, with the decimal
/// point and without the sign.
const GENERAL_CHARS: usize = 11;

/// An argument, or a formula, as the dialog judges it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgumentValue {
    /// Nothing is written.
    Empty,
    /// What it comes to.
    Value(String),
    /// It changes with every calculation, so no value is given.
    Volatile,
    /// It comes to an error.
    Error(CellError),
    /// It is not a formula.
    Invalid,
}

impl Book {
    /// The value of `src`, an argument of a formula in the cell `at`, as
    /// Excel writes it beside the argument's box: text in quotes, the
    /// cells of a reference as an array, numbers as General shows them.
    pub fn argument_value(&self, sheet: SheetId, at: CellRef, src: &str) -> ArgumentValue {
        if src.trim().is_empty() {
            return ArgumentValue::Empty;
        }
        match self.evaluate_text(sheet, at, src) {
            None => ArgumentValue::Invalid,
            Some(e) if e.volatile => ArgumentValue::Volatile,
            Some(Evaluation {
                value: CellValue::Error(error),
                spill: None,
                ..
            }) => ArgumentValue::Error(error),
            Some(e) => ArgumentValue::Value(written(&e)),
        }
    }

    /// What the cell `at` would show with the formula `src` in it.
    pub fn formula_result(&self, sheet: SheetId, at: CellRef, src: &str) -> ArgumentValue {
        match self.evaluate_text(sheet, at, src) {
            None => ArgumentValue::Invalid,
            Some(e) if e.volatile => ArgumentValue::Volatile,
            Some(e) => ArgumentValue::Value(match &e.value {
                CellValue::Number(n) => match self.format_at(sheet, at) {
                    Some(f) if !f.is_general() => f.format_in(*n, self.date_system),
                    _ => short_general(*n),
                },
                CellValue::Error(error) => return ArgumentValue::Error(*error),
                other => other.to_string(),
            }),
        }
    }

    /// The text an argument that takes text or any value is taken for:
    /// words that are no formula, or a single name nobody has defined,
    /// are put in quotes. `None` leaves it as it is.
    pub fn argument_quoted(&self, sheet: SheetId, src: &str) -> Option<String> {
        let text = src.trim();
        if text.is_empty() || text.contains('"') {
            return None;
        }
        let words = match formula::parse_with(text, &|name| self.worksheet_by_name(name)) {
            Ok(expr) => self.unknown_names(sheet, &expr),
            // A formula half written is not words.
            Err(_) => text
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '.' | '_' | '\'' | '!' | '?')),
        };
        words.then(|| format!("\"{text}\""))
    }

    /// Whether `expr` is a name nobody has defined, or several with only
    /// spaces between them, which read as an intersection.
    fn unknown_names(&self, sheet: SheetId, expr: &Expr) -> bool {
        match expr {
            Expr::Name(name) => {
                self.name_expr(sheet, name).is_none() && self.table_named(name).is_none()
            }
            Expr::Intersect(a, b) => self.unknown_names(sheet, a) || self.unknown_names(sheet, b),
            _ => false,
        }
    }

    fn evaluate_text(&self, sheet: SheetId, at: CellRef, src: &str) -> Option<Evaluation> {
        let mut expr = formula::parse_with(src, &|name| self.worksheet_by_name(name)).ok()?;
        // A whole column would be a million values to write a few of.
        match &mut expr {
            Expr::Range(r) | Expr::SheetRef(_, r) => {
                *r = CellRange::new(
                    r.start,
                    CellRef::new(
                        r.end.row.min(r.start.row.saturating_add(SHOWN)),
                        r.end.col.min(r.start.col.saturating_add(SHOWN)),
                    ),
                );
            }
            _ => {}
        }
        Some(formula::evaluate_cell(&expr, self, sheet, at))
    }
}

fn written(e: &Evaluation) -> String {
    let one = |v: &CellValue| match v {
        CellValue::Number(n) => short_general(*n),
        CellValue::Text(t) => format!("\"{t}\""),
        other => other.to_string(),
    };
    let Some(spill) = &e.spill else {
        return one(&e.value);
    };
    let mut out = String::from("{");
    for (i, value) in spill.values.iter().enumerate() {
        if i > 0 {
            out.push(if i % spill.cols.max(1) as usize == 0 {
                ';'
            } else {
                ','
            });
        }
        out.push_str(&one(value));
        if out.chars().count() > MAX_CHARS {
            return out.chars().take(MAX_CHARS).chain(['…']).collect();
        }
    }
    out.push('}');
    out
}

/// A number as General shows it in a cell of the standard width: no more
/// than eleven characters, `0.041666667` for a twenty-fourth.
fn short_general(n: f64) -> String {
    let full = crate::format_general(n);
    let digits = full.trim_start_matches('-');
    if digits.len() <= GENERAL_CHARS {
        return full;
    }
    let whole = digits.split('.').next().unwrap_or_default().len();
    if !digits.contains('E') && whole <= GENERAL_CHARS && n.abs() >= 1e-4 {
        let places = GENERAL_CHARS.saturating_sub(whole + 1);
        let text = format!("{n:.places$}");
        return if text.contains('.') {
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            text
        };
    }
    let sci = format!("{n:.5e}");
    let Some((mantissa, exponent)) = sci.split_once('e') else {
        return full;
    };
    let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{mantissa}E{sign}{:02}", exponent.abs())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sheet Excel's dialog was read over.
    fn book() -> (Book, SheetId) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, input) in [
            ("B1", "1"),
            ("B2", "2.5"),
            ("B3", "pear"),
            ("B4", "TRUE"),
            ("B5", "=1/0"),
            ("C1", "x"),
            ("C2", "0.5"),
        ] {
            book.set_input(sheet, cell.parse().unwrap(), input).unwrap();
        }
        (book, sheet)
    }

    #[test]
    fn arguments_are_valued_as_excel_writes_them() {
        let (book, sheet) = book();
        let at: CellRef = "F9".parse().unwrap();
        for (src, want) in [
            ("B1:B3", "{1;2.5;\"pear\"}"),
            ("B1>0", "TRUE"),
            ("\"yes\"", "\"yes\""),
            ("B1:C5", "{1,\"x\";2.5,0.5;\"pear\",0;TRUE,0;#DIV/0!,0}"),
            ("C2/12", "0.041666667"),
            ("B3", "\"pear\""),
            ("{1,2,3;4,5,6}", "{1,2,3;4,5,6}"),
            ("PMT(C2/12,10,1000)", "-124.3160019"),
            ("1000", "1000"),
        ] {
            assert_eq!(
                book.argument_value(sheet, at, src),
                ArgumentValue::Value(want.into()),
                "{src}"
            );
        }
        let of = |src| book.argument_value(sheet, at, src);
        assert_eq!(of(" "), ArgumentValue::Empty);
        assert_eq!(of("NOW()"), ArgumentValue::Volatile);
        assert_eq!(of("foo"), ArgumentValue::Error(CellError::Name));
        assert_eq!(of("1+"), ArgumentValue::Invalid);
    }

    #[test]
    fn words_are_quoted_and_formulas_are_not() {
        let (mut book, sheet) = book();
        book.define_name("rate", None, "Sheet1!$B$1").unwrap();
        for (src, want) in [
            ("north", Some("\"north\"")),
            ("north east", Some("\"north east\"")),
            ("rate", None),
            ("B1", None),
            ("1+", None),
            ("\"a\"", None),
            ("TRUE", None),
            ("", None),
        ] {
            assert_eq!(book.argument_quoted(sheet, src).as_deref(), want, "{src}");
        }
    }
}
