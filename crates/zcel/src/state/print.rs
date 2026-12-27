//! How the sheet shown prints: its page setup, its print area from the
//! selection, and manual page breaks at the active cell. As in Excel,
//! none of these is an undoable step; each changes the document.

use std::borrow::Cow;

use zcel_core::print::{MAX_BREAKS, PageSetup, fits_header};
use zcel_core::{CellRange, MAX_COLS, MAX_ROWS, PRINT_AREA_NAME, SheetId};

use super::GridState;

impl GridState {
    /// How the sheet shown prints, but for a print area or titles that a
    /// formula gives, which take working out: [`GridState::print_setup`]
    /// has those too.
    pub fn page_setup(&self) -> &PageSetup {
        self.book.page_setup(self.sheet)
    }

    /// How the sheet shown prints, print area, titles and all, as they are
    /// now where a formula gives them.
    pub fn print_setup(&self) -> Cow<'_, PageSetup> {
        self.book.print_setup(self.sheet)
    }

    /// [`GridState::set_print_setup`] with what was made from
    /// [`GridState::page_setup`]: a print area and titles as that had them
    /// are the ones there are.
    pub fn set_page_setup(&mut self, mut setup: PageSetup) {
        // An entry can change the cells a formula gives.
        if !self.commit() {
            return;
        }
        let (told, now) = (self.page_setup(), self.print_setup());
        if setup.print_area == told.print_area {
            setup.print_area.clone_from(&now.print_area);
        }
        if (setup.title_rows, setup.title_cols) == (told.title_rows, told.title_cols) {
            (setup.title_rows, setup.title_cols) = (now.title_rows, now.title_cols);
        }
        self.set_print_setup(setup);
    }

    /// Changes how the sheet shown prints. The sheets grouped with it
    /// take the whole of its setup, margins and headers too, as in Excel;
    /// each keeps its own print area, titles and page breaks.
    pub fn set_print_setup(&mut self, setup: PageSetup) {
        if !self.commit() {
            return;
        }
        let shown = self.sheet;
        self.set_page_setups(|sheet, own| {
            if sheet == shown {
                return setup.clone();
            }
            let own = own.clone();
            PageSetup {
                print_area: own.print_area,
                title_rows: own.title_rows,
                title_cols: own.title_cols,
                row_breaks: own.row_breaks,
                col_breaks: own.col_breaks,
                pivot_row_breaks: own.pivot_row_breaks,
                pivot_col_breaks: own.pivot_col_breaks,
                ..setup.clone()
            }
        });
    }

    /// Gives the sheet shown and those grouped with it the setup `make`
    /// answers for the sheet and the one it has.
    fn set_page_setups(&mut self, make: impl Fn(SheetId, &PageSetup) -> PageSetup) {
        let mut setups = Vec::new();
        for sheet in self.shown_together() {
            if sheet != self.sheet && self.book.is_chart_sheet(sheet) {
                continue;
            }
            let own = self.book.print_setup(sheet);
            let setup = make(sheet, &own);
            if setup != *own {
                setups.push((sheet, setup));
            }
        }
        if setups.is_empty() || self.refuse_final() {
            return;
        }
        if let Some(reason) = setups
            .iter()
            .find_map(|(sheet, setup)| too_much(self.book.page_setup(*sheet), setup))
        {
            self.refuse(reason);
            return;
        }
        for (sheet, setup) in setups {
            self.book.change_print_setup(sheet, setup);
        }
        self.revision += 1;
    }

    /// Changes the manual page breaks, on every sheet of a group.
    fn edit_page_breaks(&mut self, f: impl Fn(&mut PageSetup)) {
        if !self.commit() {
            return;
        }
        self.set_page_setups(|_, own| {
            let mut setup = own.clone();
            f(&mut setup);
            setup
        });
    }

    fn edit_page_setup(&mut self, f: impl FnOnce(&mut PageSetup)) {
        if !self.commit() {
            return;
        }
        let mut setup = self.print_setup().into_owned();
        f(&mut setup);
        self.set_print_setup(setup);
    }

    /// Has a print area made of a formula give way to `areas`: any choice
    /// of another ends it, one of the same cells too.
    fn replace_print_area_name(&mut self, areas: &[CellRange]) {
        let sheet = self.sheet;
        let named = self.book.name_formula(PRINT_AREA_NAME, Some(sheet));
        if named.is_none() || !self.commit() || self.refuse_final() {
            return;
        }
        if self.book.replace_print_area_name(sheet, areas) {
            self.revision += 1;
        }
    }

    /// Print Area > Set Print Area: the selection is all that prints.
    pub fn set_print_area(&mut self) {
        // Each area selected prints on pages of its own, as in Excel.
        let areas = self.areas();
        self.replace_print_area_name(&areas);
        self.edit_page_setup(|s| s.print_area = areas);
    }

    /// Print Area > Add to Print Area: the selection prints too, on pages
    /// of its own.
    pub fn add_to_print_area(&mut self) {
        let areas = self.areas();
        self.edit_page_setup(|s| {
            for range in areas {
                if !s.print_area.contains(&range) {
                    s.print_area.push(range);
                }
            }
        });
    }

    pub fn clear_print_area(&mut self) {
        self.replace_print_area_name(&[]);
        self.edit_page_setup(|s| s.print_area.clear());
    }

    /// Insert Page Break, as Excel does it: a page starts above the
    /// active cell's row and left of its column; with whole rows (or a
    /// cell in the first column) selected, only above the row, and with
    /// whole columns (or a cell in the first row) only left of the column.
    pub fn insert_page_break(&mut self) {
        let (at, range) = (self.active(), self.selection());
        let (rows, cols) = breaks_at(at, range);
        self.edit_page_breaks(|s| {
            if let Some(row) = rows {
                s.row_breaks.insert(row);
            }
            if let Some(col) = cols {
                s.col_breaks.insert(col);
            }
        });
    }

    /// Remove Page Break: the breaks along the active cell's top and left
    /// edges go.
    pub fn remove_page_break(&mut self) {
        let at = self.active();
        self.edit_page_breaks(|s| {
            s.row_breaks.remove(&at.row);
            s.col_breaks.remove(&at.col);
        });
    }

    /// Reset All Page Breaks: only the automatic ones are left.
    pub fn reset_page_breaks(&mut self) {
        self.edit_page_breaks(|s| {
            s.row_breaks.clear();
            s.col_breaks.clear();
        });
    }
}

const TOO_MANY_BREAKS: &str = "A sheet can have at most 1,024 horizontal and 1,024 vertical page breaks of your own, those before one you drag among them.";

const HEADER_TOO_LONG: &str = "A header or footer can have at most 255 characters, its codes among them. Shorten it and try again.";

/// Why Excel would not open a file with `next`, where that is not so of
/// the setup it takes the place of already.
pub fn too_much(now: &PageSetup, next: &PageSetup) -> Option<&'static str> {
    let more = |now: usize, next: usize| next > MAX_BREAKS && next > now;
    if more(now.row_breaks.len(), next.row_breaks.len())
        || more(now.col_breaks.len(), next.col_breaks.len())
    {
        return Some(TOO_MANY_BREAKS);
    }
    let texts = |setup: &PageSetup| {
        let h = setup.header_footer.clone();
        [
            h.odd_header,
            h.odd_footer,
            h.even_header,
            h.even_footer,
            h.first_header,
            h.first_footer,
        ]
    };
    let (now, next) = (texts(now), texts(next));
    let long = now
        .iter()
        .zip(&next)
        .any(|(a, b)| a != b && !fits_header(b));
    long.then_some(HEADER_TOO_LONG)
}

/// Where Insert Page Break puts breaks for the active cell `at` in the
/// selection `range`: before a row, before a column, or both.
fn breaks_at(at: zcel_core::CellRef, range: CellRange) -> (Option<u32>, Option<u32>) {
    let whole_rows = range.start.col == 0 && range.end.col == MAX_COLS - 1;
    let whole_cols = range.start.row == 0 && range.end.row == MAX_ROWS - 1;
    let row = (at.row > 0 && !whole_cols).then_some(at.row);
    let col = (at.col > 0 && !whole_rows).then_some(at.col);
    (row, col)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{Book, CellRef, Direction};

    fn state() -> GridState {
        GridState::new(Book::new())
    }

    /// Excel 365 opens a file with 1,024 manual breaks of the rows and
    /// not one with 1,025.
    #[test]
    fn a_sheet_has_no_more_breaks_than_excel_opens() {
        let mut s = GridState::new(Book::new());
        let mut setup = s.page_setup().clone();
        setup.row_breaks = (1..=1024).collect();
        s.set_page_setup(setup.clone());
        assert_eq!(s.page_setup().row_breaks.len(), 1024);
        s.select(CellRef::new(5_000, 0), false);
        s.insert_page_break();
        assert!(s.take_refusal().is_some());
        assert_eq!(s.page_setup(), &setup);
        // Columns are counted by themselves, and breaks can still go.
        s.select(CellRef::new(5, 5), false);
        s.insert_page_break();
        assert_eq!(s.page_setup().col_breaks.len(), 1);
        s.remove_page_break();
        assert_eq!(s.page_setup().row_breaks.len(), 1023);
        assert!(s.take_refusal().is_none());
    }

    #[test]
    fn page_setup_changes_the_document() {
        let mut s = state();
        let before = s.revision();
        let mut setup = s.page_setup().clone();
        setup.scale = 80;
        s.set_page_setup(setup.clone());
        assert_eq!(s.page_setup().scale, 80);
        assert!(s.revision() > before);
        let now = s.revision();
        s.set_page_setup(setup);
        assert_eq!(s.revision(), now, "the same setup is no change");
    }

    /// Read from Excel 365: with two of three sheets grouped, printing
    /// the gridlines gave the second the first's margins, paper, scale
    /// and header too, and left it its print area and titles; Insert Page
    /// Break and Remove Page Break went to both.
    #[test]
    fn a_group_prints_as_the_sheet_shown() {
        let mut s = state();
        s.add_sheet();
        s.add_sheet();
        let ids = s.book.sheet_ids();
        let area = CellRange::new(CellRef::new(0, 0), CellRef::new(2, 1));
        let mut own = PageSetup {
            paper: 9,
            print_area: vec![area],
            title_rows: Some((0, 0)),
            ..PageSetup::default()
        };
        own.margins.left = 0.4;
        own.header_footer.odd_header = "&Ctwo".into();
        own.row_breaks.insert(7);
        s.book.set_page_setup(ids[1], own.clone());
        s.book.set_page_setup(ids[2], own.clone());
        s.switch_sheet(ids[0]);
        s.ctrl_click_sheet(ids[1]);
        let mut setup = s.page_setup().clone();
        setup.gridlines = true;
        setup.header_footer.odd_header = "&Cone".into();
        s.set_page_setup(setup.clone());
        assert_eq!(s.page_setup(), &setup);
        let second = s.book.page_setup(ids[1]);
        assert!(second.gridlines);
        assert_eq!(second.header_footer.odd_header, "&Cone");
        assert_eq!((second.paper, second.margins), (1, setup.margins));
        assert_eq!(second.print_area, [area]);
        assert_eq!(second.title_rows, Some((0, 0)));
        assert_eq!(second.row_breaks, own.row_breaks);
        assert_eq!(s.book.page_setup(ids[2]), &own, "not in the group");

        s.select(CellRef::new(4, 0), false);
        s.insert_page_break();
        for sheet in &ids[..2] {
            assert!(s.book.page_setup(*sheet).row_breaks.contains(&4));
        }
        assert!(s.book.page_setup(ids[1]).row_breaks.contains(&7));
        s.remove_page_break();
        for sheet in &ids[..2] {
            assert!(!s.book.page_setup(*sheet).row_breaks.contains(&4));
        }
    }

    #[test]
    fn a_print_area_made_of_a_formula_is_changed_as_excel_changes_it() {
        const GROWING: &str = "OFFSET(Sheet1!$A$1,0,0,COUNTA(Sheet1!$A:$A),2)";
        let named = |formula: &str| {
            let mut s = state();
            for row in 0..5 {
                s.set_cell(CellRef::new(row, 0), "1").unwrap();
            }
            let sheet = s.sheet;
            s.book
                .define_name(PRINT_AREA_NAME, Some(sheet), formula)
                .unwrap();
            s
        };
        let name = |s: &GridState| {
            let formula = s.book.name_formula(PRINT_AREA_NAME, Some(s.sheet));
            formula.map(str::to_owned)
        };
        let shown = |s: &GridState| {
            let setup = s.print_setup().into_owned();
            let areas = setup.print_area.iter().map(ToString::to_string);
            areas.collect::<Vec<_>>().join(",")
        };
        let mut s = named(GROWING);
        assert_eq!(shown(&s), "A1:B5");
        s.select(CellRef::new(3, 0), false);
        s.insert_page_break();
        assert_eq!(
            name(&s).as_deref(),
            Some(GROWING),
            "a break changes nothing"
        );
        // As the ribbon's lists change the setup, which do not know of it.
        let mut setup = s.page_setup().clone();
        setup.scale = 80;
        s.set_page_setup(setup);
        assert_eq!(name(&s).as_deref(), Some("Sheet1!$A$1:$B$5"));
        assert_eq!((shown(&s).as_str(), s.print_setup().scale), ("A1:B5", 80));

        let mut s = named(GROWING);
        s.select(CellRef::new(0, 3), false);
        s.add_to_print_area();
        assert_eq!((shown(&s).as_str(), name(&s)), ("A1:B5,D1", None));

        // What gives no cells goes too, and so does what gives those chosen.
        for formula in [GROWING, "5"] {
            let mut s = named(formula);
            let before = s.revision();
            s.clear_print_area();
            assert_eq!((shown(&s).as_str(), name(&s)), ("", None));
            assert!(s.revision() > before);
            let mut s = named(formula);
            s.select(CellRef::new(0, 0), false);
            s.select(CellRef::new(4, 1), true);
            s.set_print_area();
            assert_eq!((shown(&s).as_str(), name(&s)), ("A1:B5", None));
        }
    }

    #[test]
    fn the_selection_sets_and_adds_to_the_print_area() {
        let mut s = state();
        s.arrow(Direction::Right, true);
        s.arrow(Direction::Down, true);
        s.set_print_area();
        let a1b2 = CellRange::new(CellRef::new(0, 0), CellRef::new(1, 1));
        assert_eq!(s.page_setup().print_area, vec![a1b2]);
        s.arrow(Direction::Down, false);
        s.arrow(Direction::Down, false);
        s.add_to_print_area();
        assert_eq!(s.page_setup().print_area.len(), 2);
        s.clear_print_area();
        assert!(s.page_setup().print_area.is_empty());
    }

    #[test]
    fn page_breaks_go_above_and_left_of_the_active_cell() {
        let mut s = state();
        for _ in 0..3 {
            s.arrow(Direction::Down, false);
        }
        s.arrow(Direction::Right, false);
        s.insert_page_break();
        assert_eq!(s.page_setup().row_breaks, [3].into());
        assert_eq!(s.page_setup().col_breaks, [1].into());
        s.remove_page_break();
        assert!(s.page_setup().row_breaks.is_empty());
        assert!(s.page_setup().col_breaks.is_empty());
        // In the first column, only the row's break.
        s.arrow(Direction::Left, false);
        s.insert_page_break();
        assert_eq!(s.page_setup().row_breaks, [3].into());
        assert!(s.page_setup().col_breaks.is_empty());
        s.reset_page_breaks();
        assert!(s.page_setup().row_breaks.is_empty());
    }

    #[test]
    fn whole_lines_break_on_one_axis() {
        let rows = CellRange::rows_span(4, 5);
        assert_eq!(breaks_at(CellRef::new(4, 3), rows), (Some(4), None));
        let cols = CellRange::columns(2, 2);
        assert_eq!(breaks_at(CellRef::new(0, 2), cols), (None, Some(2)));
    }
}
