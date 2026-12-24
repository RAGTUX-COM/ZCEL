//! Data > Consolidate over the selection, as one undoable step
//! (`zcel_core`'s `consolidate.rs` works it out).

use zcel_core::{CellRange, Consolidation, SheetId, formula};

use super::GridState;
use super::advanced_filter::BAD_REFERENCE;
use super::names::absolute;

impl GridState {
    /// What the Consolidate dialog starts with: what it was last confirmed
    /// with on this sheet.
    pub fn consolidation(&self) -> Consolidation {
        self.book
            .consolidation(self.sheet)
            .cloned()
            .unwrap_or_default()
    }

    /// `text` as the dialog lists it: a name as it is, cells with their
    /// sheet's name and `$` signs.
    pub fn consolidation_source(&self, text: &str) -> Result<String, String> {
        let text = text.trim();
        let (sheet, range) = self.cells_named(text)?;
        if self.book.name_target(self.sheet, text) == Some((sheet, range)) {
            return Ok(text.to_owned());
        }
        let name = formula::quote_sheet_name(self.book.sheet_name(sheet));
        Ok(format!("{name}!{}", absolute(range)))
    }

    /// Consolidates the sources of `options` into the selection. `workbook`
    /// is the book's name, for the rows of links.
    pub fn consolidate(&mut self, options: &Consolidation, workbook: &str) -> Result<(), String> {
        if !self.commit() {
            return Ok(());
        }
        if self.several_areas() {
            return Err(super::MULTIPLE_SELECTIONS.to_owned());
        }
        let sources = options
            .sources
            .iter()
            .map(|text| self.cells_named(text))
            .collect::<Result<Vec<(SheetId, CellRange)>, String>>()?;
        if sources.is_empty() {
            return Err(BAD_REFERENCE.to_owned());
        }
        let to = if self.selection_is_cell() {
            CellRange::single(self.active)
        } else {
            self.selection()
        };
        let edits = self
            .book
            .consolidate_edits(self.sheet, to, &sources, options, workbook)
            .map_err(|e| e.to_string())?;
        self.run_batch(edits)
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Axis, Book, CellRef, SubtotalFunction};

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    #[test]
    fn links_are_one_step_and_the_choices_are_remembered() {
        let mut book = Book::new();
        let first = book.first_sheet();
        let other = book.add_sheet(Some("My data"), None).unwrap();
        for (cell, input) in [("A1", "1"), ("B1", "2"), ("D1", "10"), ("E1", "20")] {
            book.set_input(other, at(cell), input).unwrap();
        }
        let zone = "'My data'!$D$1:$E$1";
        book.define_name("Zone", None, zone).unwrap();
        let mut s = GridState::new(book);
        assert_eq!(s.consolidation(), Consolidation::default());
        assert_eq!(s.consolidation_source("b2:a1").unwrap(), "Sheet1!$A$1:$B$2");
        assert_eq!(s.consolidation_source("Zone").unwrap(), "Zone");
        assert!(s.consolidation_source("nothing here").is_err());
        let options = Consolidation {
            function: SubtotalFunction::Average,
            links: true,
            sources: vec!["'My data'!$A$1:$B$1".into(), "Zone".into()],
            ..Consolidation::default()
        };
        s.select(at("B2"), false);
        s.consolidate(&options, "Book").unwrap();
        let shown = |s: &GridState, cell: &str| s.display(at(cell)).unwrap_or_default();
        assert_eq!([shown(&s, "B4"), shown(&s, "C4")], ["5.5", "11"]);
        assert_eq!(s.book.outline_level(first, Axis::Rows, 2), 1);
        assert_eq!(s.consolidation(), options);
        s.undo();
        assert_eq!(shown(&s, "B2"), "");
        assert_eq!(s.consolidation(), Consolidation::default());
        assert!(!s.can_undo());
        s.redo();
        assert_eq!(shown(&s, "C4"), "11");

        let own = Consolidation {
            sources: vec!["Sheet1!$H$1:$H$2".into()],
            ..options
        };
        let refused = s.consolidate(&own, "Book").unwrap_err();
        assert_eq!(refused, "Cannot create links to consolidation sheet.");
    }
}
