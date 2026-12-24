//! What a file remembers of how each sheet was being looked at: the tab's
//! colour, the selected cells and the scroll position, and which sheet was
//! in front. The book holds them for the window to start from and for a
//! save to write back; none of it is content, so none of it is undoable.

use super::Book;
use crate::{CellRange, CellRef, Color, Frozen, SheetId};

/// Where a sheet was left: its active cell, selection and the cell at the
/// top left of the scrolling area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SheetView {
    pub active: CellRef,
    pub selection: CellRange,
    pub top_left: CellRef,
}

impl Default for SheetView {
    fn default() -> Self {
        let a1 = CellRef::new(0, 0);
        Self {
            active: a1,
            selection: CellRange::single(a1),
            top_left: a1,
        }
    }
}

/// The settings of a sheet that belong to the window looking at it: two
/// windows on one book each have their own, and a file has them by
/// window (`sheetView`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Look {
    gridlines_hidden: bool,
    headings_hidden: bool,
    zeros_hidden: bool,
    show_formulas: bool,
    frozen: Frozen,
    zoom: Option<u16>,
    split: Option<crate::PaneSplit>,
}

impl Book {
    fn look(&self, sheet: SheetId) -> Option<Look> {
        self.grid(sheet).map(|g| Look {
            gridlines_hidden: g.gridlines_hidden,
            headings_hidden: g.headings_hidden,
            zeros_hidden: g.zeros_hidden,
            show_formulas: g.show_formulas,
            frozen: g.frozen,
            zoom: g.zoom,
            split: g.split,
        })
    }

    /// Gives `sheet` another look. A sheet that has it already stays
    /// shared with the copies of the book.
    fn set_look(&mut self, sheet: SheetId, look: Look) {
        if self.look(sheet).is_none_or(|now| now == look) {
            return;
        }
        if let Some(g) = self.grid_mut(sheet) {
            g.gridlines_hidden = look.gridlines_hidden;
            g.headings_hidden = look.headings_hidden;
            g.zeros_hidden = look.zeros_hidden;
            g.show_formulas = look.show_formulas;
            g.frozen = look.frozen;
            g.zoom = look.zoom;
            g.split = look.split;
        }
    }

    /// Shows each sheet as `window` does, another copy of this book:
    /// its gridlines, headings, zeros, formulas, frozen panes, zoom and
    /// split. A sheet `window` has not got keeps its own.
    pub fn look_as(&mut self, window: &Book) {
        for sheet in self.sheet_ids() {
            if let Some(look) = window.look(sheet) {
                self.set_look(sheet, look);
            }
        }
    }

    /// Shows every sheet as a new one is, which is how Excel's New Window
    /// starts: with gridlines, headings and zeros, nothing frozen or
    /// split, at 100%.
    pub fn look_plain(&mut self) {
        for sheet in self.sheet_ids() {
            self.set_look(sheet, Look::default());
        }
    }

    /// The colour of the sheet's tab, if it has one.
    pub fn tab_color(&self, sheet: SheetId) -> Option<Color> {
        self.data(sheet).and_then(|s| s.tab_color)
    }

    pub fn set_tab_color(&mut self, sheet: SheetId, color: Option<Color>) {
        if let Some(data) = self.sheets.iter_mut().find(|s| s.id == sheet) {
            data.tab_color = color;
        }
    }

    /// Where the sheet was left, if known.
    pub fn sheet_view(&self, sheet: SheetId) -> Option<SheetView> {
        self.data(sheet).and_then(|s| s.view)
    }

    pub fn set_sheet_view(&mut self, sheet: SheetId, view: Option<SheetView>) {
        if let Some(data) = self.sheets.iter_mut().find(|s| s.id == sheet) {
            data.view = view;
        }
    }

    /// Every area selected where the sheet was left, in the order they
    /// were selected, when they were several: the view's own selection
    /// is the one of them that holds the active cell. Empty otherwise.
    pub fn selection_areas(&self, sheet: SheetId) -> &[CellRange] {
        self.data(sheet).map_or(&[], |s| &s.view_areas)
    }

    pub fn set_selection_areas(&mut self, sheet: SheetId, areas: Vec<CellRange>) {
        if let Some(data) = self.sheets.iter_mut().find(|s| s.id == sheet) {
            data.view_areas = if areas.len() > 1 { areas } else { Vec::new() };
        }
    }

    /// How the sheet's view was split into panes, if it was.
    pub fn sheet_split(&self, sheet: SheetId) -> Option<crate::PaneSplit> {
        self.grid(sheet).and_then(|g| g.split)
    }

    pub fn set_sheet_split(&mut self, sheet: SheetId, split: Option<crate::PaneSplit>) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.split = split;
        }
    }

    /// The sheet that was in front, if known and still there.
    pub fn active_sheet(&self) -> Option<SheetId> {
        self.active_sheet.filter(|s| self.contains_sheet(*s))
    }

    pub fn set_active_sheet(&mut self, sheet: Option<SheetId>) {
        self.active_sheet = sheet;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_window_keeps_how_it_shows_a_sheet() {
        let mut one = Book::new();
        let first = one.first_sheet();
        one.set_show_gridlines(first, false);
        one.set_frozen(first, Frozen::new(2, 1));
        one.set_sheet_zoom(first, Some(70));
        let mut two = one.clone();
        two.look_plain();
        assert!(two.show_gridlines(first));
        assert_eq!(two.frozen(first), Frozen::NONE);
        assert_eq!(two.sheet_zoom(first), None);
        two.set_show_headings(first, false);
        // The first window adds a sheet, and hands its book over.
        let added = one.add_sheet(None, None).unwrap();
        one.set_show_zeros(added, false);
        let mut handed = one.clone();
        handed.look_as(&two);
        assert!(handed.show_gridlines(first));
        assert!(!handed.show_headings(first));
        assert_eq!(handed.frozen(first), Frozen::NONE);
        assert!(!handed.show_zeros(added));
        assert!(!one.show_gridlines(first));
    }

    #[test]
    fn views_and_tab_colours_belong_to_their_sheets() {
        let mut book = Book::new();
        let first = book.first_sheet();
        let second = book.add_sheet(None, None).unwrap();
        assert_eq!(book.tab_color(first), None);
        assert_eq!(book.sheet_view(first), None);
        assert_eq!(book.active_sheet(), None);

        let b2 = CellRef::new(1, 1);
        let view = SheetView {
            active: b2,
            selection: CellRange::new(b2, CellRef::new(3, 2)),
            top_left: CellRef::new(1, 0),
        };
        book.set_tab_color(second, Some(Color::rgb(0xFF9900)));
        book.set_sheet_view(second, Some(view));
        book.set_active_sheet(Some(second));
        assert_eq!(book.tab_color(second), Some(Color::rgb(0xFF9900)));
        assert_eq!(book.sheet_view(second), Some(view));
        assert_eq!(book.active_sheet(), Some(second));
        // Renaming keeps them; deleting the sheet forgets it was in front.
        book.rename_sheet(second, "Data").unwrap();
        assert_eq!(book.tab_color(second), Some(Color::rgb(0xFF9900)));
        book.remove_sheet(second).unwrap();
        assert_eq!(book.active_sheet(), None);
        assert_eq!(SheetView::default().active, CellRef::new(0, 0));
    }
}
