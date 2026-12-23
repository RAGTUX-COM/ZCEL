//! Error checking: the rules of Excel's Options > Formulas > Error
//! checking rules, which mark a cell with a green corner.
//!
//! Each rule is a question about one cell that changes nothing
//! ([`Book::error_checks_at`]); [`Book::error_check`] gives the first rule
//! that marks a cell, leaving out the rules switched off in the options
//! and those the sheet says to ignore for the cell (the file's
//! `ignoredErrors`, what "Ignore Error" writes).
//!
//! The rules are as Excel 365 applies them, read from `Range.Errors`
//! (`tools/oracle/windows/make-error-checks.ps1`), which is narrower
//! than their names in places:
//!
//! - an inconsistent formula differs from the formulas on both sides of
//!   it (above and below, or left and right), which agree with each
//!   other, all compared as R1C1 text; cells of a table are left out;
//! - a formula omits cells when its one range, written without `$` along
//!   a row or a column of numbers, stops next to another typed number;
//! - an inconsistent calculated column cell holds a typed value where
//!   the table's column has a formula;
//! - a misleading number format is a plain reference to a cell shown as
//!   a date from a cell that is not, or the other way round;
//! - invalid data in a table concerns lists linked to a SharePoint site,
//!   which zcel does not have: nothing is marked.

use super::{Addr, Book, Cell, Content, Grid, cells_of};
use crate::formula::{self, Expr};
use crate::{CellRange, CellRef, CellValue, LineEdit, SheetId};

/// A rule of error checking. The numbers are Excel's `XlErrorChecks`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ErrorCheck {
    /// Cells containing formulas that result in an error.
    EvaluatesToError = 1,
    /// Cells containing years represented as 2 digits.
    TextDate = 2,
    /// Numbers formatted as text or preceded by an apostrophe.
    NumberAsText = 3,
    /// Formulas inconsistent with other formulas in the region.
    InconsistentFormula = 4,
    /// Formulas which omit cells in a region.
    OmitsCells = 5,
    /// Unlocked cells containing formulas.
    UnlockedFormula = 6,
    /// Formulas referring to empty cells.
    EmptyCellReference = 7,
    /// Data entered in a table is invalid.
    TableValidation = 8,
    /// Inconsistent calculated column formula in tables.
    InconsistentColumnFormula = 9,
    /// Misleading number formats.
    MisleadingFormat = 10,
}

impl ErrorCheck {
    /// Every rule, in Excel's order.
    pub const ALL: [Self; 10] = [
        Self::EvaluatesToError,
        Self::TextDate,
        Self::NumberAsText,
        Self::InconsistentFormula,
        Self::OmitsCells,
        Self::UnlockedFormula,
        Self::EmptyCellReference,
        Self::TableValidation,
        Self::InconsistentColumnFormula,
        Self::MisleadingFormat,
    ];

    /// The rule's number in Excel's object model (`XlErrorChecks`).
    pub const fn number(self) -> u8 {
        self as u8
    }

    /// The rule Excel numbers `n`.
    pub fn from_number(n: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.number() == n)
    }

    /// The rule as Options > Formulas lists it.
    pub const fn label(self) -> &'static str {
        match self {
            Self::EvaluatesToError => "Cells containing formulas that result in an error",
            Self::TextDate => "Cells containing years represented as 2 digits",
            Self::NumberAsText => "Numbers formatted as text or preceded by an apostrophe",
            Self::InconsistentFormula => "Formulas inconsistent with other formulas in the region",
            Self::OmitsCells => "Formulas which omit cells in a region",
            Self::UnlockedFormula => "Unlocked cells containing formulas",
            Self::EmptyCellReference => "Formulas referring to empty cells",
            Self::TableValidation => "Data entered in a table is invalid",
            Self::InconsistentColumnFormula => "Inconsistent calculated column formula in tables",
            Self::MisleadingFormat => "Misleading number formats",
        }
    }

    /// The attribute of a file's `<ignoredError>` that ignores the rule;
    /// the misleading format rule has none.
    pub const fn file_attribute(self) -> Option<&'static str> {
        Some(match self {
            Self::EvaluatesToError => "evalError",
            Self::TextDate => "twoDigitTextYear",
            Self::NumberAsText => "numberStoredAsText",
            Self::InconsistentFormula => "formula",
            Self::OmitsCells => "formulaRange",
            Self::UnlockedFormula => "unlockedFormula",
            Self::EmptyCellReference => "emptyCellReference",
            Self::TableValidation => "listDataValidation",
            Self::InconsistentColumnFormula => "calculatedColumn",
            Self::MisleadingFormat => return None,
        })
    }

    /// The rule an `<ignoredError>` attribute names.
    pub fn from_file_attribute(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|c| c.file_attribute() == Some(name))
    }
}

/// Which rules are checked: Excel's error checking options, which belong
/// to the application, not the workbook. As installed, background
/// checking is on and every rule but "Formulas referring to empty cells".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ErrorCheckOptions {
    /// "Enable background error checking": off, no cell is marked.
    pub background: bool,
    rules: u16,
}

impl Default for ErrorCheckOptions {
    fn default() -> Self {
        let mut options = Self {
            background: true,
            rules: 0,
        };
        for check in ErrorCheck::ALL {
            options.set(check, check != ErrorCheck::EmptyCellReference);
        }
        options
    }
}

impl ErrorCheckOptions {
    /// Whether the rule is switched on.
    pub const fn checks(&self, check: ErrorCheck) -> bool {
        self.rules & (1 << check.number()) != 0
    }

    /// Switches a rule on or off.
    pub fn set(&mut self, check: ErrorCheck, on: bool) {
        if on {
            self.rules |= 1 << check.number();
        } else {
            self.rules &= !(1 << check.number());
        }
    }
}

/// Rules a sheet ignores for a range: an `<ignoredError>` of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IgnoredError {
    pub range: CellRange,
    pub checks: Vec<ErrorCheck>,
}

impl Book {
    /// The rules the sheet ignores, range by range.
    pub fn ignored_errors(&self, sheet: SheetId) -> &[IgnoredError] {
        self.grid(sheet)
            .map_or(&[], |g| g.ignored_errors.as_slice())
    }

    /// Replaces the sheet's ignored rules, returning those it had: for
    /// loading a file, and for undoing [`Book::ignore_error`].
    pub fn set_ignored_errors(
        &mut self,
        sheet: SheetId,
        ignored: Vec<IgnoredError>,
    ) -> Vec<IgnoredError> {
        match self.grid_mut(sheet) {
            Some(grid) => std::mem::replace(&mut grid.ignored_errors, ignored),
            None => Vec::new(),
        }
    }

    /// Ignores `check` for the cells of `range`, as "Ignore Error" does.
    /// Returns what the sheet ignored before, to undo by.
    pub fn ignore_error(
        &mut self,
        sheet: SheetId,
        range: CellRange,
        check: ErrorCheck,
    ) -> Vec<IgnoredError> {
        let before = self.ignored_errors(sheet).to_vec();
        if let Some(grid) = self.grid_mut(sheet) {
            grid.ignored_errors.push(IgnoredError {
                range,
                checks: vec![check],
            });
        }
        before
    }

    /// Whether the sheet ignores `check` for the cell.
    pub fn ignores_error(&self, sheet: SheetId, at: CellRef, check: ErrorCheck) -> bool {
        self.ignored_errors(sheet)
            .iter()
            .any(|i| i.range.contains(at) && i.checks.contains(&check))
    }

    /// The rule that marks the cell, if any: the first, in Excel's order,
    /// that is switched on in `options`, applies to the cell and is not
    /// ignored for it by the sheet.
    pub fn error_check(
        &self,
        sheet: SheetId,
        at: CellRef,
        options: &ErrorCheckOptions,
    ) -> Option<ErrorCheck> {
        if !options.background {
            return None;
        }
        ErrorCheck::ALL.into_iter().find(|check| {
            options.checks(*check)
                && !self.ignores_error(sheet, at, *check)
                && self.error_check_applies(sheet, at, *check)
        })
    }

    /// Every rule that applies to the cell, whatever is switched off or
    /// ignored: what Excel's `Range.Errors` answers.
    pub fn error_checks_at(&self, sheet: SheetId, at: CellRef) -> Vec<ErrorCheck> {
        ErrorCheck::ALL
            .into_iter()
            .filter(|check| self.error_check_applies(sheet, at, *check))
            .collect()
    }

    /// Whether one rule applies to the cell.
    pub fn error_check_applies(&self, sheet: SheetId, at: CellRef, check: ErrorCheck) -> bool {
        let addr = Addr { sheet, at };
        let Some(cell) = self.cell(addr) else {
            return false;
        };
        let formula = self.formula_text(addr);
        match check {
            ErrorCheck::EvaluatesToError => {
                formula.is_some() && matches!(cell.value(), CellValue::Error(_))
            }
            ErrorCheck::TextDate => typed_text(cell).is_some_and(is_two_digit_year_date),
            ErrorCheck::NumberAsText => typed_text(cell).is_some_and(|t| self.reads_as_number(t)),
            ErrorCheck::InconsistentFormula => {
                formula.is_some_and(|f| self.is_inconsistent(addr, &f))
            }
            ErrorCheck::OmitsCells => formula.is_some_and(|f| self.omits_cells(addr, &f)),
            ErrorCheck::UnlockedFormula => formula.is_some() && self.style_at(sheet, at).unlocked,
            ErrorCheck::EmptyCellReference => formula.is_some() && self.reads_empty_cells(addr),
            ErrorCheck::TableValidation => false,
            ErrorCheck::InconsistentColumnFormula => {
                formula.is_none() && self.in_calculated_column(addr)
            }
            ErrorCheck::MisleadingFormat => self.format_misleads(addr),
        }
    }

    /// The formula in the cell, with its `=`; one kept from a file
    /// because zcel cannot read it counts.
    fn formula_text(&self, addr: Addr) -> Option<String> {
        let cell = self.cell(addr)?;
        match cell.content {
            Content::Formula(_) | Content::Copy(_) | Content::Kept(_) => self
                .input(addr.sheet, addr.at)
                .filter(|i| i.starts_with('='))
                .map(|i| i.into_owned()),
            _ => None,
        }
    }

    /// Whether typed text would have been a number had it not been text:
    /// `123`, `1,234.5`, `12%`, `$5`, `(7)`, `1e3`, with spaces round it.
    /// Dates, times and TRUE are not numbers here.
    fn reads_as_number(&self, text: &str) -> bool {
        let text = text.trim();
        if text.is_empty() {
            return false;
        }
        // Negative numbers in brackets and mixed fractions, which Excel
        // reads as numbers when typed.
        let text = text
            .strip_prefix('(')
            .and_then(|t| t.strip_suffix(')'))
            .unwrap_or(text);
        if is_mixed_fraction(text) {
            return true;
        }
        match CellValue::parse_input_in(text, self.date_system) {
            Some((CellValue::Number(_), format)) => format.is_none_or(|f| !f.is_date()),
            _ => false,
        }
    }

    /// The cell's formula as R1C1 text, which is the same for formulas
    /// that are copies of one another.
    fn relative_formula(&self, addr: Addr) -> Option<String> {
        self.formula_text(addr)
            .map(|f| formula::to_r1c1(&f, addr.at))
    }

    fn is_inconsistent(&self, addr: Addr, formula: &str) -> bool {
        if self.table_at(addr.sheet, addr.at).is_some() {
            return false;
        }
        let own = formula::to_r1c1(formula, addr.at);
        let differs_from_both = |rows: i64, cols: i64| {
            let side = |sign: i64| {
                let at = neighbour(addr.at, sign * rows, sign * cols)?;
                self.relative_formula(Addr {
                    sheet: addr.sheet,
                    at,
                })
            };
            match (side(-1), side(1)) {
                (Some(before), Some(after)) => before == after && before != own,
                _ => false,
            }
        };
        differs_from_both(1, 0) || differs_from_both(0, 1)
    }

    fn omits_cells(&self, addr: Addr, formula: &str) -> bool {
        self.omitting_range(addr, formula).is_some()
    }

    /// Whether a number was typed into the cell.
    pub(super) fn is_typed_number(&self, sheet: SheetId, at: CellRef) -> bool {
        matches!(
            self.cell(Addr { sheet, at }),
            Some(Cell {
                content: Content::Value(CellValue::Number(_)),
                ..
            })
        )
    }

    /// The one range of the formula that leaves out numbers typed beside
    /// it, and the step along it, by rows and columns.
    pub(super) fn omitting_range(
        &self,
        addr: Addr,
        formula: &str,
    ) -> Option<(CellRange, (i64, i64))> {
        let expr = self.cell(addr).and_then(Cell::formula).map(|f| f.expr())?;
        let mut ranges = Vec::new();
        collect_ranges(&expr, &mut ranges);
        let [range] = ranges.as_slice() else {
            return None;
        };
        let range = *range;
        // Written without `$`: an absolute range is meant as it stands.
        if !formula.contains(&range.to_string()) {
            return None;
        }
        let (rows, cols) = (range.rows(), range.cols());
        let step = match (rows, cols) {
            (1, 1) => return None,
            (_, 1) => (1, 0),
            (1, _) => (0, 1),
            _ => return None,
        };
        let typed_number = |at: CellRef| self.is_typed_number(addr.sheet, at);
        let before = neighbour(range.start, -step.0, -step.1);
        let after = neighbour(range.end, step.0, step.1);
        // The two cells beside it first: they settle most formulas, and
        // the range can be long.
        ([before, after]
            .into_iter()
            .flatten()
            .any(|at| at != addr.at && typed_number(at))
            && cells_of(&range).all(typed_number))
        .then_some((range, step))
    }

    /// The cell a formula that is one reference reads, when one of the
    /// two is formatted as a date and the other is not.
    pub(super) fn misleading_source(&self, addr: Addr) -> Option<(SheetId, CellRef)> {
        let expr = self.cell(addr).and_then(Cell::formula).map(|f| f.expr())?;
        let (sheet, at) = match &*expr {
            Expr::Ref(at) => (addr.sheet, *at),
            Expr::SheetRef(sheet, range) if range.start == range.end => (*sheet, range.start),
            _ => return None,
        };
        let is_date = |sheet, at| self.format_at(sheet, at).is_some_and(|f| f.is_date());
        (is_date(addr.sheet, addr.at) != is_date(sheet, at)).then_some((sheet, at))
    }

    fn reads_empty_cells(&self, addr: Addr) -> bool {
        self.direct_precedents(addr.sheet, addr.at)
            .into_iter()
            .any(|(sheet, range)| {
                let Some(used) = self.used_range(sheet) else {
                    return true;
                };
                // Cells outside what the sheet uses are empty.
                if !(used.contains(range.start) && used.contains(range.end)) {
                    return true;
                }
                cells_of(&range).any(|at| self.get(sheet, at).is_none())
            })
    }

    fn in_calculated_column(&self, addr: Addr) -> bool {
        let Some(table) = self.table_at(addr.sheet, addr.at) else {
            return false;
        };
        let in_data = table.data_range().is_some_and(|d| d.contains(addr.at));
        let column = (addr.at.col - table.range.start.col) as usize;
        in_data
            && table
                .columns
                .get(column)
                .is_some_and(|c| c.calculated_formula.is_some())
    }

    fn format_misleads(&self, addr: Addr) -> bool {
        self.misleading_source(addr).is_some()
    }
}

/// The cell `(rows, cols)` away, when it is on the sheet.
pub(super) fn neighbour(at: CellRef, rows: i64, cols: i64) -> Option<CellRef> {
    let row = u32::try_from(i64::from(at.row) + rows).ok()?;
    let col = u32::try_from(i64::from(at.col) + cols).ok()?;
    (row < crate::MAX_ROWS && col < crate::MAX_COLS).then(|| CellRef::new(row, col))
}

/// The text typed into a cell, without the apostrophe that made it text;
/// `None` for anything else, a formula giving text included.
fn typed_text(cell: &Cell) -> Option<&str> {
    match &cell.content {
        Content::Value(CellValue::Text(text)) => Some(text.as_str()),
        _ => None,
    }
}

/// The ranges a formula names, of more than one cell or not.
fn collect_ranges(expr: &Expr, out: &mut Vec<CellRange>) {
    match expr {
        Expr::Range(r) => out.push(*r),
        Expr::Unary(_, e) => collect_ranges(e, out),
        Expr::Binary(_, l, r) | Expr::Intersect(l, r) | Expr::RangeOf(l, r) => {
            collect_ranges(l, out);
            collect_ranges(r, out);
        }
        Expr::Call(_, args) | Expr::Union(args) => {
            args.iter().for_each(|a| collect_ranges(a, out));
        }
        Expr::Apply(callee, args) => {
            collect_ranges(callee, out);
            args.iter().for_each(|a| collect_ranges(a, out));
        }
        _ => {}
    }
}

/// `1 1/2`: a whole number, a space and a fraction.
fn is_mixed_fraction(text: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    text.split_once(' ')
        .and_then(|(whole, fraction)| Some((whole, fraction.trim().split_once('/')?)))
        .is_some_and(|(whole, (n, d))| {
            digits(whole.trim_start_matches('-')) && digits(n) && digits(d)
        })
}

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// The month a name or its first three letters stand for.
fn month_named(word: &str) -> bool {
    let word = word.to_ascii_lowercase();
    word.len() >= 3
        && MONTHS
            .iter()
            .any(|m| *m == word || (word.len() == 3 && m.starts_with(&word)))
}

fn number_up_to(word: &str, max: u32) -> bool {
    !word.is_empty()
        && word.len() <= 2
        && word.bytes().all(|b| b.is_ascii_digit())
        && word.parse::<u32>().is_ok_and(|n| (1..=max).contains(&n))
}

fn two_digits(word: &str) -> bool {
    word.len() == 2 && word.bytes().all(|b| b.is_ascii_digit())
}

/// Whether text is a whole date written with a 2-digit year: `1/1/25`,
/// `12-31-99`, `1-Jan-25`, `5 Jan 25` or `January 5, 25`. A date with a
/// time, a month and year alone, and a date Excel would not read (in the
/// order month, day, year) are not.
fn is_two_digit_year_date(text: &str) -> bool {
    let text = text.trim();
    for separator in ['/', '-', ' '] {
        let parts: Vec<&str> = text.split(separator).collect();
        if let [a, b, c] = parts.as_slice() {
            let numbers = separator != ' ' && number_up_to(a, 12) && number_up_to(b, 31);
            let named = number_up_to(a, 31) && month_named(b);
            if (numbers || named) && two_digits(c) {
                return true;
            }
        }
    }
    // `January 5, 25`.
    if let Some((month_day, year)) = text.split_once(',')
        && let Some((month, day)) = month_day.trim().split_once(' ')
    {
        return month_named(month) && number_up_to(day.trim(), 31) && two_digits(year.trim());
    }
    false
}

/// Moves the sheet's ignored ranges with inserted and deleted lines.
pub(super) fn shift_lines(grid: &mut Grid, edit: &LineEdit) {
    grid.ignored_errors.retain_mut(|ignored| {
        edit.map_range(ignored.range)
            .map(|range| ignored.range = range)
            .is_some()
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Axis;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    #[test]
    fn dates_with_two_digit_years() {
        for text in [
            "1/1/25",
            "12-31-99",
            "1-Jan-25",
            "5 Jan 25",
            "January 5, 25",
            " 1/2/03 ",
        ] {
            assert!(is_two_digit_year_date(text), "{text}");
        }
        for text in [
            "1/1/2025",
            "Jan-25",
            "25-01-01",
            "1/2",
            "13/1/25",
            "1/1/25 10:30",
            "10:30",
            "1.1.25",
            "Jan 5, 2025",
            "abc",
            "",
        ] {
            assert!(!is_two_digit_year_date(text), "{text}");
        }
    }

    #[test]
    fn options_and_ignored_ranges_decide_what_marks_a_cell() {
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_input(s, at("A1"), "=1/0").unwrap();
        book.set_input(s, at("A2"), "=B5+1").unwrap();
        book.set_input(s, at("A3"), "'12").unwrap();
        let mut options = ErrorCheckOptions::default();
        assert_eq!(
            book.error_check(s, at("A1"), &options),
            Some(ErrorCheck::EvaluatesToError)
        );
        assert_eq!(book.error_check(s, at("A2"), &options), None);
        assert_eq!(
            book.error_checks_at(s, at("A2")),
            [ErrorCheck::EmptyCellReference]
        );
        options.set(ErrorCheck::EmptyCellReference, true);
        assert_eq!(
            book.error_check(s, at("A2"), &options),
            Some(ErrorCheck::EmptyCellReference)
        );
        options.set(ErrorCheck::EvaluatesToError, false);
        assert_eq!(book.error_check(s, at("A1"), &options), None);
        assert_eq!(
            book.error_check(s, at("A3"), &options),
            Some(ErrorCheck::NumberAsText)
        );
        // Ignore Error, undone, and following an inserted row.
        let before = book.ignore_error(s, CellRange::single(at("A3")), ErrorCheck::NumberAsText);
        assert_eq!(book.error_check(s, at("A3"), &options), None);
        assert_eq!(
            book.error_checks_at(s, at("A3")),
            [ErrorCheck::NumberAsText]
        );
        let undo = book
            .edit_lines(s, LineEdit::insert(Axis::Rows, 0, 1))
            .unwrap();
        assert_eq!(book.ignored_errors(s)[0].range, CellRange::single(at("A4")));
        assert_eq!(book.error_check(s, at("A4"), &options), None);
        book.undo_lines(undo);
        assert_eq!(book.ignored_errors(s)[0].range, CellRange::single(at("A3")));
        book.set_ignored_errors(s, before);
        assert_eq!(
            book.error_check(s, at("A3"), &options),
            Some(ErrorCheck::NumberAsText)
        );
        options.background = false;
        assert_eq!(book.error_check(s, at("A3"), &options), None);
        assert_eq!(
            ErrorCheck::from_file_attribute("formulaRange"),
            Some(ErrorCheck::OmitsCells)
        );
        assert_eq!(
            ErrorCheck::from_number(9),
            Some(ErrorCheck::InconsistentColumnFormula)
        );
    }
}
