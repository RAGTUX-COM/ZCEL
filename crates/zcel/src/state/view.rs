//! Sheet view settings besides panes: gridlines, headings, zeros and Show
//! Formulas. Like a split they are stored per sheet in the book and saved with the file;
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
        // Every column is another width now.
        self.resizes += 1;
        self.origin = self.clamp_origin(self.origin);
    }

    /// How many times its width a column is drawn: twice while the sheet
    /// shows formulas, as Excel 365 draws it (`Range.Width` is twice what
    /// it was for every width tried, and `ColumnWidth` stays). The widths
    /// kept in the book and the file do not change.
    pub(super) fn formula_widening(&self) -> f32 {
        self.book.formula_widening(self.sheet)
    }

    /// Whether the current sheet shows its row numbers and column letters.
    pub fn show_headings(&self) -> bool {
        self.book.show_headings(self.sheet)
    }

    pub fn toggle_headings(&mut self) {
        if !self.commit() {
            return;
        }
        let show = !self.show_headings();
        self.book.set_show_headings(self.sheet, show);
        self.revision += 1;
    }

    /// Whether the current sheet shows a zero in cells that have one.
    pub fn show_zeros(&self) -> bool {
        self.book.show_zeros(self.sheet)
    }

    pub fn toggle_zeros(&mut self) {
        if !self.commit() {
            return;
        }
        let show = !self.show_zeros();
        self.book.set_show_zeros(self.sheet, show);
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

    fn at(s: &str) -> zcel_core::CellRef {
        s.parse().unwrap()
    }

    /// The cells and formats tried in Excel 365 with "Show a zero in
    /// cells that have zero value" off, and what `Range.Text` gave.
    #[test]
    fn zeros_hide_as_excel_hides_them() {
        let mut s = GridState::new(Book::new());
        let sheet = s.sheet();
        let cases = [
            ("0", None, "0", ""),
            ("0", Some("0.00"), "0.00", ""),
            ("0.3", Some("0"), "0", "0"),
            ("0", Some("0;-0;\"zero\""), "zero", "zero"),
            ("=1-1", None, "0", ""),
            ("FALSE", None, "FALSE", "FALSE"),
            ("=Z1&\"0\"", None, "0", "0"),
            ("0", Some("@"), "0", ""),
            ("0", Some("\"x\"0"), "x0", ""),
            ("0", Some("0%"), "0%", ""),
            ("-0.001", Some("0.0"), "0.0", "0.0"),
            ("0", Some("[=0]\"none\";0"), "none", ""),
        ];
        for (row, (input, format, _, _)) in cases.iter().enumerate() {
            let cell = zcel_core::CellRef::new(row as u32, 0);
            s.book.set_input(sheet, cell, input).unwrap();
            if let Some(code) = format {
                let format = zcel_core::NumberFormat::new(*code);
                s.book.set_cell_format(sheet, cell, Some(format));
            }
        }
        let shown = |s: &GridState| -> Vec<String> {
            (0..cases.len() as u32)
                .map(|row| s.display(zcel_core::CellRef::new(row, 0)).unwrap())
                .collect()
        };
        assert_eq!(shown(&s), cases.map(|c| c.2));
        s.toggle_zeros();
        assert_eq!(shown(&s), cases.map(|c| c.3));
        assert_eq!(s.input(at("A1")).as_deref(), Some("0"), "the bar shows it");
    }

    #[test]
    fn a_sheet_without_headings_gives_their_room_to_the_cells() {
        let mut s = GridState::new(Book::new());
        assert!(s.header_width() > 0. && s.header_height() > 0.);
        s.toggle_headings();
        assert_eq!((s.header_width(), s.header_height()), (0., 0.));
        s.add_sheet();
        assert!(s.header_width() > 0., "each sheet has its own");
    }

    #[test]
    fn each_sheet_has_its_zoom_and_a_save_takes_it() {
        let mut book = Book::new();
        let first = book.first_sheet();
        let second = book.add_sheet(None, None).unwrap();
        book.set_sheet_zoom(second, Some(70));
        let mut s = GridState::new(book);
        assert_eq!(s.zoom(), 1.);
        s.set_zoom(1.5);
        s.switch_sheet(second);
        assert_eq!(s.zoom(), 0.7, "the file's");
        // A second window has the same, and then its own.
        let mut other = s.new_view();
        other.set_zoom(2.);
        s.adopt(other.document());
        assert_eq!((s.zoom(), other.zoom()), (0.7, 2.));
        s.switch_sheet(first);
        assert_eq!(s.zoom(), 1.5);
        s.store_views();
        assert_eq!(s.book.sheet_zoom(first), Some(150));
        assert_eq!(s.book.sheet_zoom(second), Some(70));
        s.set_zoom(0.01);
        assert_eq!(s.zoom(), 0.1, "Excel's least");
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
