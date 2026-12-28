//! "Extend data range formats and formulas": a value typed at the end of
//! a list takes the format of the cells before it, and the formulas that
//! read the row above's go on in its row. How many cells before it have
//! to agree was measured by typing into Excel 365 (2026-12-24): three in
//! a row with the same format among the last five, and four formulas
//! among the last five, the last of them just above.

use super::Book;
use crate::formula::{self, Expr};
use crate::{CellInput, CellRange, CellRef, SheetId};

/// How far back a list is looked at.
const BACK: u32 = 5;
const SAME_FORMATS: usize = 3;
const SAME_FORMULAS: usize = 4;

/// Whether every reference of `expr` is to a single cell of the sheet,
/// adding each to `cells`.
fn single_references(expr: &Expr, cells: &mut Vec<CellRef>) -> bool {
    match expr {
        Expr::Ref(at) => {
            cells.push(*at);
            true
        }
        Expr::Call(_, args) => args.iter().all(|e| single_references(e, cells)),
        Expr::Unary(_, e) => single_references(e, cells),
        Expr::Binary(_, l, r) => single_references(l, cells) && single_references(r, cells),
        Expr::Number(_) | Expr::Text(_) | Expr::Bool(_) | Expr::Empty => true,
        _ => false,
    }
}

impl Book {
    /// The cell whose format a value typed into the empty, unformatted
    /// cell `at` takes, from the list above it or else before it in its
    /// row; `None` when there is no such list.
    pub fn format_to_extend(&self, sheet: SheetId, at: CellRef) -> Option<CellRef> {
        if self.is_occupied(sheet, at) || !self.is_unformatted(sheet, at) {
            return None;
        }
        let above = (1..=BACK).map_while(|n| Some(CellRef::new(at.row.checked_sub(n)?, at.col)));
        let before = (1..=BACK).map_while(|n| Some(CellRef::new(at.row, at.col.checked_sub(n)?)));
        self.run_of_formats(sheet, above)
            .or_else(|| self.run_of_formats(sheet, before))
            .filter(|from| !self.is_unformatted(sheet, *from))
    }

    /// The first of `SAME_FORMATS` neighbours among `cells` that hold
    /// something and look the same.
    fn run_of_formats(
        &self,
        sheet: SheetId,
        cells: impl Iterator<Item = CellRef>,
    ) -> Option<CellRef> {
        let cells: Vec<CellRef> = cells.collect();
        cells
            .windows(SAME_FORMATS)
            .find(|run| {
                run.iter().all(|at| {
                    self.is_occupied(sheet, *at)
                        && self.table_at(sheet, *at).is_none()
                        && self.merge_at(sheet, *at).is_none()
                        && self.style_at(sheet, *at) == self.style_at(sheet, run[0])
                        && self.format_at(sheet, *at) == self.format_at(sheet, run[0])
                })
            })
            .map(|run| run[0])
    }

    fn is_unformatted(&self, sheet: SheetId, at: CellRef) -> bool {
        self.style_at(sheet, at).is_default() && self.format_at(sheet, at).is_none()
    }

    /// The formulas a value just typed into `at` carries on in its row:
    /// those of the row above that are the same down the list and read
    /// the cell above `at`, where all they read in this row is there.
    pub fn formulas_to_extend(&self, sheet: SheetId, at: CellRef) -> Vec<(CellRef, String)> {
        let (Some(above), Some(grid)) = (at.row.checked_sub(1), self.grid(sheet)) else {
            return Vec::new();
        };
        if self.table_at(sheet, CellRef::new(above, at.col)).is_some() {
            return Vec::new();
        }
        let row = CellRange::new(
            CellRef::new(above, 0),
            CellRef::new(above, crate::MAX_COLS - 1),
        );
        grid.cells
            .range(row)
            .filter(|(from, _)| !self.is_occupied(sheet, CellRef::new(at.row, from.col)))
            .filter_map(|(from, _)| self.formula_carried_on(sheet, from, at))
            .collect()
    }

    /// The input of `formula`, which goes on from that of `from`: with the
    /// format that one gave its cell when it was entered.
    pub fn carried_on(&self, sheet: SheetId, from: CellRef, formula: String) -> CellInput {
        let format = self.implied_format(sheet, from).cloned();
        CellInput::Typed(formula).formatted(format)
    }

    /// The formula of `from`, in the row above `at`, as it goes on in the
    /// row of `at`, if it does.
    fn formula_carried_on(
        &self,
        sheet: SheetId,
        from: CellRef,
        at: CellRef,
    ) -> Option<(CellRef, String)> {
        let input = self.input(sheet, from)?;
        if !input.starts_with('=') {
            return None;
        }
        let here = formula::to_r1c1(&input, from);
        let same = (0..BACK)
            .filter_map(|n| Some(CellRef::new(from.row.checked_sub(n)?, from.col)))
            .filter(|c| {
                self.input(sheet, *c)
                    .is_some_and(|i| formula::to_r1c1(&i, *c) == here)
            })
            .count();
        if same < SAME_FORMULAS {
            return None;
        }
        let to = CellRef::new(at.row, from.col);
        let next = formula::from_r1c1(&here, to);
        // A fixed reference still reads the cell it did, so a formula
        // that has only those does not read what was typed.
        let mut reads = Vec::new();
        let expr = formula::parse(next.strip_prefix('=')?).ok()?;
        if !single_references(&expr, &mut reads) {
            return None;
        }
        let mut of_row = reads.iter().filter(|c| c.row == at.row);
        let reads_it = reads.contains(&at);
        (reads_it && of_row.all(|c| self.is_occupied(sheet, *c))).then_some((to, next))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StylePatch;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn put(book: &mut Book, s: SheetId, cell: &str, input: &str) {
        book.set_input(s, at(cell), input).unwrap();
    }

    /// `rows` rows of a number in A and `formula` of the row in B.
    fn list(rows: u32, formula: impl Fn(u32) -> String) -> (Book, SheetId) {
        let mut book = Book::new();
        let s = book.first_sheet();
        for row in 1..=rows {
            put(&mut book, s, &format!("A{row}"), &row.to_string());
            put(&mut book, s, &format!("B{row}"), &formula(row));
        }
        (book, s)
    }

    fn bold(book: &mut Book, s: SheetId, cells: &[&str]) {
        for cell in cells {
            let patch = StylePatch {
                bold: Some(true),
                ..StylePatch::default()
            };
            book.set_style(s, CellRange::new(at(cell), at(cell)), patch);
        }
    }

    #[test]
    fn three_neighbours_of_the_last_five_give_their_format() {
        for (marked, extends) in [
            (vec!["A1", "A2", "A3"], true),
            (vec!["A3", "A4", "A5"], true),
            (vec!["A1", "A2", "A3", "A4"], true),
            (vec!["A1", "A3", "A5"], false),
            (vec!["A4", "A5"], false),
        ] {
            let (mut book, s) = list(5, |r| format!("=A{r}*2"));
            bold(&mut book, s, &marked);
            let from = book.format_to_extend(s, at("A6"));
            let is_bold = from.is_some_and(|f| book.style_at(s, f).bold);
            assert_eq!(is_bold, extends, "{marked:?}");
        }
        // A row between is no matter, a format of its own is.
        let (mut book, s) = list(5, |r| format!("=A{r}*2"));
        bold(&mut book, s, &["A1", "A2", "A3", "A4", "A5"]);
        assert!(book.format_to_extend(s, at("A7")).is_some());
        let own = StylePatch {
            italic: Some(true),
            ..StylePatch::default()
        };
        book.set_style(s, CellRange::new(at("A6"), at("A6")), own);
        assert!(book.format_to_extend(s, at("A6")).is_none());
        // Cells that are only formatted make no list, and a list may lie
        // along a row.
        let mut book = Book::new();
        let s = book.first_sheet();
        bold(&mut book, s, &["A1", "B1", "C1"]);
        assert!(book.format_to_extend(s, at("D1")).is_none());
        for cell in ["A1", "B1", "C1"] {
            put(&mut book, s, cell, "1");
        }
        assert!(book.format_to_extend(s, at("D1")).is_some());
    }

    #[test]
    fn four_formulas_of_the_last_five_go_on() {
        let next = |book: &Book, s, cell: &str| {
            book.formulas_to_extend(s, at(cell))
                .into_iter()
                .map(|(c, i)| format!("{c}{i}"))
                .collect::<Vec<_>>()
        };
        for (rows, goes_on) in [(3, false), (4, true), (5, true)] {
            let (mut book, s) = list(rows, |r| format!("=A{r}*2"));
            let typed = format!("A{}", rows + 1);
            put(&mut book, s, &typed, "9");
            assert_eq!(!next(&book, s, &typed).is_empty(), goes_on, "{rows} rows");
        }
        for formula in ["=$A$1*2", "=SUM($A$1:A{})"] {
            let (mut book, s) = list(5, |r| formula.replace("{}", &r.to_string()));
            put(&mut book, s, "A6", "9");
            assert!(next(&book, s, "A6").is_empty(), "{formula}");
        }
        // Not after a row that was left out.
        let (mut book, s) = list(5, |r| format!("=A{r}*2"));
        put(&mut book, s, "A7", "9");
        assert!(next(&book, s, "A7").is_empty());
        // One that reads two cells waits for both.
        let mut book = Book::new();
        let s = book.first_sheet();
        for row in 1..=5 {
            put(&mut book, s, &format!("A{row}"), "1");
            put(&mut book, s, &format!("B{row}"), "2");
            put(&mut book, s, &format!("C{row}"), &format!("=A{row}+B{row}"));
        }
        put(&mut book, s, "A6", "9");
        assert!(next(&book, s, "A6").is_empty());
        put(&mut book, s, "B6", "9");
        assert_eq!(next(&book, s, "B6"), ["C6=A6+B6"]);
    }
}
