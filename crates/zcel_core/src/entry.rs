//! Reading what is typed into a cell, and writing a number as text.
//!
//! Excel decides what an entry is from its text alone: a number, with
//! the format its spelling implies; a date or a time; a logical value or
//! an error; a formula; or text. The same reading, with its own
//! differences, serves a field of a CSV file, VALUE and its relatives,
//! and text met where arithmetic wants a number. This module holds that
//! reading, against a description of the place's conventions
//! ([`EntryLocale`]), and the other direction, a number written as text
//! by the General format (`general`).

use crate::CellError;
use crate::format::DateSystem;
use crate::formula::{Expr, is_function};

mod edit;
mod general;
mod locale;
mod read;

pub use edit::edit_number;
pub use general::{
    general_edit, general_fitting, general_in, general_in_width, general_shown, general_text,
};
pub use locale::{DateOrder, EntryLocale};
pub use read::{Kind, Place, Reading, read_entry, read_number};

/// The number `text` stands for where a formula meets it in `place`, a
/// date as a serial in `system`. `None` when it is text there.
pub(crate) fn number_from_text(text: &str, place: Place, system: DateSystem) -> Option<f64> {
    let reading = read_number(text, place, &EntryLocale::EN_US)?;
    match reading.kind {
        // A date before the first one of the system is none.
        Kind::Date => Some(system.from_1900(reading.number)).filter(|serial| *serial >= 0.),
        Kind::Amount | Kind::Time => Some(reading.number),
    }
}

/// The formula, with its `=`, an entry that starts with `+`, `-` or `@`
/// asks for: `+A1` is `=+A1`, and `@SUM(A1:A3)` `=SUM(A1:A3)`, as the
/// spreadsheet before Excel wrote a function. `None` for an entry that
/// starts otherwise or reads as a number. It is for what a user types:
/// data that happens to start so, from a file or another program, is
/// better left as text. The formula may not be one that parses, or one
/// [`is_meant`]; then the entry is text.
pub(crate) fn signed_formula(input: &str) -> Option<String> {
    let function = input.strip_prefix('@');
    if function.is_some_and(|f| !calls_function(f))
        || !input.starts_with(['+', '-', '@'])
        || read_number(input, Place::Cell, &EntryLocale::EN_US).is_some()
    {
        return None;
    }
    Some(format!("={}", function.unwrap_or(input)))
}

/// Whether `src` begins with the call of a function there is. Only that
/// makes a formula after an `@`: Excel refuses `@ann`, and `@bob5`, which
/// would be a cell, and in zcel both stay text.
fn calls_function(src: &str) -> bool {
    src.split_once('(')
        .is_some_and(|(name, _)| is_function(&name.to_ascii_uppercase()))
}

/// Whether a formula made of a signed entry can have been meant as one:
/// not `-5 USD` or `+(1,234)`, which parse as references joined and
/// would be errors, not `@TRUE`, and not `-#SPILL!`, since Excel takes
/// only its older error values inside a formula that is typed. Nor words
/// of which one is a function's name without its brackets, or `R` or `C`,
/// as in `- milk and eggs`: Excel refuses that.
pub(crate) fn is_meant(expr: &Expr) -> bool {
    let constant = |e: &Expr| matches!(e, Expr::Number(_) | Expr::Text(_) | Expr::Bool(_));
    match expr {
        Expr::Bool(_) => false,
        Expr::Error(e) => {
            use CellError::*;
            matches!(e, Null | Div0 | Value | Ref | Name | Num | NA | GettingData)
        }
        Expr::Intersect(a, b) => [a, b]
            .into_iter()
            .all(|e| !constant(e) && !is_word(e) && is_meant(e)),
        Expr::Union(parts) => !parts.iter().any(constant),
        Expr::Unary(_, e) => constant(e) || is_meant(e),
        Expr::Binary(_, a, b) => (constant(a) || is_meant(a)) && (constant(b) || is_meant(b)),
        _ => true,
    }
}

/// Whether a name can be none, being a function's or, in the other style
/// of references, a row's or a column's.
fn is_word(expr: &Expr) -> bool {
    matches!(expr, Expr::Name(n) if {
        let n = n.to_ascii_uppercase();
        is_function(&n) || matches!(n.as_str(), "R" | "C")
    })
}

/// The year an entry without one is in.
fn this_year() -> i64 {
    #[cfg(test)]
    if let Some(year) = YEAR.with(std::cell::Cell::get) {
        return year;
    }
    crate::format::local_now().year
}

#[cfg(test)]
thread_local! {
    /// The year the tests stand in, when they have set one.
    static YEAR: std::cell::Cell<Option<i64>> = const { std::cell::Cell::new(None) };
}

/// Puts the clock entries are read by in `year`, for this thread's tests.
#[cfg(test)]
pub(crate) fn set_year(year: Option<i64>) {
    YEAR.with(|y| y.set(year));
}

#[cfg(test)]
mod tests;
