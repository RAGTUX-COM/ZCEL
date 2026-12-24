//! What a file remembers of how each sheet was being looked at: the tab's
//! colour, the selected cells and the scroll position, and which sheet was
//! in front. The book holds them for the window to start from and for a
//! save to write back; none of it is content, so none of it is undoable.

use std::collections::HashMap;
use std::sync::Arc;

use super::Book;
use crate::{CellRange, CellRef, Color, Frozen, LineEdit, SheetId};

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

/// The view a sheet is in: Excel's Normal, Page Break Preview and Page
/// Layout, as `sheetView` names them in `view`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SheetViewMode {
    #[default]
    Normal,
    PageBreakPreview,
    PageLayout,
}

impl SheetViewMode {
    /// The `view` attribute of `<sheetView>`.
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::PageBreakPreview => "pageBreakPreview",
            Self::PageLayout => "pageLayout",
        }
    }

    pub fn from_file(name: &str) -> Self {
        match name {
            "pageBreakPreview" => Self::PageBreakPreview,
            "pageLayout" => Self::PageLayout,
            _ => Self::Normal,
        }
    }

    /// The zoom, in percent, Excel gives a sheet the first time it is
    /// in this view: Page Break Preview starts at 60%.
    pub const fn first_zoom(self) -> u16 {
        match self {
            Self::PageBreakPreview => 60,
            Self::Normal | Self::PageLayout => 100,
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
    right_to_left: bool,
    zeros_hidden: bool,
    show_formulas: bool,
    frozen: Frozen,
    zoom: Option<u16>,
    view_mode: SheetViewMode,
    zoom_preview: Option<u16>,
    zoom_layout: Option<u16>,
    split: Option<crate::PaneSplit>,
}

/// Rows or columns inserted or deleted on a sheet, or that undone.
#[derive(Debug, Clone)]
struct LineMove {
    sheet: SheetId,
    edits: Vec<LineEdit>,
    /// The place of the edit this undoes.
    undoes: Option<usize>,
}

/// The edits of lines since the book was opened. Every window's frozen
/// panes move with them, each window having its own: the list is the same
/// in all copies of the book, a copy handed over having more, and what
/// the panes were is the window's.
#[derive(Debug, Clone, Default)]
pub(super) struct LineMoves {
    all: Arc<Vec<LineMove>>,
    /// The frozen panes before each edit that changed them and after it,
    /// by its place.
    frozen: HashMap<usize, (Frozen, Frozen)>,
}

impl LineMoves {
    /// What a window's frozen panes `now` are after the edit at `place`.
    fn follow(&mut self, place: usize, now: Frozen) -> Frozen {
        let edit = &self.all[place];
        if let Some(undone) = edit.undoes
            && let Some((before, after)) = self.frozen.remove(&undone)
            && after == now
        {
            return before;
        }
        let then = edit.edits.iter().fold(now, |f, e| f.after(e));
        if edit.undoes.is_none() && then != now {
            self.frozen.insert(place, (now, then));
        }
        then
    }
}

impl Book {
    /// Moves the frozen panes of `sheet` with `edits` of its lines, and
    /// returns their place for [`Book::lines_undone`].
    pub(super) fn lines_made(&mut self, sheet: SheetId, edits: &[LineEdit]) -> usize {
        self.move_frozen(sheet, edits, None)
    }

    /// Puts the frozen panes back as the edit at `made` found them, now
    /// that `back` undoes it; panes frozen since move with the lines.
    pub(super) fn lines_undone(&mut self, sheet: SheetId, back: &[LineEdit], made: usize) {
        self.move_frozen(sheet, back, Some(made));
    }

    fn move_frozen(&mut self, sheet: SheetId, edits: &[LineEdit], undoes: Option<usize>) -> usize {
        let place = self.line_moves.all.len();
        Arc::make_mut(&mut self.line_moves.all).push(LineMove {
            sheet,
            edits: edits.to_vec(),
            undoes,
        });
        self.follow_line_move(place);
        place
    }

    fn follow_line_move(&mut self, place: usize) {
        let sheet = self.line_moves.all[place].sheet;
        let frozen = self.line_moves.follow(place, self.frozen(sheet));
        if frozen != self.frozen(sheet) {
            self.set_frozen(sheet, frozen);
        }
    }

    fn look(&self, sheet: SheetId) -> Option<Look> {
        self.grid(sheet).map(|g| Look {
            gridlines_hidden: g.gridlines_hidden,
            headings_hidden: g.headings_hidden,
            right_to_left: g.right_to_left,
            zeros_hidden: g.zeros_hidden,
            show_formulas: g.show_formulas,
            frozen: g.frozen,
            zoom: g.zoom,
            view_mode: g.view_mode,
            zoom_preview: g.zoom_preview,
            zoom_layout: g.zoom_layout,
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
            g.right_to_left = look.right_to_left;
            g.zeros_hidden = look.zeros_hidden;
            g.show_formulas = look.show_formulas;
            g.frozen = look.frozen;
            g.zoom = look.zoom;
            g.view_mode = look.view_mode;
            g.zoom_preview = look.zoom_preview;
            g.zoom_layout = look.zoom_layout;
            g.split = look.split;
        }
    }

    /// Shows each sheet as `window` does, another copy of this book:
    /// its gridlines, headings, zeros, formulas, frozen panes, zoom and
    /// split. Its panes move with the rows and columns inserted or deleted
    /// since `window` had the book. A sheet `window` has not got keeps its
    /// own.
    pub fn look_as(&mut self, window: &Book) {
        for sheet in self.sheet_ids() {
            if let Some(look) = window.look(sheet) {
                self.set_look(sheet, look);
            }
        }
        let known = window.line_moves.all.len();
        // A book read again from its file starts anew.
        self.line_moves.frozen = if known <= self.line_moves.all.len() {
            window.line_moves.frozen.clone()
        } else {
            HashMap::new()
        };
        for place in known..self.line_moves.all.len() {
            self.follow_line_move(place);
        }
    }

    /// Shows every sheet as a new one is, which is how Excel's New Window
    /// starts: with gridlines, headings and zeros, nothing frozen or
    /// split, at 100%.
    pub fn look_plain(&mut self) {
        for sheet in self.sheet_ids() {
            self.set_look(sheet, Look::default());
        }
        self.line_moves.frozen.clear();
    }

    /// The view `sheet` is in.
    pub fn view_mode(&self, sheet: SheetId) -> SheetViewMode {
        self.grid(sheet).map(|g| g.view_mode).unwrap_or_default()
    }

    pub fn set_view_mode(&mut self, sheet: SheetId, mode: SheetViewMode) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.view_mode = mode;
        }
    }

    /// How large the sheet's cells were last drawn in the view `mode`, in
    /// percent, when known: each view keeps a zoom of its own, the normal
    /// view's being [`Book::sheet_zoom`].
    pub fn view_zoom(&self, sheet: SheetId, mode: SheetViewMode) -> Option<u16> {
        let grid = self.grid(sheet)?;
        match mode {
            SheetViewMode::Normal => grid.zoom,
            SheetViewMode::PageBreakPreview => grid.zoom_preview,
            SheetViewMode::PageLayout => grid.zoom_layout,
        }
    }

    pub fn set_view_zoom(&mut self, sheet: SheetId, mode: SheetViewMode, percent: Option<u16>) {
        if let Some(grid) = self.grid_mut(sheet) {
            match mode {
                SheetViewMode::Normal => grid.zoom = percent,
                SheetViewMode::PageBreakPreview => grid.zoom_preview = percent,
                SheetViewMode::PageLayout => grid.zoom_layout = percent,
            }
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

    /// The picture repeated behind the sheet's cells, if it has one. It is
    /// for the screen: it is not printed.
    pub fn background(&self, sheet: SheetId) -> Option<&std::sync::Arc<crate::Picture>> {
        self.data(sheet)?.background.as_ref()
    }

    /// Puts a picture behind the sheet's cells, or takes it away, and gives
    /// the one there was.
    pub fn set_background(
        &mut self,
        sheet: SheetId,
        picture: Option<std::sync::Arc<crate::Picture>>,
    ) -> Option<std::sync::Arc<crate::Picture>> {
        let data = self.sheets.iter_mut().find(|s| s.id == sheet)?;
        std::mem::replace(&mut data.background, picture)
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
        // Each window has its own view of a sheet, with that view's zoom.
        two.set_view_mode(first, SheetViewMode::PageBreakPreview);
        two.set_view_zoom(first, SheetViewMode::PageBreakPreview, Some(60));
        assert_eq!(one.view_mode(first), SheetViewMode::Normal);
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
        assert_eq!(handed.view_mode(first), SheetViewMode::PageBreakPreview);
        let preview = handed.view_zoom(first, SheetViewMode::PageBreakPreview);
        assert_eq!(preview, Some(60));
        assert_eq!(
            SheetViewMode::from_file("pageLayout").file_name(),
            "pageLayout"
        );
        assert_eq!(SheetViewMode::from_file("other"), SheetViewMode::Normal);
    }

    #[test]
    fn each_windows_frozen_panes_move_with_the_lines_and_come_back() {
        use crate::Axis;
        let mut one = Book::new();
        let s = one.first_sheet();
        one.set_frozen(s, Frozen::new(5, 0));
        let mut two = one.clone();
        two.look_plain();
        two.set_frozen(s, Frozen::new(3, 2));
        // The book as the window `to` has it once `from` handed it over.
        let hand = |from: &Book, to: &mut Book| {
            let mut book = from.clone();
            book.look_as(to);
            *to = book;
        };
        let rows = |book: &Book| book.frozen(s).rows;
        // What Excel 365 did with two windows on a book.
        let undo = one
            .edit_lines(s, LineEdit::insert(Axis::Rows, 1, 2))
            .unwrap();
        hand(&one, &mut two);
        assert_eq!((rows(&one), two.frozen(s)), (7, Frozen::new(5, 2)));
        // Undone in the other window, each has its own back.
        two.undo_lines(undo);
        hand(&two, &mut one);
        assert_eq!((one.frozen(s), rows(&two)), (Frozen::new(5, 0), 3));
        // Deleting past the frozen rows, which the inverse alone would
        // not freeze again, and with one window's panes gone by it.
        let undo = one
            .edit_lines(s, LineEdit::delete(Axis::Rows, 1, 8))
            .unwrap();
        hand(&one, &mut two);
        assert_eq!((rows(&one), rows(&two)), (1, 1));
        two.set_frozen(s, Frozen::NONE);
        two.undo_lines(undo);
        hand(&two, &mut one);
        assert_eq!((rows(&one), rows(&two)), (5, 0), "unfrozen since");
        // A window opened later has no part in what came before it.
        let undo = one
            .edit_lines(s, LineEdit::delete(Axis::Rows, 0, 9))
            .unwrap();
        let mut late = one.clone();
        late.look_plain();
        late.undo_lines(undo);
        hand(&late, &mut one);
        assert_eq!((rows(&one), rows(&late)), (5, 0));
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
