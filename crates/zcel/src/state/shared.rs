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
#[derive(Debug, Clone, Default)]
pub(super) struct History(Vec<Rc<Change>>);

impl History {
    pub(super) fn push(&mut self, change: Change) {
        self.0.push(Rc::new(change));
    }

    pub(super) fn pop(&mut self) -> Option<Change> {
        self.0
            .pop()
            .map(|c| Rc::try_unwrap(c).unwrap_or_else(|c| (*c).clone()))
    }

    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    #[allow(dead_code)]
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn last_mut(&mut self) -> Option<&mut Change> {
        self.0.last_mut().map(Rc::make_mut)
    }

    /// The step at `at`, or the last when those after it were folded
    /// into one.
    pub(super) fn get_mut(&mut self, at: usize) -> Option<&mut Change> {
        let last = self.0.len().checked_sub(1)?;
        self.0.get_mut(at.min(last)).map(Rc::make_mut)
    }

    pub(super) fn retain(&mut self, keep: impl Fn(&Change) -> bool) {
        self.0.retain(|c| keep(c));
    }

    pub(super) fn drain(&mut self, range: std::ops::RangeTo<usize>) {
        self.0.drain(range);
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    /// The steps from `at` on, taken off.
    pub(super) fn split_off(&mut self, at: usize) -> Vec<Change> {
        self.0
            .split_off(at)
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
    /// window's view of it: a sheet that has gone is left for the nearest
    /// one there is, and an entry on it is dropped.
    pub fn adopt(&mut self, doc: Document) {
        self.book = doc.book;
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
            let view = self.views.get(&next).copied();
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

    /// A second view of this window's document, on the same sheet with
    /// the same selection, scroll, split and zoom, as Window > New Window
    /// opens it.
    pub fn new_view(&self) -> GridState {
        let mut other = GridState::new(self.book.clone());
        other.adopt(self.document());
        other.zoom = self.zoom;
        other.zooms = self.zooms.clone();
        other.digit_width = self.digit_width;
        other.full_view = self.full_view;
        other.views = self.views.clone();
        other.views.insert(self.sheet, self.view());
        let view = self.view();
        other.sheet = self.sheet;
        // `restore` keeps the panes of the sheet already shown; start
        // from none so the view's own are taken up.
        other.split = None;
        other.restore(view);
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
        assert_eq!(
            two.active(),
            at("B2"),
            "the new window starts where the first is"
        );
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
        assert!(Rc::ptr_eq(&one.undo.0[0], &two.undo.0[0]));
    }
}
