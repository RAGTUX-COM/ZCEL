//! Calculated pivot items: an item of a field worked out from its other
//! items (`Orchard` as `Apples+Pears`), as Excel works them out.
//!
//! Excel works an item out cell by cell at the finest the table goes, one
//! item of every row and column field: there each item its formula names
//! is that item's summary (0 where it has no records, hidden or not), so
//! `Figs*2` shows 0 where there are no figs and `Figs+10` shows 10. Every
//! total over a field with such items is then the value field's function
//! over those finest cells (summed for a sum or a count, the largest for
//! a maximum, multiplied for a product), the calculated items' among them,
//! which is why an error in one runs into its totals, and why Excel will
//! not average with calculated items. A field with them off the rows and
//! columns leaves them out.

use super::Book;
use super::pivots::{Aggregate, PivotTable};
use crate::formula::{self, Expr};
use crate::{CellError, CellValue, SheetId};

/// An item of a field worked out by a formula of its other items, as
/// Excel writes it (`Product[Apples]+Product[Pears]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalculatedItem {
    pub name: String,
    pub formula: String,
}

/// An item a formula names: the field it names it of, if it says
/// (`Product[Apples]`), and the item.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ItemRef {
    field: Option<String>,
    item: String,
}

/// Whether `name` can go into a formula unquoted.
fn plain(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
}

/// `name` as a formula names a field or an item: as it is, or quoted.
fn quoted(name: &str) -> String {
    if plain(name) {
        name.to_owned()
    } else {
        format!("'{}'", name.replace('\'', "''"))
    }
}

/// A quoted name's text from just after its opening quote, and the rest.
fn take_quoted(rest: &str) -> (String, &str) {
    let mut name = String::new();
    let mut chars = rest.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if c == '\'' {
            if chars.peek().is_some_and(|(_, c)| *c == '\'') {
                chars.next();
                name.push('\'');
                continue;
            }
            return (name, &rest[at + 1..]);
        }
        name.push(c);
    }
    (name, "")
}

/// One piece of an item formula as written.
enum Piece {
    /// Text the formula parser reads as it is.
    Text(String),
    /// An item it names: `Apples`, `'Big Apples'`, `Product[Apples]`.
    Item(ItemRef),
    /// A name that may be an item (`Apples`) or a cell (`Q1`), unquoted.
    Bare(String),
}

/// An item formula cut into the items it names and the rest.
fn pieces(formula: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut rest = formula;
    let flush = |text: &mut String, out: &mut Vec<Piece>| {
        if !text.is_empty() {
            out.push(Piece::Text(std::mem::take(text)));
        }
    };
    // What a name followed by `[...]` names: the field and its item.
    let bracketed = |field: String, rest: &str| -> Option<(ItemRef, usize)> {
        let inner = rest.strip_prefix('[')?;
        let (item, used) = if let Some(q) = inner.strip_prefix('\'') {
            let (item, after) = take_quoted(q);
            let after = after.strip_prefix(']')?;
            (item, rest.len() - after.len())
        } else {
            let end = inner.find(']')?;
            (inner[..end].trim().to_owned(), 1 + end + 1)
        };
        Some((
            ItemRef {
                field: Some(field),
                item,
            },
            used,
        ))
    };
    while let Some(c) = rest.chars().next() {
        if c == '"' {
            // A string, its `""` doubled quotes and all.
            let mut at = 1;
            let bytes = rest.as_bytes();
            while at < bytes.len() {
                if bytes[at] == b'"' {
                    if bytes.get(at + 1) == Some(&b'"') {
                        at += 2;
                        continue;
                    }
                    break;
                }
                at += 1;
            }
            let end = (at + 1).min(rest.len());
            text.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        if c == '\'' {
            let (name, after) = take_quoted(&rest[1..]);
            flush(&mut text, &mut out);
            if let Some((item, used)) = bracketed(name.clone(), after) {
                out.push(Piece::Item(item));
                rest = &after[used..];
            } else {
                out.push(Piece::Item(ItemRef {
                    field: None,
                    item: name,
                }));
                rest = after;
            }
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let end = rest
                .char_indices()
                .find(|(_, c)| !(c.is_alphanumeric() || *c == '_' || *c == '.'))
                .map_or(rest.len(), |(at, _)| at);
            let name = &rest[..end];
            let after = &rest[end..];
            if let Some((item, used)) = bracketed(name.to_owned(), after) {
                flush(&mut text, &mut out);
                out.push(Piece::Item(item));
                rest = &after[used..];
                continue;
            }
            // A function's name stays text.
            if after.trim_start().starts_with('(') {
                text.push_str(name);
            } else {
                flush(&mut text, &mut out);
                out.push(Piece::Bare(name.to_owned()));
            }
            rest = after;
            continue;
        }
        if c.is_ascii_digit() {
            // A number, its exponent and all (`1E5` is not `E5`).
            let end = rest
                .char_indices()
                .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '.'))
                .map_or(rest.len(), |(at, _)| at);
            text.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        text.push(c);
        rest = &rest[c.len_utf8()..];
    }
    flush(&mut text, &mut out);
    out
}

/// The item of `items` named `name`, case aside.
fn find<'a>(items: &'a [String], name: &str) -> Option<&'a str> {
    items
        .iter()
        .find(|i| i.eq_ignore_ascii_case(name))
        .map(String::as_str)
}

/// The formula as Excel writes an item's: each item named with its field
/// (`=Apples+Pears` is `Product[Apples]+Product[Pears]`), without `=`.
/// `items` are field `field`'s, which bare names are looked up among.
pub fn written_formula(formula: &str, field: &str, items: &[String]) -> String {
    let text = formula.trim().trim_start_matches('=').trim();
    let mut out = String::new();
    for piece in pieces(text) {
        match piece {
            Piece::Text(t) => out.push_str(&t),
            Piece::Bare(name) => match find(items, &name) {
                Some(item) => out.push_str(&format!("{}[{}]", quoted(field), quoted(item))),
                None => out.push_str(&name),
            },
            Piece::Item(ItemRef { field: of, item }) => {
                let of = of.as_deref().unwrap_or(field);
                let item = if of.eq_ignore_ascii_case(field) {
                    find(items, &item).unwrap_or(&item).to_owned()
                } else {
                    item
                };
                out.push_str(&format!("{}[{}]", quoted(of), quoted(&item)));
            }
        }
    }
    out
}

/// The items of field `field` (of `fields`, by name) that an item formula
/// names, each once, in the order it names them, as `(field, item)`.
fn named_items(formula: &str, field: &str, items: &[String]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for piece in pieces(formula.trim().trim_start_matches('=')) {
        let named = match piece {
            Piece::Text(_) => continue,
            Piece::Bare(name) => match find(items, &name) {
                Some(item) => (field.to_owned(), item.to_owned()),
                None => continue,
            },
            Piece::Item(ItemRef { field: of, item }) => {
                let of = of.unwrap_or_else(|| field.to_owned());
                let item = if of.eq_ignore_ascii_case(field) {
                    find(items, &item).map_or(item, str::to_owned)
                } else {
                    item
                };
                (of, item)
            }
        };
        if !out.contains(&named) {
            out.push(named);
        }
    }
    out
}

/// An item formula with each item it names put as a name the parser
/// takes (`_zcelitem0`, ...), and those items as `(field, item)`.
fn placed(formula: &str, field: &str, items: &[String]) -> (String, Vec<(String, String)>) {
    let mut text = String::new();
    let mut refs: Vec<(String, String)> = Vec::new();
    let mut place = |of: String, item: String, text: &mut String| {
        text.push_str(&format!("_zcelitem{}", refs.len()));
        refs.push((of, item));
    };
    for piece in pieces(formula.trim().trim_start_matches('=')) {
        match piece {
            Piece::Text(t) => text.push_str(&t),
            Piece::Bare(name) => match find(items, &name) {
                Some(item) => place(field.to_owned(), item.to_owned(), &mut text),
                None => text.push_str(&name),
            },
            Piece::Item(ItemRef { field: of, item }) => {
                place(of.unwrap_or_else(|| field.to_owned()), item, &mut text);
            }
        }
    }
    (text, refs)
}

/// What an item formula comes to when each item it names is `value` of
/// that field and item (`None` for an item there is not, `#NAME?`).
fn item_formula_value(
    book: &Book,
    sheet: SheetId,
    formula: &str,
    field: &str,
    items: &[String],
    value: &dyn Fn(&str, &str) -> Option<CellValue>,
) -> CellValue {
    let (text, refs) = placed(formula, field, items);
    let Ok(expr) = formula::parse(&text) else {
        return CellValue::Error(CellError::Name);
    };
    let as_expr = |v: CellValue| match v {
        CellValue::Number(n) => Expr::Number(n),
        CellValue::Text(t) => Expr::Text(t),
        CellValue::Bool(b) => Expr::Bool(b),
        CellValue::Error(e) => Expr::Error(e),
        CellValue::Picture(_) => Expr::Error(CellError::Value),
    };
    let expr = put_in(expr, &|name: &str| {
        let k: usize = name.strip_prefix("_zcelitem")?.parse().ok()?;
        let (of, item) = refs.get(k)?;
        Some(value(of, item).map_or(Expr::Error(CellError::Name), as_expr))
    });
    formula::evaluate(&expr, book, sheet)
}

/// `expr` with each name `with` knows put in as what it gives; other
/// names are `#NAME?`.
fn put_in(expr: Expr, with: &dyn Fn(&str) -> Option<Expr>) -> Expr {
    let go = |e: Expr| put_in(e, with);
    match expr {
        Expr::Name(name) => with(&name).unwrap_or(Expr::Error(CellError::Name)),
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

/// The value fields' summaries of several cells put together, as a total
/// over a field with calculated items is: added up for a sum or a count,
/// the largest or least, multiplied for a product. An error among them
/// is the total. `None` when none has a value.
pub(super) fn combined(function: Aggregate, values: &[CellValue]) -> Option<CellValue> {
    if let Some(error) = values.iter().find(|v| matches!(v, CellValue::Error(_))) {
        return Some(error.clone());
    }
    let numbers = values.iter().filter_map(|v| match v {
        CellValue::Number(n) => Some(*n),
        _ => None,
    });
    if values.is_empty() {
        return None;
    }
    Some(CellValue::Number(match function {
        Aggregate::Max => numbers.fold(f64::NEG_INFINITY, f64::max),
        Aggregate::Min => numbers.fold(f64::INFINITY, f64::min),
        Aggregate::Product => numbers.product(),
        _ => numbers.sum(),
    }))
}

/// Whether Excel works out `function` with calculated items: not an
/// average or a deviation, which cannot be put together from the cells'.
pub(super) const fn takes_calculated_items(function: Aggregate) -> bool {
    !matches!(
        function,
        Aggregate::Average
            | Aggregate::StdDev
            | Aggregate::StdDevP
            | Aggregate::Var
            | Aggregate::VarP
    )
}

/// The summary of a value field (the last argument) over the records of
/// the row items and column items given.
pub(super) type RecordsOf<'a> = dyn Fn(&[String], &[String], usize) -> Option<CellValue> + 'a;

/// The finest cells of a table with calculated items on its rows or
/// columns: one item of every row field (`r`) and column field (`c`).
pub(super) struct Finest<'a> {
    pub book: &'a Book,
    pub sheet: SheetId,
    pub pivot: &'a PivotTable,
    /// Each field's items, calculated ones among them.
    pub items: &'a [Vec<String>],
    /// The summary of value field `data` over the records behind a cell,
    /// hidden items' too; `None` where it has none.
    pub records: &'a RecordsOf<'a>,
}

impl Finest<'_> {
    /// The calculated item of field `field` named `item`, if it is one.
    fn calculated(&self, field: usize, item: &str) -> Option<&CalculatedItem> {
        self.pivot.fields[field]
            .calculated_items
            .iter()
            .find(|c| c.name == item)
    }

    /// What the cell of items `r` down the rows and `c` across shows of
    /// value field `data`: the records' summary, or, for a calculated
    /// item, its formula over the cells of the items it names. Items
    /// several calls deep are taken to name each other round, `#REF!`.
    pub fn value(
        &self,
        r: &[String],
        c: &[String],
        data: usize,
        depth: usize,
    ) -> Option<CellValue> {
        let pivot = self.pivot;
        let at = pivot
            .rows
            .iter()
            .zip(r)
            .map(|(f, i)| (*f, i, true))
            .chain(pivot.cols.iter().zip(c).map(|(f, i)| (*f, i, false)))
            .enumerate()
            .find_map(|(k, (f, item, row))| self.calculated(f, item).map(|calc| (k, f, row, calc)));
        let Some((k, field, on_rows, calc)) = at else {
            return (self.records)(r, c, data);
        };
        if depth > 32 {
            return Some(CellValue::Error(CellError::Ref));
        }
        let name = &pivot.fields[field].name;
        let value = |of: &str, item: &str| -> Option<CellValue> {
            // An item of this field, or of another on the rows or columns.
            let (f, r_at) = if of.eq_ignore_ascii_case(name) {
                (
                    field,
                    Some((on_rows, if on_rows { k } else { k - r.len() })),
                )
            } else {
                let f = pivot
                    .fields
                    .iter()
                    .position(|p| p.name.eq_ignore_ascii_case(of))?;
                let place = pivot
                    .rows
                    .iter()
                    .position(|x| *x == f)
                    .map(|p| (true, p))
                    .or_else(|| pivot.cols.iter().position(|x| *x == f).map(|p| (false, p)));
                (f, place)
            };
            let item = find(&self.items[f], item)?.to_owned();
            let (on_rows, place) = r_at?;
            let (mut r, mut c) = (r.to_vec(), c.to_vec());
            if on_rows {
                r[place] = item;
            } else {
                c[place] = item;
            }
            Some(
                self.value(&r, &c, data, depth + 1)
                    .unwrap_or(CellValue::Number(0.)),
            )
        };
        Some(item_formula_value(
            self.book,
            self.sheet,
            &calc.formula,
            name,
            &self.items[field],
            &value,
        ))
    }
}

impl Book {
    /// The items of field `field` of pivot table `index` a calculated item
    /// can name: those it lists, then those of the data it lacks, its
    /// calculated ones among them.
    pub fn pivot_field_items(&self, index: usize, field: usize) -> Vec<String> {
        let Some(f) = self.pivots.get(index).and_then(|p| p.fields.get(field)) else {
            return Vec::new();
        };
        let mut items = f.items.clone();
        let data = self
            .pivot_field_values(index, field)
            .into_iter()
            .map(|v| super::pivots::item_text(Some(&v)));
        let calculated = f.calculated_items.iter().map(|c| c.name.clone());
        for item in f.cache_items.iter().cloned().chain(data).chain(calculated) {
            if !items.contains(&item) {
                items.push(item);
            }
        }
        items
    }

    /// Adds to field `field` of pivot table `index` an item `name` worked
    /// out by `formula` (with or without its `=`) from the field's other
    /// items, as Excel's Insert Calculated Item does: `=Apples+Pears`,
    /// written as Excel writes it (`Product[Apples]+Product[Pears]`).
    /// Says why not, changing nothing, where Excel would refuse too: the
    /// name taken, the formula unread, a grouped field, a value field
    /// averaged. The table is rearranged, to be refreshed.
    pub fn add_calculated_item(
        &mut self,
        index: usize,
        field: usize,
        name: &str,
        formula: &str,
    ) -> Result<(), String> {
        let (name, text) = self.checked_item(index, field, name, formula, None)?;
        // After the field's other items, those of the data among them.
        let listed = self.pivot_field_items(index, field);
        self.arrange_pivot(index, |p| {
            let f = &mut p.fields[field];
            if f.items.is_empty() {
                f.items = listed;
            }
            f.items.push(name.clone());
            f.calculated_items.push(CalculatedItem {
                name,
                formula: text,
            });
        });
        Ok(())
    }

    /// Gives calculated item `name` of field `field` the formula
    /// `formula`, as Excel's Modify does.
    pub fn change_calculated_item(
        &mut self,
        index: usize,
        field: usize,
        name: &str,
        formula: &str,
    ) -> Result<(), String> {
        let (name, text) = self.checked_item(index, field, name, formula, Some(name))?;
        self.arrange_pivot(index, |p| {
            if let Some(c) = p.fields[field]
                .calculated_items
                .iter_mut()
                .find(|c| c.name == name)
            {
                c.formula = text;
            }
        });
        Ok(())
    }

    /// Takes calculated item `name` away from field `field`, and from the
    /// table, as Excel's Delete does. The cache keeps listing it, so that
    /// the file's records and other tables still name their items by the
    /// same places.
    pub fn remove_calculated_item(
        &mut self,
        index: usize,
        field: usize,
        name: &str,
    ) -> Result<(), String> {
        let known = self
            .pivots
            .get(index)
            .and_then(|p| p.fields.get(field))
            .is_some_and(|f| f.calculated_items.iter().any(|c| c.name == name));
        if !known {
            return Err(format!(
                "There is no calculated item \u{201c}{name}\u{201d}"
            ));
        }
        self.arrange_pivot(index, |p| {
            let f = &mut p.fields[field];
            f.calculated_items.retain(|c| c.name != name);
            f.items.retain(|i| i != name);
            f.hidden.retain(|i| i != name);
            f.item_names.retain(|(i, _)| i != name);
        });
        Ok(())
    }

    /// The name and formula (as Excel writes it) a calculated item of
    /// field `field` would have, or why it can't: `changing` the item of
    /// that name rather than adding one.
    fn checked_item(
        &self,
        index: usize,
        field: usize,
        name: &str,
        formula: &str,
        changing: Option<&str>,
    ) -> Result<(String, String), String> {
        let pivot = self
            .pivots
            .get(index)
            .ok_or_else(|| "There is no PivotTable here".to_owned())?;
        let f = pivot
            .fields
            .get(field)
            .ok_or_else(|| "There is no such field".to_owned())?;
        if f.group.is_some()
            || pivot
                .fields
                .iter()
                .any(|g| g.group.as_ref().is_some_and(|g| g.base == field))
        {
            return Err("Calculated items can\u{2019}t be added to a grouped field".to_owned());
        }
        if f.formula.is_some() || !f.database {
            return Err("Calculated items can\u{2019}t be added to a calculated field".to_owned());
        }
        if pivot
            .data
            .iter()
            .any(|d| !takes_calculated_items(d.function))
        {
            return Err(
                "Calculated items can\u{2019}t be used with averages, standard deviations or variances"
                    .to_owned(),
            );
        }
        let name = name.trim();
        if name.is_empty() {
            return Err("Give the calculated item a name".to_owned());
        }
        let taken = self
            .pivot_field_items(index, field)
            .iter()
            .any(|i| i.eq_ignore_ascii_case(name));
        if changing.is_none() && taken {
            return Err(format!(
                "There is already an item named \u{201c}{name}\u{201d}"
            ));
        }
        if changing.is_some() && !f.calculated_items.iter().any(|c| c.name == name) {
            return Err(format!(
                "There is no calculated item \u{201c}{name}\u{201d}"
            ));
        }
        let text = formula.trim().trim_start_matches('=').trim();
        let items = self.pivot_field_items(index, field);
        let written = written_formula(text, &f.name, &items);
        // Each item named in place, the formula must read.
        if text.is_empty() || formula::parse(&placed(&written, &f.name, &items).0).is_err() {
            return Err("The formula can\u{2019}t be read".to_owned());
        }
        // A name left as it was is no item (an item formula reads no cells).
        for piece in pieces(&written) {
            if let Piece::Bare(other) = piece
                && !["TRUE", "FALSE"].contains(&other.to_ascii_uppercase().as_str())
            {
                return Err(format!(
                    "\u{201c}{other}\u{201d} is not an item of \u{201c}{}\u{201d}",
                    f.name
                ));
            }
        }
        for (of, item) in named_items(&written, &f.name, &items) {
            if !of.eq_ignore_ascii_case(&f.name) {
                return Err(format!(
                    "The formula can name only items of \u{201c}{}\u{201d}",
                    f.name
                ));
            }
            if find(&items, &item).is_none() || item.eq_ignore_ascii_case(name) {
                return Err(format!(
                    "\u{201c}{item}\u{201d} is not an item of \u{201c}{}\u{201d}",
                    f.name
                ));
            }
        }
        Ok((name.to_owned(), written))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Vec<String> {
        ["Apples", "Pears", "Big Figs", "Q1"]
            .map(str::to_owned)
            .to_vec()
    }

    #[test]
    fn an_item_formula_is_written_with_each_item_named_by_its_field() {
        let items = items();
        let w = |f: &str| written_formula(f, "Product", &items);
        assert_eq!(w("=Apples+Pears"), "Product[Apples]+Product[Pears]");
        assert_eq!(
            w("= apples*2 - 'Big Figs'/2"),
            "Product[Apples]*2 - Product['Big Figs']/2"
        );
        assert_eq!(w("=Product[Pears]-80"), "Product[Pears]-80");
        assert_eq!(
            w("=Q1*1E5+SUM(Apples,1)"),
            "Product[Q1]*1E5+SUM(Product[Apples],1)"
        );
        assert_eq!(
            w("=IF(Apples>0,\"Apples\",0)"),
            "IF(Product[Apples]>0,\"Apples\",0)"
        );
        assert_eq!(
            written_formula("=North*2", "Sales Region", &["North".to_owned()]),
            "'Sales Region'[North]*2"
        );
        assert_eq!(
            named_items(
                "Product[Apples]/(Product['Big Figs']-Apples)",
                "Product",
                &items
            ),
            [
                ("Product".to_owned(), "Apples".to_owned()),
                ("Product".to_owned(), "Big Figs".to_owned())
            ]
        );
    }

    #[test]
    fn an_item_formula_is_worked_out_from_the_items_it_names() {
        let book = Book::new();
        let sheet = book.first_sheet();
        let items = items();
        let sums = |_: &str, item: &str| match item {
            "Apples" => Some(CellValue::Number(540.)),
            "Pears" => Some(CellValue::Number(80.)),
            "Big Figs" => Some(CellValue::Number(95.)),
            "Q1" => Some(CellValue::Number(3.)),
            _ => None,
        };
        let value = |f: &str| item_formula_value(&book, sheet, f, "Product", &items, &sums);
        assert_eq!(
            value("Product[Apples]+Product[Pears]"),
            CellValue::Number(620.)
        );
        assert_eq!(value("=Apples*2-'Big Figs'/2"), CellValue::Number(1032.5));
        assert_eq!(value("Q1*2"), CellValue::Number(6.));
        assert_eq!(
            value("Product[Apples]/(Product[Pears]-80)"),
            CellValue::Error(CellError::Div0)
        );
        assert_eq!(value("Product[Kiwis]+1"), CellValue::Error(CellError::Name));
        assert_eq!(
            combined(
                Aggregate::Product,
                &[CellValue::Number(2.), CellValue::Number(3.)]
            ),
            Some(CellValue::Number(6.))
        );
        assert_eq!(
            combined(
                Aggregate::Max,
                &[CellValue::Number(2.), CellValue::Number(3.)]
            ),
            Some(CellValue::Number(3.))
        );
        assert_eq!(combined(Aggregate::Sum, &[]), None);
    }
}
