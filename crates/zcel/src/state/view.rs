//! Sheet view settings besides panes: gridlines and Show Formulas. Like a
//! split they are stored per sheet in the book and saved with the file;
//! toggling one marks the document changed and is not an undo step.

use super::GridState;

impl GridState {
    /// Whether the current sheet draws gridlines between its cells.
    pub fn show_gridlines(&self) -> bool {
        self.book.show_gridlines(self.sheet)
    }

    pub fn toggle_gridlines(&mut self) {
        if !self.commit() {
            return;
        }
        let show = !self.show_gridlines();
        self.book.set_show_gridlines(self.sheet, show);
        self.revision += 1;
    }

    /// Whether the current sheet shows what was typed into each cell (so
    /// formulas rather than their results) in place of values.
    pub fn show_formulas(&self) -> bool {
        self.book.show_formulas(self.sheet)
    }

    pub fn toggle_show_formulas(&mut self) {
        if !self.commit() {
            return;
        }
        let show = !self.show_formulas();
        self.book.set_show_formulas(self.sheet, show);
        self.revision += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::Book;

    #[test]
    fn view_toggles_are_per_sheet_and_change_the_document() {
        let mut s = GridState::new(Book::new());
        assert!(s.show_gridlines() && !s.show_formulas());
        let revision = s.revision();
        s.toggle_gridlines();
        s.toggle_show_formulas();
        assert!(!s.show_gridlines() && s.show_formulas());
        assert_eq!(s.revision(), revision + 2);

        s.add_sheet();
        assert!(
            s.show_gridlines() && !s.show_formulas(),
            "a new sheet is plain"
        );
        s.toggle_gridlines();
        s.toggle_gridlines();
        assert!(s.show_gridlines());
    }
}
