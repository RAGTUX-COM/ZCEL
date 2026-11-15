//! Calculated pivot fields: a formula over other fields (`Amount-Units*5`),
//! worked out as Excel does, from the sums of those fields over the
//! records behind a cell rather than record by record, so that
//! `Amount/Units` is the total amount over the total units.

use super::Book;
use super::pivots::{DataField, PivotField};
use crate::formula::{self, Expr};
use crate::{CellError, CellValue, SheetId};

/// A calculated field's formula with each field it names written as a
/// name the parser takes: a quoted name (`'Unit Price'`) becomes
/// `_zcelfield0`, and so on. Returns the formula and the quoted names.
fn unquoted(formula: &str) -> (String, Vec<String>) {
    let mut out = String::new();
    let mut names = Vec::new();
    let mut chars = formula.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if c == '"' {
            in_string = !in_string;
            out.push(c);
            continue;
        }
        if c != '\'' || in_string {
            out.push(c);
            continue;
        }
        let mut name = String::new();
        while let Some(c) = chars.next() {
            if c == '\'' {
                if chars.peek() == Some(&'\'') {
                    chars.next();
                    name.push('\'');
                    continue;
                }
                break;
            }
            name.push(c);
        }
        out.push_str(&format!("_zcelfield{}", names.len()));
        names.push(name);
    }
    (out, names)
}

/// `expr` with each name `field` knows put in as its value.
fn substituted(expr: Expr, field: &dyn Fn(&str) -> Option<Expr>) -> Expr {
    let go = |e: Expr| substituted(e, field);
    match expr {
        Expr::Name(name) => field(&name).unwrap_or(Expr::Error(CellError::Name)),
        Expr::Ref(at) => field(&at.to_string()).unwrap_or(Expr::Ref(at)),
        Expr::Unary(op, e) => Expr::Unary(op, Box::new(go(*e))),
        Expr::Binary(op, a, b) => Expr::Binary(op, Box::new(go(*a)), Box::new(go(*b))),
        Expr::Call(name, args) => Expr::Call(name, args.into_vec().into_iter().map(go).collect()),
        Expr::Apply(f, args) => Expr::Apply(Box::new(go(*f)), args.into_iter().map(go).collect()),
        Expr::Array(rows) => Expr::Array(
            rows.into_iter()
                .map(|row| row.into_iter().map(go).collect())
                .collect(),
        ),
        other => other,
    }
}

/// The fields a calculated field's formula names, as written.
pub fn formula_fields(formula: &str, known: &[&str]) -> Vec<String> {
    let (text, quoted) = unquoted(formula.trim_start_matches('='));
    let mut out: Vec<String> = Vec::new();
    let Ok(expr) = formula::parse(&text) else {
        return out;
    };
    let note = std::cell::RefCell::new(Vec::new());
    substituted(expr, &|name: &str| {
        let real = name
            .strip_prefix("_zcelfield")
            .and_then(|n| n.parse::<usize>().ok())
            .and_then(|n| quoted.get(n).cloned())
            .unwrap_or_else(|| name.to_owned());
        if known.iter().any(|k| k.eq_ignore_ascii_case(&real)) {
            note.borrow_mut().push(real);
        }
        None
    });
    for name in note.into_inner() {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(&name)) {
            out.push(name);
        }
    }
    out
}

impl Book {
    /// Adds a calculated field `name` to pivot table `index`, worked out
    /// by `formula` (with or without its `=`) from the fields it names,
    /// and sums it in the values, as Excel's Insert Calculated Field does
    /// ("Sum of Profit"). Says why not, changing nothing, when the name is
    /// taken or the formula does not read. Returns the field's index; the
    /// table is rearranged, to be refreshed.
    pub fn add_calculated_field(
        &mut self,
        index: usize,
        name: &str,
        formula: &str,
    ) -> Result<usize, String> {
        let pivot = self
            .pivots
            .get(index)
            .ok_or_else(|| "There is no PivotTable here".to_owned())?;
        let name = name.trim();
        if name.is_empty() {
            return Err("Give the calculated field a name".to_owned());
        }
        if pivot
            .fields
            .iter()
            .any(|f| f.name.eq_ignore_ascii_case(name))
        {
            return Err(format!(
                "There is already a field named \u{201c}{name}\u{201d}"
            ));
        }
        let text = formula.trim().trim_start_matches('=').trim();
        if text.is_empty() || formula::parse(&unquoted(text).0).is_err() {
            return Err("The formula can\u{2019}t be read".to_owned());
        }
        let known: Vec<&str> = pivot
            .fields
            .iter()
            .filter(|f| f.database && f.formula.is_none())
            .map(|f| f.name.as_str())
            .collect();
        if formula_fields(text, &known).is_empty() {
            return Err("The formula names none of the PivotTable\u{2019}s fields".to_owned());
        }
        let field = pivot.fields.len();
        let (name, text) = (name.to_owned(), text.to_owned());
        self.arrange_pivot(index, |p| {
            p.fields.push(PivotField {
                name: name.clone(),
                formula: Some(text),
                database: false,
                subtotal: false,
                ..PivotField::default()
            });
            p.data.push(DataField {
                field,
                name: format!("Sum of {name}"),
                ..DataField::default()
            });
        });
        Ok(field)
    }

    /// What a calculated field's `formula` comes to when each field it
    /// names is `value` of that field's name (its sum over the records of
    /// a cell); `None` from `value` is a field the table does not have,
    /// which is `#NAME?`. Evaluated as a formula on `sheet` would be.
    pub(super) fn calculated_value(
        &self,
        sheet: SheetId,
        formula: &str,
        value: &dyn Fn(&str) -> Option<f64>,
    ) -> CellValue {
        let (text, quoted) = unquoted(formula.trim().trim_start_matches('='));
        let Ok(expr) = formula::parse(&text) else {
            return CellValue::Error(CellError::Name);
        };
        let expr = substituted(expr, &|name: &str| {
            let real = name
                .strip_prefix("_zcelfield")
                .and_then(|n| n.parse::<usize>().ok())
                .and_then(|n| quoted.get(n).map(String::as_str))
                .unwrap_or(name);
            value(real).map(Expr::Number)
        });
        formula::evaluate(&expr, self, sheet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_formula_is_worked_out_from_the_fields_it_names() {
        let book = Book::new();
        let sheet = book.first_sheet();
        let sums = |name: &str| match name.to_ascii_lowercase().as_str() {
            "amount" => Some(975.),
            "units" => Some(81.),
            "unit price" => Some(2.),
            _ => None,
        };
        let value = |f: &str| book.calculated_value(sheet, f, &sums);
        assert_eq!(value("=Amount-Units*5"), CellValue::Number(570.));
        assert_eq!(value("= Amount/Units"), CellValue::Number(975. / 81.));
        assert_eq!(value("='Unit Price'*2"), CellValue::Number(4.));
        assert_eq!(value("=IF(Units>50,1,0)"), CellValue::Number(1.));
        assert_eq!(value("=Nope+1"), CellValue::Error(CellError::Name));
        assert_eq!(
            formula_fields(
                "=Amount-'Unit Price'*Units",
                &["Amount", "Units", "Unit Price"]
            ),
            ["Amount", "Unit Price", "Units"]
        );
    }
}
