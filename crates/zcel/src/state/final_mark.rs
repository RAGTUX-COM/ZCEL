//! Mark as Final: a workbook with the mark (`DocProperties::is_final`,
//! which its file keeps) is read and not changed until someone takes the
//! mark off with Edit Anyway. Every step is refused where protection
//! refuses its own (`push_change`); what changes the book without a step
//! asks [`GridState::refuse_final`] first, how a sheet is shown (its
//! gridlines, headings, formulas and view) among it. Selecting, copying,
//! finding, zooming and freezing panes work, as in Excel.
//!
//! A workbook whose file is digitally signed is read the same way until
//! someone lets go of the signatures, which no file zcel writes can have.

use zcel_core::DocProperties;

use super::{Change, GridState, SizeStep};

pub const FINAL: &str = "This workbook is marked as final, so it can\u{2019}t be changed. Choose \
                         Edit Anyway in the bar above the sheet to change it.";
pub const SIGNED: &str = "This workbook is digitally signed, so it can\u{2019}t be changed. \
                          Choose Edit Anyway in the bar above the sheet to remove the \
                          signatures and change it.";
/// What Excel sets the status property to along with the mark.
const FINAL_STATUS: &str = "Final";

impl GridState {
    /// Whether the workbook is one to read: marked as final, or signed.
    pub fn is_final(&self) -> bool {
        self.book.properties().is_final || self.is_signed()
    }

    /// Whether its file carries digital signatures nobody has let go of.
    pub fn is_signed(&self) -> bool {
        self.book.is_signed()
    }

    /// Lets go of the signatures: whoever asked was told that no file
    /// written from here on has them. The mark comes off too, which is a
    /// step of its own; the signatures cannot be brought back.
    pub fn unsign(&mut self) {
        self.book.set_signed(false);
        if self.is_final() {
            self.set_final(false);
        }
    }

    /// Why the workbook may not be changed, if it may not.
    pub(super) fn final_reason(&self) -> Option<&'static str> {
        match self.is_signed() {
            true => Some(SIGNED),
            false => self.is_final().then_some(FINAL),
        }
    }

    /// Marks the workbook as final, or takes the mark off, with the
    /// status property Excel sets, as one undoable step.
    pub fn set_final(&mut self, is_final: bool) {
        let mut properties: DocProperties = self.book.properties().clone();
        properties.is_final = is_final;
        if is_final {
            FINAL_STATUS.clone_into(&mut properties.status);
        } else if properties.status == FINAL_STATUS {
            properties.status.clear();
        }
        self.set_doc_properties(properties);
    }

    /// Why `change` may not be made to a workbook marked as final, if it
    /// is marked. The step that put the mark on may.
    pub(super) fn final_refusal(&self, change: &Change) -> Option<&'static str> {
        let marks = change.properties.as_ref().is_some_and(|was| !was.is_final);
        let panes = matches!(change.size, Some(SizeStep::Frozen(_)));
        self.final_reason()
            .filter(|_| (!marks || self.is_signed()) && !panes)
    }

    /// Whether the workbook is marked as final; refuses if so.
    pub(super) fn refuse_final(&mut self) -> bool {
        let reason = self.final_reason();
        if let Some(reason) = reason {
            self.refuse(reason);
        }
        reason.is_some()
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Axis, Book};

    use super::*;

    fn marked() -> GridState {
        let mut s = GridState::new(Book::new());
        s.type_text("1");
        assert!(s.commit());
        s.set_final(true);
        s
    }

    #[test]
    fn a_final_workbook_is_not_changed() {
        let mut s = marked();
        assert!(s.is_final());
        assert_eq!(s.book.properties().status, "Final");
        assert_eq!(s.take_refusal(), None);
        let sheet = s.sheet();
        // Typing does not even open an entry.
        s.type_text("2");
        assert!(s.editor().is_none());
        assert_eq!(s.take_refusal().as_deref(), Some(FINAL));
        s.begin_edit();
        assert!(s.editor().is_none());
        s.delete();
        s.add_sheet();
        s.hide_lines(Axis::Rows).unwrap();
        s.set_doc_property(zcel_core::DocProperty::Title, "T");
        let mut page = s.page_setup().clone();
        page.orientation = zcel_core::print::Orientation::Landscape;
        s.set_page_setup(page.clone());
        s.protect_sheet(zcel_core::SheetProtection::default(), "");
        assert_eq!(s.take_refusal().as_deref(), Some(FINAL));
        assert_eq!(s.input(zcel_core::CellRef::new(0, 0)).as_deref(), Some("1"));
        assert_eq!(s.book.sheet_count(), 1);
        assert!(!s.is_row_hidden(0));
        assert_eq!(s.book.properties().title, "");
        assert_ne!(s.page_setup(), &page);
        assert!(s.book.active_protection(sheet).is_none());
    }

    /// Read from Excel with `GetEnabledMso` on a workbook marked as final.
    #[test]
    fn how_a_final_workbook_is_shown_stays_too() {
        use zcel_core::SheetViewMode;
        let mut s = marked();
        let revision = s.revision();
        s.toggle_gridlines();
        s.toggle_headings();
        s.toggle_zeros();
        s.toggle_show_formulas();
        s.toggle_outline_symbols();
        s.toggle_right_to_left();
        s.set_view_mode(SheetViewMode::PageLayout);
        assert_eq!(s.revision(), revision);
        assert_eq!(s.take_refusal().as_deref(), Some(FINAL));
        assert!(s.show_gridlines() && s.show_headings() && s.show_zeros());
        assert!(!s.show_formulas() && s.show_outline_symbols() && !s.right_to_left());
        assert_eq!(s.view_mode(), SheetViewMode::Normal);
        s.set_final(false);
        s.toggle_gridlines();
        assert!(!s.show_gridlines(), "Edit Anyway lets it change");
    }

    #[test]
    fn cells_are_not_inserted_or_deleted_among_the_others() {
        let mut s = GridState::new(Book::new());
        for (cell, input) in [("A1", "1"), ("B1", "2"), ("A2", "3")] {
            s.set_cell(cell.parse().unwrap(), input).unwrap();
        }
        s.set_final(true);
        s.select("A1".parse().unwrap(), false);
        for insert in [false, true] {
            for axis in [Axis::Rows, Axis::Cols] {
                s.shift_cells(insert, axis).unwrap();
                assert_eq!(s.take_refusal().as_deref(), Some(FINAL));
            }
        }
        for (cell, input) in [("A1", "1"), ("B1", "2"), ("A2", "3")] {
            assert_eq!(s.input(cell.parse().unwrap()).as_deref(), Some(input));
        }
    }

    #[test]
    fn the_mark_comes_off_and_undo_takes_it_back() {
        let mut s = marked();
        // The entry before the mark is out of reach until it is off.
        s.undo();
        assert!(!s.is_final());
        assert_eq!(s.book.properties().status, "");
        s.redo();
        assert!(s.is_final());
        s.set_final(false);
        assert!(!s.is_final());
        assert_eq!(s.book.properties().status, "");
        assert_eq!(s.take_refusal(), None);
        s.type_text("2");
        assert!(s.commit());
        s.undo();
        s.undo();
        assert!(s.is_final());
    }

    #[test]
    fn a_signed_workbook_is_not_changed_until_the_signatures_go() {
        let mut book = Book::new();
        book.set_signed(true);
        let mut s = GridState::new(book);
        let first = zcel_core::CellRef::new(0, 0);
        s.type_text("2");
        assert!(s.editor().is_none());
        assert_eq!(s.take_refusal().as_deref(), Some(SIGNED));
        s.set_doc_property(zcel_core::DocProperty::Title, "T");
        s.set_final(true);
        s.add_sheet();
        assert_eq!(s.take_refusal().as_deref(), Some(SIGNED));
        assert_eq!(s.book.properties(), &DocProperties::default());
        assert_eq!(s.book.sheet_count(), 1);
        s.unsign();
        assert!(!s.is_final());
        s.type_text("2");
        assert!(s.commit());
        // Undo does not bring back what the file no longer has.
        s.undo();
        assert_eq!(s.input(first), None);
        assert!(!s.is_signed());
    }

    #[test]
    fn a_workbook_opened_final_undoes_nothing_before_the_mark() {
        let mut s = marked();
        // As a mark made without a step, by a file, would leave it.
        s.undo();
        let mut properties = s.book.properties().clone();
        properties.is_final = true;
        s.book.set_properties(properties);
        s.undo();
        assert_eq!(s.input(zcel_core::CellRef::new(0, 0)).as_deref(), Some("1"));
        assert_eq!(s.take_refusal().as_deref(), Some(FINAL));
    }
}
