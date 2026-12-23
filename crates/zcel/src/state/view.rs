//! Sheet view settings besides panes: gridlines and Show Formulas. Like a
//! split they are stored per sheet in the book and saved with the file;
//! toggling one marks the document changed and is not an undo step.

use zcel_core::SheetId;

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
        // Every column is another width now.
        self.resizes += 1;
        self.origin = self.clamp_origin(self.origin);
    }

    /// How many times its width a column is drawn: twice while the sheet
    /// shows formulas, as Excel 365 draws it (`Range.Width` is twice what
    /// it was for every width tried, and `ColumnWidth` stays). The widths
    /// kept in the book and the file do not change.
    pub(super) fn formula_widening(&self) -> f32 {
        self.formula_widening_on(self.sheet)
    }

    /// [`GridState::formula_widening`] of any sheet.
    pub(super) fn formula_widening_on(&self, sheet: SheetId) -> f32 {
        if self.book.show_formulas(sheet) {
            2.
        } else {
            1.
        }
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

    #[test]
    fn show_formulas_draws_every_column_twice_as_wide() {
        let mut s = GridState::new(Book::new());
        s.set_col_width(1, 150.);
        let default = s.default_col_width();
        let kept = s.book.col_width(s.sheet(), 1);
        s.toggle_show_formulas();
        assert_eq!(s.default_col_width(), 2. * default);
        assert_eq!(s.col_width(1), 300.);
        assert_eq!(s.col_span(0, 2), 2. * default + 300.);
        // The book's widths are as they were.
        assert_eq!(s.book.col_width(s.sheet(), 1), kept);
        // A column dragged to a width is kept at half of it, and one
        // dragged to the default's width has no width of its own.
        s.set_col_width(2, 400.);
        s.set_col_width(1, 2. * default);
        assert_eq!(s.col_width(2), 400.);
        assert_eq!(s.book.col_width(s.sheet(), 1), None);
        s.toggle_show_formulas();
        assert_eq!(s.col_width(2), 200.);
        assert_eq!(s.col_width(1), default);
        assert_eq!(s.default_col_width(), default);
        // Another sheet is not widened by this one.
        s.toggle_show_formulas();
        s.add_sheet();
        assert_eq!(s.default_col_width(), default);
    }
}
