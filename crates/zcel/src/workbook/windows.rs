//! Several windows on one workbook (Window > New Window). Each window has
//! its own `GridState`, so its own sheet, selection, scroll, split and
//! zoom; the document they share (see `state/shared.rs`) is handed from
//! the window that changed it to the others as soon as it changes, with
//! whether it is saved and to which file. Titles number the windows as
//! Excel does (`Budget.xlsx:1`, `Budget.xlsx:2`); closing one leaves the
//! others, and only the last asks about unsaved changes.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Context, Div, Menu, MenuItem, WeakEntity, actions, prelude::*};

use super::Workbook;

actions!(zcel, [NewWindowOnBook]);

/// The windows open on one workbook, in the order they were opened.
pub(super) type Siblings = Rc<RefCell<Vec<WeakEntity<Workbook>>>>;

/// What the windows share besides the document: whether it is saved,
/// and where.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Saved {
    revision: u64,
    path: Option<std::path::PathBuf>,
    modified: Option<std::time::SystemTime>,
}

/// The Window menu.
pub(super) fn window_menu() -> Menu {
    Menu {
        disabled: false,
        name: "Window".into(),
        items: vec![MenuItem::action("New Window", NewWindowOnBook)],
    }
}

impl Workbook {
    pub(super) fn on_window_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &NewWindowOnBook, _, cx| {
            this.open_sibling(cx);
        }))
    }

    /// The other windows on this book that are still open.
    fn others(&self, cx: &Context<Self>) -> Vec<WeakEntity<Workbook>> {
        let me = cx.entity().downgrade();
        self.siblings
            .as_ref()
            .map(|s| {
                s.borrow()
                    .iter()
                    .filter(|w| **w != me && w.upgrade().is_some())
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `:2` for the second of several windows on a book, nothing for a
    /// book in one window.
    pub(super) fn window_number(&self) -> String {
        let Some(siblings) = &self.siblings else {
            return String::new();
        };
        let open: Vec<_> = siblings
            .borrow()
            .iter()
            .filter_map(|w| w.upgrade())
            .collect();
        if open.len() < 2 {
            return String::new();
        }
        open.iter()
            .position(|e| e.entity_id() == self.entity_id)
            .map_or_else(String::new, |i| format!(":{}", i + 1))
    }

    /// Whether `other` is another window on this book.
    pub(super) fn shares_book_with(&self, other: &Self) -> bool {
        match (&self.siblings, &other.siblings) {
            (Some(ours), Some(theirs)) => Rc::ptr_eq(ours, theirs),
            _ => false,
        }
    }

    /// Whether this is the first open window on its book, which alone
    /// watches the file for changes made elsewhere.
    pub(super) fn leads_siblings(&self) -> bool {
        let Some(siblings) = &self.siblings else {
            return true;
        };
        siblings
            .borrow()
            .iter()
            .filter_map(|w| w.upgrade())
            .next()
            .is_none_or(|e| e.entity_id() == self.entity_id)
    }

    /// Window > New Window: another window on this book, where this one
    /// is.
    pub(super) fn open_sibling(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        self.state.commit();
        let me = cx.entity().downgrade();
        let siblings = self
            .siblings
            .get_or_insert_with(|| Rc::new(RefCell::new(vec![me])))
            .clone();
        let state = self.state.new_view();
        let path = self.path.clone();
        let saved_revision = self.saved_revision;
        let file_modified = self.file_modified;
        let recovery_id = self.recovery_id;
        let stamp = self.state.doc_stamp();
        // Opening draws the new window at once, and its first frame hands
        // the document round, which cannot reach this one mid-update.
        cx.defer(move |cx| {
            super::document::open_window_with(cx, move |cx| {
                let mut wb = Workbook::new(zcel_core::Book::new(), path, None, cx);
                wb.state = state;
                // Start-up checks are the first window's.
                wb.print_ui.started = true;
                wb.saved_revision = saved_revision;
                wb.file_modified = file_modified;
                // The windows keep one recovery copy between them.
                wb.recovery_id = recovery_id;
                wb.autosaved_revision = saved_revision;
                wb.synced = stamp;
                siblings.borrow_mut().push(cx.entity().downgrade());
                wb.siblings = Some(siblings);
                wb
            })
        });
        // The first window's title gains its number.
        cx.notify();
    }

    /// Hands the document to the other windows on the book if it changed
    /// here since it last did, and whether it is saved if that changed.
    pub(super) fn sync_siblings(&mut self, cx: &mut Context<Self>) {
        if self.siblings.is_none() {
            return;
        }
        let stamp = self.state.doc_stamp();
        let saved = Saved {
            revision: self.saved_revision,
            path: self.path.clone(),
            modified: self.file_modified,
        };
        let doc_changed = stamp != self.synced;
        let saved_changed = self.synced_saved.as_ref() != Some(&saved);
        if !doc_changed && !saved_changed {
            return;
        }
        self.synced = stamp;
        self.synced_saved = Some(saved.clone());
        let doc = doc_changed.then(|| self.state.document());
        for other in self.others(cx) {
            let doc = doc.clone();
            let saved = saved.clone();
            let _ = other.update(cx, |wb, cx| {
                if let Some(doc) = doc {
                    wb.state.adopt(doc);
                    wb.synced = wb.state.doc_stamp();
                }
                wb.saved_revision = saved.revision;
                wb.path = saved.path.clone();
                wb.file_modified = saved.modified;
                wb.synced_saved = Some(saved);
                cx.notify();
            });
        }
    }

    /// Takes this window out of its book's windows as it closes. Returns
    /// whether others stay open on the book, so it can close without
    /// asking about unsaved changes, which they still have.
    pub(super) fn leave_siblings(&mut self, cx: &mut Context<Self>) -> bool {
        self.sync_siblings(cx);
        let others = self.others(cx);
        if others.is_empty() {
            return false;
        }
        let me = cx.entity().downgrade();
        if let Some(siblings) = self.siblings.take() {
            siblings.borrow_mut().retain(|w| *w != me);
        }
        // Their titles lose or change their numbers.
        for other in others {
            let _ = other.update(cx, |_, cx| cx.notify());
        }
        true
    }
}
