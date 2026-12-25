//! Sheet view settings besides panes: gridlines, headings, zeros and Show
//! Formulas. Like a split they are stored per sheet in the book and saved with the file;
//! toggling one marks the document changed and is not an undo step.

use zcel_core::{SheetId, SheetViewMode};

use super::GridState;

impl GridState {
    /// The view the sheet shown is drawn in.
    pub fn view_mode(&self) -> SheetViewMode {
        self.view_mode_of(self.sheet)
    }

    /// The view this window draws `sheet` in: the book's.
    pub(super) fn view_mode_of(&self, sheet: SheetId) -> SheetViewMode {
        self.book.view_mode(sheet)
    }

    /// Whether the sheet shown is drawn as its pages, with their breaks
    /// to drag.
    pub fn in_break_preview(&self) -> bool {
        self.view_mode() == SheetViewMode::PageBreakPreview && !self.on_chart_sheet()
    }

    /// Puts the sheet shown, and every sheet grouped with it, in the view
    /// `mode`, at the zoom it last had there: each view keeps its own,
    /// and Page Break Preview starts at 60%, as in Excel. Like the other
    /// settings of a view it is this window's, saved with the file, and
    /// no step to undo.
    pub fn set_view_mode(&mut self, mode: SheetViewMode) {
        if !self.commit() {
            return;
        }
        // Excel keeps a workbook marked as final to the view it has, but
        // for going back to Normal.
        if mode != SheetViewMode::Normal && self.refuse_final() {
            return;
        }
        let sheets = self.shown_together();
        let mut changed = false;
        for sheet in sheets {
            if self.book.view_mode(sheet) == mode || self.book.is_chart_sheet(sheet) {
                continue;
            }
            // The zoom the sheet has now stays with the view it leaves.
            let was = self.view_mode_of(sheet);
            if let Some(zoom) = self.zooms.remove(&sheet) {
                let percent = (zoom * 100.).round() as u16;
                self.book.set_view_zoom(sheet, was, Some(percent));
            }
            self.book.set_view_mode(sheet, mode);
            // Page Layout view has no panes: entering it unfreezes them,
            // as Excel does once it has asked.
            if mode == SheetViewMode::PageLayout {
                self.book.set_frozen(sheet, zcel_core::Frozen::NONE);
            }
            changed = true;
        }
        if !changed {
            return;
        }
        if mode == SheetViewMode::PageLayout {
            // Nor is it split, on any of the sheets.
            self.remove_split();
            for sheet in self.shown_together() {
                if self.book.is_chart_sheet(sheet) {
                    continue;
                }
                self.book.set_sheet_split(sheet, None);
                if let Some(view) = self.views.get_mut(&sheet) {
                    view.split = None;
                }
            }
        }
        self.revision += 1;
        self.origin = self.clamp_origin(self.origin);
        self.scroll_into_view(self.active);
        let zoom = self.zoom_of(self.sheet);
        if zoom != self.zoom {
            self.zoom = zoom;
            self.fitted.clear();
            self.origin = self.clamp_origin(self.origin);
        }
    }

    /// The sheet shown and those grouped with it, which Excel shows one
    /// way.
    pub(super) fn shown_together(&self) -> Vec<SheetId> {
        let mut sheets = self.grouped_sheets();
        if sheets.is_empty() {
            sheets.push(self.sheet);
        }
        sheets
    }

    /// Whether the current sheet draws gridlines between its cells.
    pub fn show_gridlines(&self) -> bool {
        self.book.show_gridlines(self.sheet)
    }

    /// Shows or hides the gridlines, on every sheet of a group what the
    /// sheet shown now does, as Excel does; so do the headings and the
    /// formulas.
    pub fn toggle_gridlines(&mut self) {
        if !self.commit() || self.refuse_final() {
            return;
        }
        let show = !self.show_gridlines();
        for sheet in self.shown_together() {
            self.book.set_show_gridlines(sheet, show);
        }
        self.revision += 1;
    }

    /// Whether the current sheet shows what was typed into each cell (so
    /// formulas rather than their results) in place of values.
    pub fn show_formulas(&self) -> bool {
        self.book.show_formulas(self.sheet)
    }

    pub fn toggle_show_formulas(&mut self) {
        if !self.commit() || self.refuse_final() {
            return;
        }
        let show = !self.show_formulas();
        for sheet in self.shown_together() {
            self.book.set_show_formulas(sheet, show);
        }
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
        if !self.commit() || self.refuse_final() {
            return;
        }
        let show = !self.show_headings();
        for sheet in self.shown_together() {
            self.book.set_show_headings(sheet, show);
        }
        self.revision += 1;
    }

    /// Whether the current sheet shows a zero in cells that have one.
    pub fn show_zeros(&self) -> bool {
        self.book.show_zeros(self.sheet)
    }

    pub fn toggle_zeros(&mut self) {
        if !self.commit() || self.refuse_final() {
            return;
        }
        let show = !self.show_zeros();
        for sheet in self.shown_together() {
            self.book.set_show_zeros(sheet, show);
        }
        self.revision += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{Book, CellRef};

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
    fn a_final_workbook_keeps_how_its_sheets_are_shown() {
        let mut s = GridState::new(Book::new());
        s.set_final(true);
        let revision = s.revision();
        let commands: [fn(&mut GridState); 7] = [
            |s| s.toggle_gridlines(),
            |s| s.toggle_headings(),
            |s| s.toggle_show_formulas(),
            |s| s.toggle_zeros(),
            |s| s.toggle_right_to_left(),
            |s| s.set_view_mode(SheetViewMode::PageLayout),
            |s| s.set_view_mode(SheetViewMode::PageBreakPreview),
        ];
        for command in commands {
            command(&mut s);
            assert!(s.take_refusal().is_some());
        }
        assert_eq!(s.revision(), revision);
        assert_eq!(s.view_mode(), SheetViewMode::Normal);
    }

    /// Read from Excel 365 with two of three sheets grouped: View >
    /// Gridlines and Headings and Show Formulas changed both.
    #[test]
    fn view_toggles_go_to_every_sheet_of_a_group() {
        let mut s = GridState::new(Book::new());
        s.add_sheet();
        s.add_sheet();
        let ids = s.book.sheet_ids();
        s.switch_sheet(ids[0]);
        s.ctrl_click_sheet(ids[1]);
        s.toggle_gridlines();
        s.toggle_headings();
        s.toggle_show_formulas();
        for (sheet, plain) in [(ids[0], false), (ids[1], false), (ids[2], true)] {
            assert_eq!(s.book.show_gridlines(sheet), plain);
            assert_eq!(s.book.show_headings(sheet), plain);
            assert_eq!(s.book.show_formulas(sheet), !plain);
        }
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

    /// What Excel 365 did with `Window.View` and `Window.Zoom`: the
    /// normal view at 120%, Page Break Preview first at 60% and then set
    /// to 75%, the normal view at 120% again; and a view set with sheets
    /// grouped is every grouped sheet's.
    #[test]
    fn each_view_keeps_its_zoom_and_a_group_changes_view_together() {
        use zcel_core::SheetViewMode as Mode;
        let mut book = Book::new();
        let first = book.first_sheet();
        let second = book.add_sheet(None, None).unwrap();
        let third = book.add_sheet(None, None).unwrap();
        let mut s = GridState::new(book);
        s.set_zoom(1.2);
        let revision = s.revision();
        s.set_view_mode(Mode::PageBreakPreview);
        assert!(s.in_break_preview());
        assert_eq!(s.zoom(), 0.6);
        assert!(s.revision() > revision, "the file has another view to keep");
        s.set_zoom(0.75);
        s.set_view_mode(Mode::Normal);
        assert_eq!((s.view_mode(), s.zoom()), (Mode::Normal, 1.2));
        s.set_view_mode(Mode::PageBreakPreview);
        assert_eq!(s.zoom(), 0.75);
        // A second window has its own view of the sheet.
        let mut other = s.new_view();
        assert_eq!((other.view_mode(), other.zoom()), (Mode::Normal, 1.));
        other.adopt(s.document());
        assert_eq!(other.view_mode(), Mode::Normal);
        s.adopt(other.document());
        assert_eq!(s.view_mode(), Mode::PageBreakPreview);
        // A save writes each view's zoom.
        s.store_views();
        assert_eq!(s.book.view_zoom(first, Mode::Normal), Some(120));
        assert_eq!(s.book.view_zoom(first, Mode::PageBreakPreview), Some(75));
        // Two sheets grouped go into the view together, and take a zoom
        // together; the third stays.
        s.switch_sheet(second);
        s.shift_click_sheet(third);
        s.set_view_mode(Mode::PageBreakPreview);
        s.set_zoom(0.85);
        s.ungroup_sheets();
        s.switch_sheet(third);
        assert_eq!((s.view_mode(), s.zoom()), (Mode::PageBreakPreview, 0.85));
        s.switch_sheet(second);
        assert_eq!((s.view_mode(), s.zoom()), (Mode::PageBreakPreview, 0.85));
        s.switch_sheet(first);
        assert_eq!(s.zoom(), 0.75);
    }

    #[test]
    fn a_sheet_a_file_has_in_page_layout_view_is_shown_in_it_at_its_zoom() {
        use zcel_core::SheetViewMode as Mode;
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_view_mode(sheet, Mode::PageLayout);
        book.set_view_zoom(sheet, Mode::PageLayout, Some(90));
        book.set_sheet_zoom(sheet, Some(130));
        let mut s = GridState::new(book);
        assert_eq!((s.view_mode(), s.zoom()), (Mode::PageLayout, 0.9));
        assert!(s.in_page_layout());
        s.store_views();
        assert_eq!(s.book.view_mode(sheet), Mode::PageLayout);
        assert_eq!(s.book.view_zoom(sheet, Mode::PageLayout), Some(90));
    }

    #[test]
    fn entering_page_layout_view_unfreezes_the_panes_and_starts_at_100_percent() {
        use zcel_core::SheetViewMode as Mode;
        let mut s = GridState::new(Book::new());
        s.set_viewport(400., 640.);
        s.select(CellRef::new(2, 2), false);
        s.freeze_panes().unwrap();
        s.set_zoom(0.8);
        s.set_view_mode(Mode::PageLayout);
        assert!(s.frozen().is_none());
        assert_eq!(s.zoom(), 1.);
        // Nothing freezes or splits while in it.
        s.freeze_panes().unwrap();
        s.split_view();
        assert!(s.frozen().is_none() && s.split().is_none());
        s.set_view_mode(Mode::Normal);
        assert_eq!(s.zoom(), 0.8);
        assert!(s.frozen().is_none(), "the panes stay unfrozen");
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
