//! What the Name Manager says of the names besides their definitions:
//! their values, the tables among them, and which of them its Filter
//! leaves. How a value is written was read from Excel's own list.

use zcel_core::formula::{self, Expr};
use zcel_core::{CellRange, CellRef, CellValue, SheetId};

use super::names::absolute;
use super::{GridState, NameInfo};

/// The value of a name that is worked out from others, as Excel lists it.
const WORKED_OUT: &str = "{...}";
/// The longest value listed; the rest of a large range is left out.
const MOST: usize = 255;

/// A name as the Name Manager lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedName {
    pub info: NameInfo,
    /// What its cells show, or its constant.
    pub value: String,
    /// Its value is an error.
    pub error: bool,
    /// It is a table's name: it can be changed, and what it refers to not.
    pub table: bool,
}

/// What the Filter of the Name Manager leaves in the list. Each part is
/// off with `None`; those that are on all have to fit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NameFilter {
    /// Names of one worksheet, or those of the workbook.
    pub worksheet: Option<bool>,
    /// Names whose value is an error, or the others.
    pub errors: Option<bool>,
    /// Tables, or the names somebody defined.
    pub tables: Option<bool>,
}

impl NameFilter {
    pub fn leaves(self, name: &ListedName) -> bool {
        let fits = |wanted: Option<bool>, is: bool| wanted.is_none_or(|w| w == is);
        fits(self.worksheet, name.info.scope.is_some())
            && fits(self.errors, name.error)
            && fits(self.tables, name.table)
    }
}

/// Whether `expr` is written out in full: no cell, name or array in it.
fn is_constant(expr: &Expr) -> bool {
    match expr {
        Expr::Number(_) | Expr::Text(_) | Expr::Bool(_) | Expr::Error(_) | Expr::Empty => true,
        Expr::Unary(_, a) => is_constant(a),
        Expr::Binary(_, a, b) => is_constant(a) && is_constant(b),
        Expr::Call(_, args) => args.iter().all(is_constant),
        _ => false,
    }
}

impl GridState {
    /// The names the Name Manager lists, with the tables, by name.
    pub fn listed_names(&self) -> Vec<ListedName> {
        let tables = self.book.tables().iter().filter_map(|t| {
            let data = Expr::Name(t.name.clone());
            let (sheet, areas) = self.book.areas_meant_by(t.sheet, &data)?;
            let on = formula::quote_sheet_name(self.book.sheet_name(sheet));
            let range = *areas.first()?;
            Some(ListedName {
                info: NameInfo {
                    name: t.name.clone(),
                    scope: None,
                    scope_label: "Workbook".to_owned(),
                    formula: format!("{on}!{}", absolute(range)),
                    comment: None,
                },
                value: self.shown_cells(sheet, range),
                error: false,
                table: true,
            })
        });
        let names = self.name_list().into_iter().map(|info| {
            let (value, error) = self.name_value(&info);
            ListedName {
                info,
                value,
                error,
                table: false,
            }
        });
        let mut names: Vec<ListedName> = names.chain(tables).collect();
        names.sort_by_key(|n| n.info.name.to_lowercase());
        names
    }

    /// `definition`, a name's, as a formula of the active cell reads it:
    /// its relative references are kept as one in A1 has them.
    fn definition_here(&self, definition: &str) -> String {
        let at = self.active;
        formula::shift_references_wrapping(definition, at.row.into(), at.col.into())
    }

    /// What `definition` says in the Name Manager, `=` and all: relative
    /// references as from the active cell, as Excel shows them.
    pub fn shown_definition(&self, definition: &str) -> String {
        let here = format!("={}", self.definition_here(definition));
        self.shown_input(&here, self.active).into_owned()
    }

    /// The definition typed as `text`, with or without its `=`, as names
    /// keep it. References that name no sheet are to the one shown, as
    /// Excel has it. `None` when nothing is typed.
    pub fn typed_definition(&self, text: &str) -> Option<String> {
        let typed = text.trim();
        let typed = typed.strip_prefix('=').unwrap_or(typed);
        let kept = self.typed_input(&format!("={typed}"), self.active);
        let kept = kept.strip_prefix('=').unwrap_or_default();
        if kept.trim_start_matches('=').is_empty() {
            return None;
        }
        let sheet = formula::quote_sheet_name(self.book.sheet_name(self.sheet));
        let kept = formula::qualify_references(kept, &sheet);
        let (rows, cols) = (self.active.row.into(), self.active.col.into());
        let (rows, cols): (i64, i64) = (rows, cols);
        Some(formula::shift_references_wrapping(&kept, -rows, -cols))
    }

    /// The value listed for a name, and whether it is an error.
    fn name_value(&self, name: &NameInfo) -> (String, bool) {
        let sheet = name.scope.unwrap_or(self.sheet);
        let sheet_named = |name: &str| self.book.worksheet_by_name(name);
        let definition = self.definition_here(&name.formula);
        let list = || formula::parse_with(&format!("({definition})"), &sheet_named);
        let Ok(expr) = formula::parse_with(&definition, &sheet_named).or_else(|_| list()) else {
            return (WORKED_OUT.to_owned(), false);
        };
        if let Some((on, areas)) = self.book.areas_meant_by(sheet, &expr) {
            return match areas[..] {
                [area] if area.is_single() => {
                    let value = self.book.get(on, area.start);
                    let error = matches!(value, Some(CellValue::Error(_)));
                    (self.shown_cell(on, area.start), error)
                }
                [area] => (self.shown_cells(on, area), false),
                _ => (WORKED_OUT.to_owned(), false),
            };
        }
        let value = match &expr {
            // A function by itself has no value.
            Expr::Call(name, _) if *name == "LAMBDA" => {
                CellValue::Error(zcel_core::CellError::Value)
            }
            _ if is_constant(&expr) => formula::evaluate(&expr, &self.book, sheet),
            _ => return (WORKED_OUT.to_owned(), false),
        };
        let error = matches!(value, CellValue::Error(_));
        (self.value_text(&value), error)
    }

    /// What a cell of any sheet shows.
    fn shown_cell(&self, sheet: SheetId, at: CellRef) -> String {
        let format = self.book.format_at(sheet, at);
        self.book.shown_in(sheet, at, format).unwrap_or_default()
    }

    /// What the cells of `range` show, as an array: `{"a","b";"1","2"}`.
    fn shown_cells(&self, sheet: SheetId, range: CellRange) -> String {
        let mut text = String::from("={");
        'cells: for row in range.start.row..=range.end.row {
            for col in range.start.col..=range.end.col {
                if text.len() > MOST {
                    break 'cells;
                }
                match (row == range.start.row, col == range.start.col) {
                    (_, false) => text.push(','),
                    (false, true) => text.push(';'),
                    (true, true) => {}
                }
                let shown = self.shown_cell(sheet, CellRef::new(row, col));
                text.push('"');
                text.push_str(&shown.replace('"', "\"\""));
                text.push('"');
            }
        }
        text.push('}');
        // The separators are the formula language's.
        let text = self.shown_input(&text, CellRef::new(0, 0));
        let text = text.trim_start_matches('=');
        match text.char_indices().nth(MOST) {
            Some((at, _)) => format!("{}...", &text[..at]),
            None => text.to_owned(),
        }
    }

    /// Why New Name or Edit Name cannot give `scope` the name `name`:
    /// another has it. `editing` is the name being changed. Excel does
    /// not put a new definition over an old one from there.
    pub fn name_is_taken(
        &self,
        name: &str,
        scope: Option<SheetId>,
        editing: Option<(&str, Option<SheetId>)>,
    ) -> Option<&'static str> {
        let own = editing.is_some_and(|(old, on)| old.eq_ignore_ascii_case(name) && on == scope);
        let taken = !own && self.book.name_formula(name, scope).is_some();
        taken.then_some("The name you entered already exists. Enter a unique name.")
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::Book;

    use super::*;

    fn state() -> GridState {
        let mut s = GridState::new(Book::new());
        for (at, input) in [
            ("A1", "Region"),
            ("B1", "Sales"),
            ("A2", "R2"),
            ("B2", "20"),
            ("A3", "R3"),
            ("B3", "30"),
            ("L1", "2023-03-15"),
            ("L2", "50.0%"),
            ("M1", "=1/0"),
        ] {
            s.set_cell(at.parse().unwrap(), input).unwrap();
        }
        s
    }

    fn value(s: &mut GridState, definition: &str) -> (String, bool) {
        s.define_name("It", None, definition).unwrap();
        let names = s.listed_names();
        let it = names.iter().find(|n| n.info.name == "It").unwrap();
        (it.value.clone(), it.error)
    }

    #[test]
    fn values_are_written_as_excel_lists_them() {
        let mut s = state();
        // Each as Excel's Name Manager had it.
        for (definition, listed, error) in [
            ("{1,2;3,4}", "{...}", false),
            ("1/0", "#DIV/0!", true),
            (
                "Sheet1!$A$1:$B$3",
                r#"{"Region","Sales";"R2","20";"R3","30"}"#,
                false,
            ),
            ("Sheet1!$K$1", "", false),
            ("5", "5", false),
            ("LAMBDA(x,x+1)", "#VALUE!", true),
            ("Sheet1!$B$2", "20", false),
            ("SUM(Sheet1!$B$2:$B$6)", "{...}", false),
            ("TRUE", "TRUE", false),
            ("Sheet1!$A$1,Sheet1!$B$2", "{...}", false),
            ("\"hello\"", "hello", false),
            ("Sheet1!$M$1", "#DIV/0!", true),
            ("Sheet1!#REF!", "#REF!", true),
        ] {
            let is = value(&mut s, definition);
            assert_eq!(is, (listed.to_owned(), error), "{definition}");
        }
        // As the cells show them, in their formats.
        assert!(
            value(&mut s, "Sheet1!$L$1:$L$2")
                .0
                .ends_with(r#""50.00%"}"#)
        );
        // A whole column is not read to its end.
        let (long, _) = value(&mut s, "Sheet1!$A:$A");
        assert!(long.starts_with(r#"{"Region";"R2""#) && long.ends_with("..."));
        assert_eq!(long.chars().count(), MOST + 3);
    }

    #[test]
    fn the_filter_leaves_the_names_that_fit_every_part_of_it() {
        let mut s = state();
        let sheet = s.sheet();
        s.define_name("Rate", None, "Sheet1!$B$2").unwrap();
        s.define_name("Bad", None, "1/0").unwrap();
        s.define_name("Own", Some(sheet), "1/0").unwrap();
        s.click("A1".parse().unwrap(), false);
        s.insert_table(CellRange::new(CellRef::new(0, 0), CellRef::new(2, 1)), true)
            .unwrap();
        let left = |filter: NameFilter| {
            let names = s.listed_names().into_iter();
            let left = names.filter(|n| filter.leaves(n)).map(|n| n.info.name);
            left.collect::<Vec<_>>().join(" ")
        };
        let filter = NameFilter::default();
        assert_eq!(left(filter), "Bad Own Rate Table1");
        let errors = NameFilter {
            errors: Some(true),
            ..filter
        };
        assert_eq!(left(errors), "Bad Own");
        let own = NameFilter {
            worksheet: Some(true),
            ..errors
        };
        assert_eq!(left(own), "Own");
        let tables = NameFilter {
            tables: Some(true),
            ..filter
        };
        assert_eq!(left(tables), "Table1");
        let defined = NameFilter {
            tables: Some(false),
            errors: Some(false),
            ..filter
        };
        assert_eq!(left(defined), "Rate");
        let table = s.listed_names().pop().unwrap();
        assert_eq!(table.info.formula, "Sheet1!$A$2:$B$3");
        assert_eq!(table.value, r#"{"R2","20";"R3","30"}"#);
    }

    #[test]
    fn a_name_that_is_there_is_not_defined_again() {
        let mut s = state();
        let sheet = s.sheet();
        s.define_name("Rate", None, "Sheet1!$B$2").unwrap();
        assert!(s.name_is_taken("RATE", None, None).is_some());
        // The sheet may have its own.
        assert!(s.name_is_taken("Rate", Some(sheet), None).is_none());
        assert!(s.name_is_taken("Other", None, None).is_none());
        let editing = Some(("Rate", None));
        assert!(s.name_is_taken("rate", None, editing).is_none());
        s.define_name("Two", None, "2").unwrap();
        assert!(s.name_is_taken("Two", None, editing).is_some());
    }
}
