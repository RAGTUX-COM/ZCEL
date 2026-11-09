//! Data validation settings: what a cell may hold, the message shown when
//! it is selected, and the alert shown when an entry breaks the rule. The
//! rules themselves live on sheets (see [`crate::Book::set_validation`]).

use std::fmt;

use crate::formula::{self, Expr};
use crate::{CellValue, NumberFormat};

/// What a rule allows, as Excel's "Allow" list names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ValidationKind {
    /// Anything; the rule only carries an input message.
    #[default]
    Any,
    WholeNumber,
    Decimal,
    /// One of a list of values: a typed list, or the cells of a range.
    List,
    Date,
    Time,
    TextLength,
    /// Whatever makes a formula true.
    Custom,
}

impl ValidationKind {
    pub const ALL: [Self; 8] = [
        Self::Any,
        Self::WholeNumber,
        Self::Decimal,
        Self::List,
        Self::Date,
        Self::Time,
        Self::TextLength,
        Self::Custom,
    ];

    /// Whether the rule compares the entry with bounds using an operator.
    pub const fn uses_operator(self) -> bool {
        matches!(
            self,
            Self::WholeNumber | Self::Decimal | Self::Date | Self::Time | Self::TextLength
        )
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Any => "Any value",
            Self::WholeNumber => "Whole number",
            Self::Decimal => "Decimal",
            Self::List => "List",
            Self::Date => "Date",
            Self::Time => "Time",
            Self::TextLength => "Text length",
            Self::Custom => "Custom",
        }
    }
}

/// How an entry is compared with a rule's bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ValidationOp {
    #[default]
    Between,
    NotBetween,
    Equal,
    NotEqual,
    Greater,
    Less,
    GreaterOrEqual,
    LessOrEqual,
}

impl ValidationOp {
    pub const ALL: [Self; 8] = [
        Self::Between,
        Self::NotBetween,
        Self::Equal,
        Self::NotEqual,
        Self::Greater,
        Self::Less,
        Self::GreaterOrEqual,
        Self::LessOrEqual,
    ];

    /// Whether the operator takes two bounds rather than one.
    pub const fn is_range(self) -> bool {
        matches!(self, Self::Between | Self::NotBetween)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Between => "between",
            Self::NotBetween => "not between",
            Self::Equal => "equal to",
            Self::NotEqual => "not equal to",
            Self::Greater => "greater than",
            Self::Less => "less than",
            Self::GreaterOrEqual => "greater than or equal to",
            Self::LessOrEqual => "less than or equal to",
        }
    }

    fn holds(self, v: f64, a: f64, b: f64) -> bool {
        match self {
            Self::Between => a <= v && v <= b,
            Self::NotBetween => !(a <= v && v <= b),
            Self::Equal => v == a,
            Self::NotEqual => v != a,
            Self::Greater => v > a,
            Self::Less => v < a,
            Self::GreaterOrEqual => v >= a,
            Self::LessOrEqual => v <= a,
        }
    }
}

/// What an alert lets the user do about an entry that breaks a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ErrorStyle {
    /// Retry or Cancel: the entry is never kept.
    #[default]
    Stop,
    /// Keep it (Yes), edit it again (No), or Cancel.
    Warning,
    /// Keep it (OK) or Cancel.
    Information,
}

impl ErrorStyle {
    pub const ALL: [Self; 3] = [Self::Stop, Self::Warning, Self::Information];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Stop => "Stop",
            Self::Warning => "Warning",
            Self::Information => "Information",
        }
    }
}

/// The settings of one validation rule. Formulas are written as for the
/// rule's anchor cell (see [`crate::ValidationRule::anchor`]), without
/// their `=`; relative references in them move for the other cells.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DataValidation {
    pub kind: ValidationKind,
    pub op: ValidationOp,
    /// The bound, the only bound, the list source or the custom formula.
    pub formula1: String,
    /// The upper bound of `between` and `not between`.
    pub formula2: String,
    /// Blank entries are allowed.
    pub ignore_blank: bool,
    /// List rules show a dropdown of their values on the cell.
    pub in_cell_dropdown: bool,
    pub show_input: bool,
    pub input_title: String,
    pub input_message: String,
    pub show_error: bool,
    pub error_style: ErrorStyle,
    pub error_title: String,
    pub error_message: String,
}

impl DataValidation {
    /// A rule of `kind` with Excel's defaults: blanks allowed, a dropdown
    /// for lists, and a Stop alert.
    pub fn new(kind: ValidationKind) -> Self {
        Self {
            kind,
            ignore_blank: true,
            in_cell_dropdown: true,
            show_input: true,
            show_error: true,
            ..Self::default()
        }
    }

    /// A list rule offering `items`, written into the rule.
    pub fn list(items: &[&str]) -> Self {
        Self {
            formula1: list_literal(&items.join(",")),
            ..Self::new(ValidationKind::List)
        }
    }

    /// Whether the rule has formulas, and so restricts what is entered.
    pub fn restricts(&self) -> bool {
        self.kind != ValidationKind::Any
    }

    /// The formulas the rule uses, for checking and moving references.
    pub(crate) fn formulas(&self) -> impl Iterator<Item = &String> {
        let second = self.kind.uses_operator() && self.op.is_range();
        let first = self.restricts();
        [(first, &self.formula1), (second, &self.formula2)]
            .into_iter()
            .filter(|(used, _)| *used)
            .map(|(_, f)| f)
    }

    pub(crate) fn formulas_mut(&mut self) -> [&mut String; 2] {
        [&mut self.formula1, &mut self.formula2]
    }
}

/// A typed list, as a formula: a string of the comma-separated values.
fn list_literal(items: &str) -> String {
    format!("\"{}\"", items.replace('"', "\"\""))
}

/// Why a rule's settings could not be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    /// A bound, source or formula was left empty.
    Missing(&'static str),
    /// A bound is not a number, date or time of the kind the rule needs.
    NotANumber(&'static str),
    /// A formula does not parse.
    Formula(String),
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(what) => write!(f, "Enter a {what}"),
            Self::NotANumber(what) => write!(f, "The {what} must be a number, date or time"),
            Self::Formula(e) => write!(f, "The formula is not valid: {e}"),
        }
    }
}

impl std::error::Error for ValidationError {}

/// The formula a rule stores for what was typed in a dialog field: `=` and
/// a formula, a typed list for list rules, a number (dates and times as
/// their serial numbers) for the others, or for custom rules a formula
/// with or without its `=`. `what` names the field in errors.
pub fn formula_from_entry(
    kind: ValidationKind,
    text: &str,
    what: &'static str,
    system: crate::DateSystem,
) -> Result<String, ValidationError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(ValidationError::Missing(what));
    }
    if let Some(src) = text.strip_prefix('=') {
        return Ok(src.trim().to_owned());
    }
    match kind {
        ValidationKind::List => Ok(list_literal(text)),
        ValidationKind::Custom | ValidationKind::Any => Ok(text.to_owned()),
        _ => match CellValue::parse_input_in(text, system) {
            Some((CellValue::Number(n), _)) => Ok(n.to_string()),
            _ => Err(ValidationError::NotANumber(what)),
        },
    }
}

/// What a dialog field shows for a stored formula, the reverse of
/// [`formula_from_entry`]: a typed list's values, numbers as typed (dates
/// and times in the rule's kind), and other formulas with their `=`.
pub fn entry_from_formula(
    kind: ValidationKind,
    formula: &str,
    system: crate::DateSystem,
) -> String {
    if formula.is_empty() {
        return String::new();
    }
    match (kind, formula::parse(formula)) {
        (ValidationKind::List, Ok(Expr::Text(items))) => items,
        (ValidationKind::Date, Ok(Expr::Number(n))) => {
            NumberFormat::new("yyyy-mm-dd").format_in(n, system)
        }
        (ValidationKind::Time, Ok(Expr::Number(n))) => NumberFormat::new("h:mm:ss").format(n),
        (ValidationKind::Custom, _) => format!("={formula}"),
        (_, Ok(Expr::Number(n))) => crate::format_general(n),
        _ => format!("={formula}"),
    }
}

/// Whether `value` passes a rule whose bounds evaluated to `bounds`, for
/// the kinds that compare with bounds. `None` bounds (errors) fail.
pub(crate) fn within(
    kind: ValidationKind,
    op: ValidationOp,
    value: &CellValue,
    bounds: (Option<f64>, Option<f64>),
) -> bool {
    let measured = match (kind, value) {
        (ValidationKind::TextLength, CellValue::Error(_)) => return false,
        (ValidationKind::TextLength, v) => v.to_string().chars().count() as f64,
        (ValidationKind::WholeNumber, CellValue::Number(n)) if n.fract() == 0. => *n,
        (
            ValidationKind::Decimal | ValidationKind::Date | ValidationKind::Time,
            CellValue::Number(n),
        ) => *n,
        _ => return false,
    };
    let Some(a) = bounds.0 else {
        return false;
    };
    let b = if op.is_range() {
        match bounds.1 {
            Some(b) => b,
            None => return false,
        }
    } else {
        a
    };
    op.holds(measured, a, b)
}

/// Whether `value` is the list item `item` (a displayed value): numbers
/// (including dates) compare as numbers, everything else as text ignoring
/// case.
pub(crate) fn is_item(value: &CellValue, item: &str) -> bool {
    match (value, CellValue::parse_input(item)) {
        (CellValue::Number(a), Some(CellValue::Number(b))) => {
            (a - b).abs() <= 1e-9 * a.abs().max(1.)
        }
        (v, _) => v.to_string().to_lowercase() == item.trim().to_lowercase(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_become_formulas_and_back() {
        use ValidationKind as K;
        let f = |kind, text| formula_from_entry(kind, text, "value", crate::DateSystem::From1900);
        assert_eq!(f(K::WholeNumber, " 10 ").unwrap(), "10");
        assert_eq!(f(K::Decimal, "=A1*2").unwrap(), "A1*2");
        assert_eq!(f(K::Date, "2026-01-01").unwrap(), "46023");
        assert_eq!(f(K::Time, "12:00").unwrap(), "0.5");
        assert_eq!(f(K::List, "Yes,No").unwrap(), "\"Yes,No\"");
        assert_eq!(f(K::List, "say \"hi\"").unwrap(), "\"say \"\"hi\"\"\"");
        assert_eq!(f(K::List, "=$A$1:$A$3").unwrap(), "$A$1:$A$3");
        assert_eq!(f(K::Custom, "A1>0").unwrap(), "A1>0");
        assert_eq!(
            f(K::WholeNumber, ""),
            Err(ValidationError::Missing("value"))
        );
        assert_eq!(
            f(K::WholeNumber, "ten"),
            Err(ValidationError::NotANumber("value"))
        );

        assert_eq!(
            entry_from_formula(K::Date, "46023", crate::DateSystem::From1900),
            "2026-01-01"
        );
        assert_eq!(
            entry_from_formula(K::Time, "0.5", crate::DateSystem::From1900),
            "12:00:00"
        );
        assert_eq!(
            entry_from_formula(K::WholeNumber, "10", crate::DateSystem::From1900),
            "10"
        );
        assert_eq!(
            entry_from_formula(K::WholeNumber, "B1", crate::DateSystem::From1900),
            "=B1"
        );
        assert_eq!(
            entry_from_formula(K::List, "\"Yes,No\"", crate::DateSystem::From1900),
            "Yes,No"
        );
        assert_eq!(
            entry_from_formula(K::List, "Choices", crate::DateSystem::From1900),
            "=Choices"
        );
        assert_eq!(
            entry_from_formula(K::Custom, "A1>0", crate::DateSystem::From1900),
            "=A1>0"
        );
    }

    #[test]
    fn values_against_bounds() {
        use ValidationKind as K;
        use ValidationOp as O;
        let n = CellValue::Number;
        let both = (Some(1.), Some(10.));
        assert!(within(K::WholeNumber, O::Between, &n(10.), both));
        assert!(!within(K::WholeNumber, O::Between, &n(2.5), both));
        assert!(within(K::Decimal, O::Between, &n(2.5), both));
        assert!(!within(K::Decimal, O::NotBetween, &n(2.5), both));
        assert!(!within(
            K::Decimal,
            O::Between,
            &CellValue::Text("5".into()),
            both
        ));
        assert!(within(K::Decimal, O::Greater, &n(2.), (Some(1.), None)));
        assert!(!within(K::Decimal, O::Less, &n(2.), (Some(1.), None)));
        assert!(!within(K::Decimal, O::Equal, &n(2.), (None, None)));
        let text = CellValue::Text("hello".into());
        assert!(within(
            K::TextLength,
            O::LessOrEqual,
            &text,
            (Some(5.), None)
        ));
        assert!(within(
            K::TextLength,
            O::Equal,
            &n(12345.),
            (Some(5.), None)
        ));
    }

    #[test]
    fn list_items_match_by_value() {
        assert!(is_item(&CellValue::Text("yes".into()), "Yes"));
        assert!(is_item(&CellValue::Number(2.), "2"));
        assert!(is_item(&CellValue::Number(46333.), "2026-11-07"));
        assert!(!is_item(&CellValue::Text("maybe".into()), "Yes"));
    }
}
