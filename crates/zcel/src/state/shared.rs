//! One workbook in several windows (Window > New Window). Each window has
//! a `GridState` of its own, because a `GridState` is both the document
//! and one view of it: the sheet shown, the selection, scroll, split,
//! zoom and any entry being typed are the window's. What makes the
//! document (the book, the undo and redo history, the revision that says
//! whether it is saved, the range marked for copying and the fill lists)
//! is handed from the window that changed it to the others whenever it
//! changes, as a [`Document`].
//!
//! Handing it over is cheap: the book is copy-on-write (its cells are in
//! shared pages, so a copy shares them until one is written) and the
//! history is a list of shared steps. The windows' views are left as they
//! are, except where the change took away what a view was on.

use std::rc::Rc;

use zcel_core::{Book, CellRef};

use super::clipboard::Clip;
use super::{Change, GridState};

/// The undo or redo steps of a document, shared between its windows: a
/// step is copied only when a window changes one that another still has.
/// The oldest go when there are too many; a step's place counts them, so
/// that a place noted before a command stands for the same step after it.
#[derive(Debug, Clone, Default)]
pub(super) struct History {
    steps: Vec<Rc<Change>>,
    /// How many of the oldest have gone.
    gone: usize,
}

impl History {
    pub(super) fn push(&mut self, change: Change) {
        self.steps.push(Rc::new(change));
    }

    pub(super) fn pop(&mut self) -> Option<Change> {
        self.steps
            .pop()
            .map(|c| Rc::try_unwrap(c).unwrap_or_else(|c| (*c).clone()))
    }

    /// The place the next step takes, those gone counted.
    pub(super) fn len(&self) -> usize {
        self.gone + self.steps.len()
    }

    /// How many steps there are to undo.
    pub(super) fn kept(&self) -> usize {
        self.steps.len()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    pub(super) fn last_mut(&mut self) -> Option<&mut Change> {
        self.steps.last_mut().map(Rc::make_mut)
    }

    /// The step at `at`, or the last when those after it were folded
    /// into one; none when it has gone.
    pub(super) fn get_mut(&mut self, at: usize) -> Option<&mut Change> {
        let last = self.steps.len().checked_sub(1)?;
        let at = at.checked_sub(self.gone)?;
        self.steps.get_mut(at.min(last)).map(Rc::make_mut)
    }

    pub(super) fn retain(&mut self, keep: impl Fn(&Change) -> bool) {
        self.steps.retain(|c| keep(c));
    }

    /// Lets the oldest steps go until `most` are left.
    pub(super) fn trim(&mut self, most: usize) {
        let excess = self.steps.len().saturating_sub(most);
        self.steps.drain(..excess);
        self.gone += excess;
    }

    pub(super) fn clear(&mut self) {
        self.steps.clear();
    }

    /// The steps from `at` on, taken off.
    pub(super) fn split_off(&mut self, at: usize) -> Vec<Change> {
        self.steps
            .split_off(at.saturating_sub(self.gone).min(self.steps.len()))
            .into_iter()
            .map(|c| Rc::try_unwrap(c).unwrap_or_else(|c| (*c).clone()))
            .collect()
    }
}

/// What a workbook's windows share, as one of them has it now.
#[derive(Debug, Clone)]
pub struct Document {
    book: Book,
    undo: History,
    redo: History,
    revision: u64,
    clip: Option<Clip>,
    custom_lists: Vec<Vec<String>>,
}

impl GridState {
    /// What changes when the document does: its revision and the depth of
    /// its history, and whether cells are marked for copying.
    pub fn doc_stamp(&self) -> (u64, usize, usize, bool) {
        (
            self.revision,
            self.undo.len(),
            self.redo.len(),
            self.clip.is_some(),
        )
    }

    /// The document as this window has it, to hand to the others.
    pub fn document(&self) -> Document {
        Document {
            book: self.book.clone(),
            undo: self.undo.clone(),
            redo: self.redo.clone(),
            revision: self.revision,
            clip: self.clip.clone(),
            custom_lists: self.custom_lists.clone(),
        }
    }

    /// Takes up `doc`, which another window changed, keeping this
    /// window's view of it, whether it shows gridlines, headings, zeros
    /// and formulas and what it has frozen included: a sheet that has gone
    /// is left for the nearest one there is, and an entry on it is
    /// dropped.
    pub fn adopt(&mut self, doc: Document) {
        let mut book = doc.book;
        book.look_as(&self.book);
        self.book = book;
        self.undo = doc.undo;
        self.redo = doc.redo;
        self.revision = doc.revision;
        self.clip = doc.clip;
        self.custom_lists = doc.custom_lists;
        self.views
            .retain(|sheet, _| self.book.contains_sheet(*sheet));
        self.fitted
            .retain(|sheet, _| self.book.contains_sheet(*sheet));
        let shown = self.book.contains_sheet(self.sheet)
            && self.book.sheet_visibility(self.sheet) == zcel_core::SheetVisibility::Visible;
        if !shown {
            self.editor = None;
            let next = self.book.first_visible_sheet();
            self.sheet = next;
            self.take_zoom();
            let a1 = CellRef::new(0, 0);
            let view = self.views.get(&next);
            self.active = view.map_or(a1, |v| v.active);
            self.anchor = view.map_or(a1, |v| v.anchor);
            self.extent = view.map_or(a1, |v| v.extent);
            self.origin = view.map_or(a1, |v| v.origin);
            self.split = view.and_then(|v| v.split);
            self.pane = zcel_core::PaneId::BottomRight;
            let (h, w) = self.full_view;
            self.set_full_view(h, w);
        }
        self.origin = self.clamp_origin(self.origin);
        self.drawing = None;
    }

    /// A second view of this window's document, as Window > New Window
    /// opens it: on the same sheet but, as in Excel, from A1 at 100%,
    /// with nothing frozen, split or hidden from view.
    pub fn new_view(&self) -> GridState {
        let mut document = self.document();
        document.book.look_plain();
        let mut other = GridState::new(document.book.clone());
        other.adopt(document);
        other.digit_width = self.digit_width;
        other.full_view = self.full_view;
        other.zooms.clear();
        other.views.clear();
        other.split = None;
        let a1 = CellRef::new(0, 0);
        other.restore(super::View {
            sheet: self.sheet,
            active: a1,
            anchor: a1,
            extent: a1,
            origin: a1,
            split: None,
            pane: zcel_core::PaneId::BottomRight,
            areas: None,
        });
        other
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::Direction;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    #[test]
    fn an_edit_in_one_window_shows_in_the_other_with_its_undo() {
        let mut one = GridState::new(Book::new());
        one.set_viewport(400., 600.);
        one.select(at("B2"), false);
        let mut two = one.new_view();
        assert_eq!(two.active(), at("A1"), "the new window starts at the top");
        two.select(at("D9"), false);

        one.type_text("42");
        one.confirm(true);
        two.adopt(one.document());
        assert_eq!(two.display(at("B2")).as_deref(), Some("42"));
        assert_eq!(two.active(), at("D9"), "the second window's view stays");
        assert_eq!(two.revision(), one.revision());

        // Undo in the second window undoes the first window's edit.
        two.undo();
        one.adopt(two.document());
        assert_eq!(one.display(at("B2")), None);
        one.redo();
        two.adopt(one.document());
        assert_eq!(two.display(at("B2")).as_deref(), Some("42"));
    }

    #[test]
    fn a_new_window_starts_plain_and_each_keeps_its_own_look() {
        let mut one = GridState::new(Book::new());
        one.set_viewport(400., 600.);
        one.set_zoom(0.7);
        one.toggle_gridlines();
        one.select(at("B3"), false);
        one.freeze_panes().unwrap();
        let mut two = one.new_view();
        assert_eq!(two.zoom(), 1.);
        assert!(two.show_gridlines());
        assert!(two.book.frozen(two.sheet()).is_none());

        two.toggle_headings();
        one.adopt(two.document());
        assert!(one.show_headings() && !one.show_gridlines());
        assert_eq!(one.zoom(), 0.7);
        assert!(!one.book.frozen(one.sheet()).is_none());
        one.toggle_zeros();
        two.adopt(one.document());
        assert!(!two.show_headings() && two.show_gridlines() && two.show_zeros());
    }

    #[test]
    fn a_window_on_a_deleted_sheet_moves_to_another() {
        let mut one = GridState::new(Book::new());
        one.add_sheet();
        let added = one.sheet();
        let mut two = one.new_view();
        assert_eq!(two.sheet(), added);
        one.remove_sheet().unwrap();
        two.adopt(one.document());
        assert_ne!(two.sheet(), added);
        two.arrow(Direction::Down, false);
        assert_eq!(two.active(), at("A2"));
    }

    #[test]
    fn shared_history_copies_a_step_only_when_one_window_changes_it() {
        let mut one = GridState::new(Book::new());
        one.type_text("x");
        one.confirm(true);
        let two = one.new_view();
        assert!(Rc::ptr_eq(&one.undo.steps[0], &two.undo.steps[0]));
    }
}
