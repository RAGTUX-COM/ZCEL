//! Apply Names in the grid: which cells it goes over, and the names it
//! begins with. What becomes of a formula is the engine's
//! (`zcel_core::book::apply_names`).

use zcel_core::formula::NameChoices;
use zcel_core::{CellRange, CellRef, MAX_COLS, MAX_ROWS};

use super::GridState;

impl GridState {
    /// The name defined last that the sheet's formulas can use, which
    /// Excel applies when it is told none.
    pub fn last_name(&self) -> Option<String> {
        let names = self.book.names().iter().rev();
        names
            .filter(|n| !n.hidden() && n.scope().is_none_or(|s| s == self.sheet))
            .map(|n| n.name().to_owned())
            .next()
    }

    /// Apply Names: puts `names` in for the references they stand for in
    /// the formulas selected, or in the whole sheet's when one cell is,
    /// as one undoable step. Says whether there were any.
    pub fn apply_names(&mut self, names: &[String], choices: NameChoices) -> bool {
        if !self.commit() {
            return true;
        }
        let mut areas = self.areas();
        let one = |area: &CellRange| area.rows() == 1 && area.cols() == 1;
        if areas.len() == 1 && (one(&areas[0]) || self.merge_at(self.active) == Some(areas[0])) {
            let last = CellRef::new(MAX_ROWS - 1, MAX_COLS - 1);
            areas = vec![CellRange::new(CellRef::new(0, 0), last)];
        }
        let changed = self.book.apply_names(self.sheet, &areas, names, choices);
        if changed.is_empty() {
            return false;
        }
        let sheet = self.sheet;
        let edits = changed.into_iter().map(|(at, input)| (sheet, at, input));
        self.apply_inputs_with(edits.collect(), None);
        true
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::Book;

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn sales() -> GridState {
        let mut s = GridState::new(Book::new());
        for (cell, input) in [
            ("B1", "5%"),
            ("B2", "200"),
            ("C1", "=B1*B2"),
            ("C2", "=B1"),
            ("C3", "=B2"),
        ] {
            s.set_cell(at(cell), input).unwrap();
        }
        s.define_name("Rate", None, "Sheet1!$B$1").unwrap();
        s.define_name("Amount", None, "Sheet1!$B$2").unwrap();
        s
    }

    fn formulas(s: &GridState) -> Vec<String> {
        ["C1", "C2", "C3"]
            .map(|c| s.input(at(c)).unwrap().into_owned())
            .to_vec()
    }

    #[test]
    fn one_cell_stands_for_the_sheet_and_a_block_for_itself() {
        let mut s = sales();
        let names = ["Amount".to_owned(), "Rate".to_owned()];
        assert_eq!(s.last_name().as_deref(), Some("Amount"));
        s.select(at("H9"), false);
        let shown = s.display(at("C2"));
        assert!(s.apply_names(&names, NameChoices::default()));
        assert_eq!(formulas(&s), ["=Rate*Amount", "=Rate", "=Amount"]);
        assert_eq!(s.display(at("C1")).as_deref(), Some("10"));
        assert_eq!(s.display(at("C2")), shown, "it still shows as a percentage");
        s.undo();
        assert_eq!(formulas(&s), ["=B1*B2", "=B1", "=B2"], "one step");

        s.select(at("C2"), false);
        s.select(at("C3"), true);
        assert!(s.apply_names(&names, NameChoices::default()));
        assert_eq!(formulas(&s), ["=B1*B2", "=Rate", "=Amount"]);
        assert!(!s.apply_names(&names, NameChoices::default()), "none left");
        let strict = NameChoices {
            ignore_dollars: false,
            ..NameChoices::default()
        };
        s.select(at("C1"), false);
        assert!(!s.apply_names(&names, strict));
        s.undo();
        assert_eq!(
            formulas(&s),
            ["=B1*B2", "=B1", "=B2"],
            "nothing was taken as a step"
        );
    }
}
