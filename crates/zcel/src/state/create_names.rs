//! The Defined Names group's commands beside the Name Manager: Create
//! from Selection (names from the labels round the selection, which the
//! engine reads as Excel does: `zcel_core::book::create_names`), the
//! name New Name proposes, and Use in Formula.

use zcel_core::print::absolute_range;
use zcel_core::{CellRef, CellValue, LabelSides, formula, name_from_label};

use super::GridState;

/// What Create from Selection says when the labels take every cell.
pub const NO_CELLS_TO_NAME: &str =
    "There are no cells between the labels to name. Select the labels and the cells beside them.";

/// What Create from Selection did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NamesMade {
    pub made: usize,
    /// Names Excel would make that zcel's names cannot be (`a\b`, `a?b`).
    pub left_out: usize,
}

impl GridState {
    /// The sides Create from Selection opens with ticked: Excel's guess
    /// for the selection, or for its first area.
    pub fn guessed_label_sides(&self) -> LabelSides {
        let area = self.areas().first().copied().unwrap_or(self.selection());
        self.book.guess_label_sides(self.sheet, area)
    }

    /// Create from Selection: defines a name for the whole book from
    /// every label on `sides` of the selection (of each area, when there
    /// are several), as one undoable step. A name that is there already
    /// is defined anew, which Excel asks about first.
    pub fn create_names(&mut self, sides: LabelSides) -> Result<NamesMade, &'static str> {
        if !self.commit() || !sides.any() {
            return Ok(NamesMade::default());
        }
        let sheet = formula::quote_sheet_name(self.book.sheet_name(self.sheet));
        let mut names: Vec<(String, String)> = Vec::new();
        for area in self.areas() {
            let of_area = self
                .book
                .names_from_labels(self.sheet, area, sides)
                .ok_or(NO_CELLS_TO_NAME)?;
            for (name, cells) in of_area {
                names.retain(|(n, _)| n.to_lowercase() != name.to_lowercase());
                names.push((name, format!("{sheet}!{}", absolute_range(cells))));
            }
        }
        let mut done = NamesMade::default();
        self.one_step(|s| {
            for (name, definition) in &names {
                match s.define_name(name, None, definition) {
                    Ok(()) => done.made += 1,
                    Err(_) => done.left_out += 1,
                }
            }
            true
        });
        Ok(done)
    }

    /// The name New Name proposes: the label in the active cell, or the
    /// one to its left or above it, as a name; nothing when there is no
    /// such label or the name is taken.
    pub fn proposed_name(&self) -> String {
        let at = self.active;
        let beside = [
            Some(at),
            at.col.checked_sub(1).map(|col| CellRef::new(at.row, col)),
            at.row.checked_sub(1).map(|row| CellRef::new(row, at.col)),
        ];
        beside
            .into_iter()
            .flatten()
            .find_map(|cell| match self.book.get(self.sheet, cell)? {
                CellValue::Text(text) => name_from_label(text),
                _ => None,
            })
            .filter(|name| self.book.name_formula(name, None).is_none())
            .unwrap_or_default()
    }

    /// The names Use in Formula lists: those of the book and of this
    /// sheet, by name.
    pub fn names_to_use(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .name_list()
            .into_iter()
            .filter(|n| n.scope.is_none_or(|s| s == self.sheet))
            .map(|n| n.name)
            .collect();
        names.dedup_by_key(|n| n.to_lowercase());
        names
    }

    /// Use in Formula: puts `name` into the entry at the caret, or
    /// starts a formula with it when nothing is being typed.
    pub fn use_in_formula(&mut self, name: &str) {
        if self.editor.is_some() {
            self.type_text(name);
        } else {
            self.type_text(&format!("={name}"));
        }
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
            ("A1", "Region"),
            ("B1", "Q1"),
            ("C1", "Total Sales"),
            ("A2", "North"),
            ("B2", "1"),
            ("C2", "2"),
            ("A3", "South"),
            ("B3", "3"),
            ("C3", "4"),
        ] {
            s.set_cell(at(cell), input).unwrap();
        }
        s
    }

    fn defined(s: &GridState) -> Vec<(String, String)> {
        let names = s.name_list().into_iter();
        names.map(|n| (n.name, n.formula)).collect()
    }

    #[test]
    fn names_come_from_the_labels_in_one_step() {
        let mut s = sales();
        s.select(at("A1"), false);
        s.select(at("C3"), true);
        let sides = s.guessed_label_sides();
        assert!(sides.top && sides.left && !sides.bottom && !sides.right);
        assert_eq!(
            s.create_names(sides),
            Ok(NamesMade {
                made: 5,
                left_out: 0
            })
        );
        let name = |name: &str, cells: &str| (name.to_owned(), format!("Sheet1!{cells}"));
        assert_eq!(
            defined(&s),
            [
                name("North", "$B$2:$C$2"),
                name("Q1_", "$B$2:$B$3"),
                name("Region", "$B$2:$C$3"),
                name("South", "$B$3:$C$3"),
                name("Total_Sales", "$C$2:$C$3"),
            ]
        );
        // The names work in formulas.
        s.set_cell(at("E1"), "=SUM(Total_Sales)").unwrap();
        assert_eq!(s.display(at("E1")).as_deref(), Some("6"));
        s.undo();
        s.undo();
        assert!(defined(&s).is_empty(), "one step for the five names");
        s.redo();
        assert_eq!(defined(&s).len(), 5);
    }

    #[test]
    fn labels_with_nothing_beside_them_make_no_names() {
        let mut s = sales();
        s.select(at("A1"), false);
        s.select(at("C1"), true);
        let top = LabelSides {
            top: true,
            ..LabelSides::default()
        };
        assert_eq!(s.create_names(top), Err(NO_CELLS_TO_NAME));
        // No side ticked: nothing happens, as OK does in Excel.
        assert_eq!(
            s.create_names(LabelSides::default()),
            Ok(NamesMade::default())
        );
        assert!(!s.can_undo());
        // A name defined already is defined anew.
        s.define_name("Q1_", None, "Sheet1!$Z$1").unwrap();
        s.select(at("B1"), false);
        s.select(at("B3"), true);
        assert_eq!(s.create_names(top).map(|n| n.made), Ok(1));
        assert_eq!(
            defined(&s),
            [("Q1_".to_owned(), "Sheet1!$B$2:$B$3".to_owned())]
        );
        s.undo();
        assert_eq!(defined(&s), [("Q1_".to_owned(), "Sheet1!$Z$1".to_owned())]);
    }

    #[test]
    fn new_name_proposes_the_label_beside_the_cell() {
        let mut s = sales();
        s.select(at("C1"), false);
        assert_eq!(s.proposed_name(), "Total_Sales");
        s.select(at("B2"), false);
        assert_eq!(s.proposed_name(), "North", "the label to the left");
        s.select(at("C3"), false);
        assert_eq!(s.proposed_name(), "", "numbers beside it");
        s.select(at("B2"), false);
        s.define_name("North", None, "Sheet1!$B$2").unwrap();
        assert_eq!(s.proposed_name(), "", "taken");
    }

    #[test]
    fn a_name_goes_into_the_formula_being_typed_or_starts_one() {
        let mut s = sales();
        s.define_name("Rate", None, "0.5").unwrap();
        s.define_name("Here", Some(s.sheet()), "Sheet1!$B$2")
            .unwrap();
        assert_eq!(s.names_to_use(), ["Here", "Rate"]);
        s.select(at("E1"), false);
        s.use_in_formula("Rate");
        assert_eq!(s.editor().map(|e| e.buffer.text()), Some("=Rate"));
        s.type_text("*");
        s.use_in_formula("Here");
        assert!(s.commit());
        assert_eq!(s.input(at("E1")).as_deref(), Some("=Rate*Here"));
        assert_eq!(s.display(at("E1")).as_deref(), Some("0.5"));
    }
}
