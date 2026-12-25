//! Calculated pivot fields: a formula over other fields (`Amount-Units*5`),
//! worked out as Excel does, from the sums of those fields over the
//! records behind a cell rather than record by record, so that
//! `Amount/Units` is the total amount over the total units.

use super::Book;
use super::pivots::{DataField, PivotField, PivotTable};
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

/// `formula` with each of the fields `gone` it names, quoted or not, as
/// `#NAME?`, which is how Excel keeps a formula whose field went.
pub(super) fn without_fields(formula: &str, gone: &[&str]) -> String {
    let is_gone = |name: &str| gone.iter().any(|g| g.eq_ignore_ascii_case(name));
    let in_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.');
    let mut out = String::new();
    let mut rest = formula;
    while let Some(c) = rest.chars().next() {
        let end = match c {
            // Text, or a quoted name: up to the quote that ends it, one
            // written twice being part of it.
            '"' | '\'' => {
                let mut end = 1;
                loop {
                    match rest[end..].find(c) {
                        Some(at) if rest[end + at + 1..].starts_with(c) => end += at + 2,
                        Some(at) => break end + at + 1,
                        None => break rest.len(),
                    }
                }
            }
            c if in_name(c) => rest.find(|c| !in_name(c)).unwrap_or(rest.len()),
            c => c.len_utf8(),
        };
        let (word, after) = rest.split_at(end);
        let name = match c {
            '\'' => Some(word.trim_matches('\'').replace("''", "'")),
            c if in_name(c) && !after.starts_with('(') => Some(word.to_owned()),
            _ => None,
        };
        out.push_str(match name {
            Some(name) if is_gone(&name) => "#NAME?",
            _ => word,
        });
        rest = after;
    }
    out
}

/// The fields of `pivot` a calculated field's formula can name: the
/// data's, and the other calculated fields (`but` aside).
fn nameable(pivot: &PivotTable, but: Option<usize>) -> Vec<&str> {
    pivot
        .fields
        .iter()
        .enumerate()
        .filter(|(i, f)| Some(*i) != but && (f.database || f.formula.is_some()))
        .map(|(_, f)| f.name.as_str())
        .collect()
}

/// The data's fields a calculated field's formula comes to, through the
/// other calculated fields it names too.
pub(super) fn data_fields_named(pivot: &PivotTable, formula: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut todo = vec![formula.to_owned()];
    let mut seen: Vec<String> = Vec::new();
    while let Some(formula) = todo.pop() {
        for name in formula_fields(&formula, &nameable(pivot, None)) {
            let Some(field) = pivot
                .fields
                .iter()
                .find(|f| f.name.eq_ignore_ascii_case(&name))
            else {
                continue;
            };
            match &field.formula {
                Some(inner) if !seen.contains(&field.name) => {
                    seen.push(field.name.clone());
                    todo.push(inner.clone());
                }
                Some(_) => {}
                None if !out.iter().any(|o| o.eq_ignore_ascii_case(&name)) => out.push(name),
                None => {}
            }
        }
    }
    out
}

impl Book {
    /// Adds a calculated field `name` to pivot table `index`, worked out
    /// by `formula` (with or without its `=`) from the fields it names,
    /// other calculated fields among them, and sums it in the values, as
    /// Excel's Insert Calculated Field does ("Sum of Profit"). Says why
    /// not, changing nothing, when the name is taken or the formula does
    /// not read. Returns the field's index; the table is rearranged, to be
    /// refreshed.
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
        let text = checked_formula(pivot, formula, None)?;
        let field = pivot.fields.len();
        let name = name.to_owned();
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

    /// Gives calculated field `field` of pivot table `index` the formula
    /// `formula`, as Excel's Modify does.
    pub fn change_calculated_field(
        &mut self,
        index: usize,
        field: usize,
        formula: &str,
    ) -> Result<(), String> {
        let pivot = self
            .pivots
            .get(index)
            .ok_or_else(|| "There is no PivotTable here".to_owned())?;
        if pivot.fields.get(field).is_none_or(|f| f.formula.is_none()) {
            return Err("The field is not a calculated field".to_owned());
        }
        let text = checked_formula(pivot, formula, Some(field))?;
        self.arrange_pivot(index, |p| p.fields[field].formula = Some(text));
        Ok(())
    }

    /// Takes calculated field `field` away from pivot table `index`, its
    /// value fields with it, as Excel's Delete does; later fields move
    /// down into its place.
    pub fn remove_calculated_field(&mut self, index: usize, field: usize) -> Result<(), String> {
        let pivot = self
            .pivots
            .get(index)
            .ok_or_else(|| "There is no PivotTable here".to_owned())?;
        if pivot.fields.get(field).is_none_or(|f| f.formula.is_none()) {
            return Err("The field is not a calculated field".to_owned());
        }
        let mut pivot = pivot.clone();
        pivot.data.retain(|d| d.field != field);
        let moved = |f: usize| if f > field { f - 1 } else { f };
        for f in pivot.rows.iter_mut().chain(pivot.cols.iter_mut()) {
            *f = moved(*f);
        }
        for (f, _) in &mut pivot.filters {
            *f = moved(*f);
        }
        for d in &mut pivot.data {
            d.field = moved(d.field);
            d.base_field = moved(d.base_field);
        }
        for f in &mut pivot.fields {
            if let Some(g) = &mut f.group {
                g.base = moved(g.base);
            }
        }
        pivot.fields.remove(field);
        self.arrange_pivot(index, |p| *p = pivot);
        Ok(())
    }

    /// What a calculated field's `formula` comes to when each field it
    /// names is `value` of that field's name (its sum over the records of
    /// a cell); `None` from `value` is a field the table does not have,
    /// which is `#NAME?`. Evaluated as a formula on `sheet` would be.
    pub(super) fn calculated_value(
        &self,
        sheet: SheetId,
        formula: &str,
        value: &dyn Fn(&str) -> Option<CellValue>,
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
            value(real).map(|v| match v {
                CellValue::Number(n) => Expr::Number(n),
                CellValue::Text(t) => Expr::Text(t),
                CellValue::Bool(b) => Expr::Bool(b),
                CellValue::Error(e) => Expr::Error(e),
                CellValue::Picture(_) => Expr::Error(CellError::Value),
            })
        });
        formula::evaluate(&expr, self, sheet)
    }

    /// What calculated field `formula` of `pivot` comes to over a cell
    /// whose records sum to `sums` for each field of the data, another
    /// calculated field it names being worked out from the same sums, as
    /// Excel does. Fields naming each other round are `#REF!`.
    pub(super) fn calculated_field_value(
        &self,
        sheet: SheetId,
        pivot: &PivotTable,
        formula: &str,
        sums: &dyn Fn(&str) -> Option<f64>,
        depth: usize,
    ) -> CellValue {
        if depth > 32 {
            return CellValue::Error(CellError::Ref);
        }
        let value = |name: &str| -> Option<CellValue> {
            let field = pivot
                .fields
                .iter()
                .find(|f| f.name.eq_ignore_ascii_case(name));
            match field.and_then(|f| f.formula.as_deref()) {
                Some(inner) => {
                    Some(self.calculated_field_value(sheet, pivot, inner, sums, depth + 1))
                }
                None => sums(name).map(CellValue::Number),
            }
        };
        self.calculated_value(sheet, formula, &value)
    }
}

/// A calculated field's formula as it is kept (without its `=`), or why
/// it can't be: it does not read, or names none of the table's fields.
/// `field` is the calculated field being changed, which it can't name.
fn checked_formula(
    pivot: &PivotTable,
    formula: &str,
    field: Option<usize>,
) -> Result<String, String> {
    let text = formula.trim().trim_start_matches('=').trim();
    if text.is_empty() || formula::parse(&unquoted(text).0).is_err() {
        return Err("The formula can\u{2019}t be read".to_owned());
    }
    if formula_fields(text, &nameable(pivot, field)).is_empty() {
        return Err("The formula names none of the PivotTable\u{2019}s fields".to_owned());
    }
    if let Some(f) = field
        && formula_fields(text, &[pivot.fields[f].name.as_str()]).len() == 1
    {
        return Err("A calculated field can\u{2019}t name itself".to_owned());
    }
    Ok(text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_gone_leave_their_names_in_a_formula() {
        let gone = ["Units", "Unit Price", "It's"];
        for (formula, left) in [
            ("Amount/Units", "Amount/#NAME?"),
            ("'Unit Price'*2+units('Units')", "#NAME?*2+units(#NAME?)"),
            (
                "IF(Amount>1,\"Units\",'It''s')",
                "IF(Amount>1,\"Units\",#NAME?)",
            ),
            ("SubUnits+Units2", "SubUnits+Units2"),
        ] {
            assert_eq!(without_fields(formula, &gone), left);
        }
    }

    #[test]
    fn a_formula_is_worked_out_from_the_fields_it_names() {
        let book = Book::new();
        let sheet = book.first_sheet();
        let sums = |name: &str| match name.to_ascii_lowercase().as_str() {
            "amount" => Some(CellValue::Number(975.)),
            "units" => Some(CellValue::Number(81.)),
            "unit price" => Some(CellValue::Number(2.)),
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
