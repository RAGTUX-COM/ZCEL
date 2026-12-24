//! What a formula reads the values of, as against the references it only
//! asks the place, size or formula of: `ROW(A1:A3)`, `COLUMNS(1:1)`,
//! `ISFORMULA(A1)`.
//!
//! Every reference in a formula's text links it to the cells it names
//! ([`Book::dependencies`]), which line edits, tracing and formulas that
//! ask about other formulas need. A formula goes round in a circle only
//! through values, though: Excel gives `=ROW(1:3)` in C1 its answer. So
//! when a calculation finds cells waiting on one another, the links that
//! carry no value are taken off before what is left is called a cycle.

use std::collections::{HashMap, HashSet};

use super::spill::intersection;
use super::{Addr, Book, Cell, deps::FastMap};
use crate::formula::{Expr, is_function};
use crate::{CellRange, CellRef, SheetId};

/// What [`Book::collect_values_read`] gathers.
#[derive(Default)]
struct Found {
    reads: Vec<(SheetId, CellRange)>,
    /// The names followed, by where they are looked up and whether their
    /// values are used, so that one defined by itself ends.
    names: HashSet<(SheetId, String, bool)>,
}

impl Book {
    /// The cells whose values the formula in `addr` uses.
    pub(super) fn values_read(&self, addr: Addr) -> Vec<(SheetId, CellRange)> {
        let Some(formula) = self.cell(addr).and_then(Cell::formula) else {
            return Vec::new();
        };
        let mut found = Found::default();
        self.collect_values_read(addr.sheet, addr.at, &formula.expr(), true, &mut found);
        // What OFFSET and INDIRECT found when the formula last ran.
        found.reads.extend(self.calc.reads_of(addr));
        found.reads
    }

    /// Takes the readers in `cycle` that use no value of what they read
    /// off its `edges`, and returns the cells that then wait for nothing;
    /// `None` when every link carries a value.
    pub(super) fn take_off_positions(
        &self,
        cycle: &[Addr],
        waiting: &mut FastMap<Addr, usize>,
        edges: &mut FastMap<Addr, Vec<Addr>>,
    ) -> Option<Vec<Addr>> {
        let members: HashSet<Addr> = cycle.iter().copied().collect();
        let mut read: HashMap<Addr, Vec<(SheetId, CellRange)>> = HashMap::new();
        let mut taken = false;
        let mut ready = Vec::new();
        for &cell in cycle {
            // Data tables read and are read without a formula's text.
            if self.is_data_table_anchor(cell) {
                continue;
            }
            let Some(readers) = edges.get_mut(&cell) else {
                continue;
            };
            let shown = self
                .calc
                .spills
                .active_area(cell)
                .unwrap_or(CellRange::single(cell.at));
            readers.retain(|reader| {
                if !members.contains(reader) || self.is_data_table_anchor(*reader) {
                    return true;
                }
                let uses = read
                    .entry(*reader)
                    .or_insert_with(|| self.values_read(*reader))
                    .iter()
                    .any(|(s, r)| {
                        *s == cell.sheet
                            && (r.contains(cell.at) || intersection(shown, *r).is_some())
                    });
                if !uses {
                    taken = true;
                    if let Some(n) = waiting.get_mut(reader) {
                        *n = n.saturating_sub(1);
                        if *n == 0 {
                            waiting.remove(reader);
                            ready.push(*reader);
                        }
                    }
                }
                uses
            });
        }
        taken.then_some(ready)
    }

    /// Adds the cells whose values `expr` uses, in a formula in `origin`
    /// on `sheet`; `used` is whether the value of `expr` itself is, rather
    /// than only the place it refers to.
    fn collect_values_read(
        &self,
        sheet: SheetId,
        origin: CellRef,
        expr: &Expr,
        used: bool,
        found: &mut Found,
    ) {
        let mut each =
            |e: &Expr, used: bool| self.collect_values_read(sheet, origin, e, used, found);
        match expr {
            // The size of a spill is the value of its formula.
            Expr::Spill(on, at) => found
                .reads
                .push((on.unwrap_or(sheet), CellRange::single(*at))),
            Expr::Ref(_)
            | Expr::Range(_)
            | Expr::SheetRef(..)
            | Expr::SheetSpan(..)
            | Expr::Structured(_) => {
                if used {
                    found
                        .reads
                        .extend(self.dependencies(sheet, Some(origin), expr));
                }
            }
            Expr::Name(name) => self.collect_name_values(sheet, origin, name, used, found),
            Expr::SheetName(on, name) => self.collect_name_values(*on, origin, name, used, found),
            Expr::Intersect(l, r) | Expr::RangeOf(l, r) => {
                each(l, used);
                each(r, used);
            }
            Expr::Union(args) => args.iter().for_each(|e| each(e, used)),
            Expr::Unary(_, e) => each(e, true),
            Expr::Binary(_, l, r) => {
                each(l, true);
                each(r, true);
            }
            Expr::Call(name, args) => {
                for (i, e) in args.iter().enumerate() {
                    each(e, argument_used(name, args, i, used));
                }
                // A name standing for a LAMBDA; one may be spelt as a
                // function is and is not called by it.
                if !is_function(name) {
                    self.collect_name_values(sheet, origin, name, true, found);
                }
            }
            Expr::Apply(callee, args) => {
                each(callee, true);
                args.iter().for_each(|e| each(e, true));
            }
            Expr::External { .. }
            | Expr::Number(_)
            | Expr::Text(_)
            | Expr::Bool(_)
            | Expr::Error(_)
            | Expr::Array(_)
            | Expr::Optional(_)
            | Expr::Empty => {}
        }
    }

    fn collect_name_values(
        &self,
        sheet: SheetId,
        origin: CellRef,
        name: &str,
        used: bool,
        found: &mut Found,
    ) {
        if let Some(definition) = self.name_expr_at(sheet, name, Some(origin))
            && found.names.insert((sheet, name.to_owned(), used))
        {
            self.collect_values_read(sheet, origin, &definition, used, found);
        }
    }
}

/// Whether the function `name` uses the value of its argument `i`, given
/// whether its own is used. Functions that hand a reference on ask of it
/// what is asked of them.
fn argument_used(name: &str, args: &[Expr], i: usize, used: bool) -> bool {
    match name {
        "ROW" | "COLUMN" | "ROWS" | "COLUMNS" | "AREAS" | "ISREF" | "SHEET" | "SHEETS"
        | "ISFORMULA" | "FORMULATEXT" => false,
        // The cells it lands on are known once it has run.
        "OFFSET" => i != 0,
        "INDEX" => i != 0 || used,
        "IF" | "CHOOSE" => i == 0 || used,
        "CELL" if i == 1 => !matches!(
            args.first(),
            Some(Expr::Text(kind)) if ["address", "col", "row", "format", "width"]
                .iter()
                .any(|k| k.eq_ignore_ascii_case(kind))
        ),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use crate::{Book, CellRange, CellRef, SheetId};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn with(cells: &[(&str, &str)]) -> (Book, SheetId) {
        let mut book = Book::new();
        let s = book.first_sheet();
        for (cell, input) in cells {
            book.apply(&[(s, at(cell), (*input).to_owned())]);
        }
        (book, s)
    }

    /// What Excel 365 showed for each formula in A1, with no circular
    /// reference reported (over COM, 2026-12-24).
    #[test]
    fn a_formula_may_ask_where_its_own_cell_is() {
        for (formula, want) in [
            ("=ROW(A1)", "1"),
            ("=ROWS(A:A)", "1048576"),
            ("=COLUMNS(1:1)", "16384"),
            ("=COLUMN(A1)", "1"),
            ("=SUM(ROW(A1:A3))", "6"),
            ("=AREAS((A1,B1))", "2"),
            ("=ISREF(A1)", "TRUE"),
            ("=SHEET(A1)", "1"),
            ("=SHEETS(A1)", "1"),
            ("=ISFORMULA(A1)", "TRUE"),
            ("=FORMULATEXT(A1)", "=FORMULATEXT(A1)"),
            (r#"=CELL("row",A1)"#, "1"),
            (r#"=CELL("address",A1)"#, "$A$1"),
            ("=OFFSET(A1,1,1)", "0"),
            ("=ROW(OFFSET(A1,1,1))", "2"),
            ("=ROW(INDEX(A1:A5,3))", "3"),
            (r#"=ROW(INDIRECT("A1"))"#, "1"),
            ("=ROW((A1))", "1"),
            ("=ROWS(A1:B2 A1:A3)", "2"),
            ("=ROW(A1:INDEX(A1:A5,3))", "1"),
            ("=ROWS(IF(TRUE,A1:A3))", "3"),
            ("=ROW(CHOOSE(1,A1,B1))", "1"),
            ("=ROWS(OFFSET(A1,0,0,3,1))", "3"),
            ("=ROWS(Sheet1!A1:A3)", "3"),
        ] {
            let (book, s) = with(&[("A1", formula)]);
            assert_eq!(
                book.display(s, at("A1")).as_deref(),
                Some(want),
                "{formula}"
            );
            assert!(book.circular_references().is_empty(), "{formula}");
        }
    }

    #[test]
    fn a_formula_that_uses_its_own_value_is_still_circular() {
        for formula in [
            "=ROWS(A1+1)",
            r#"=CELL("contents",A1)"#,
            r#"=CELL("type",A1)"#,
            "=TYPE(A1)",
            "=ISBLANK(A1)",
            "=COUNTBLANK(A1)",
            "=ROW(A1)+A1",
            "=SUM(OFFSET(A1,0,0,3,1))",
        ] {
            let (book, s) = with(&[("A1", formula)]);
            assert_eq!(book.circular_references(), [(s, at("A1"))], "{formula}");
        }
    }

    #[test]
    fn rows_fill_the_rows_they_name() {
        let shown = |book: &Book, s| ["C1", "C2", "C3"].map(|c| book.display(s, at(c)).unwrap());
        // Spilled, and as a Ctrl+Shift+Enter array.
        let (book, s) = with(&[("C1", "=ROW(1:3)")]);
        assert_eq!(shown(&book, s), ["1", "2", "3"]);
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_array_formula(s, CellRange::new(at("C1"), at("C3")), "=ROW(1:3)")
            .unwrap();
        assert_eq!(shown(&book, s), ["1", "2", "3"]);
        assert!(book.circular_references().is_empty());
    }

    #[test]
    fn cells_that_ask_about_one_another_settle_in_any_order() {
        let (mut book, s) = with(&[
            ("A1", "=ROW(B1)+C1"),
            ("B1", "=A1*2"),
            ("C1", "5"),
            ("D1", "=ISFORMULA(D2)"),
            ("D2", "=D1"),
        ]);
        assert_eq!(book.display(s, at("B1")).as_deref(), Some("12"));
        assert_eq!(book.display(s, at("D2")).as_deref(), Some("TRUE"));
        book.apply(&[(s, at("C1"), "6".to_owned())]);
        assert_eq!(book.display(s, at("B1")).as_deref(), Some("14"));
        assert!(book.circular_references().is_empty());
        // A true cycle beside such a link is still found, and only it.
        book.apply(&[(s, at("C1"), "=B1".to_owned())]);
        assert_eq!(book.circular_references().len(), 3);
        // Names go through to what they stand for.
        book.define_name("Rows", None, "Sheet1!$A$5:$A$9").unwrap();
        book.apply(&[(s, at("A5"), "=ROWS(Rows)".to_owned())]);
        assert_eq!(book.display(s, at("A5")).as_deref(), Some("5"));
    }
}
