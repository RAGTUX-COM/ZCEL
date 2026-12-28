//! Several windows on one workbook (Window > New Window). Each window has
//! its own `GridState`, so its own sheet, selection, scroll, split, zoom
//! and settings of the view (gridlines, headings, zeros, frozen panes); the document they share (see `state/shared.rs`) is handed from
//! the window that changed it to the others as soon as it changes, with
//! whether it is saved and to which file. Titles number the windows as
//! Excel does (`Budget.xlsx  -  1`, `Budget.xlsx  -  2`); closing one leaves the
//! others, and only the last asks about unsaved changes.
//!
//! While one of them has a dialog open, or works out what a dialog asked
//! for, the others wait, as Excel's do: what the dialog says of the cells
//! (the ranges typed in it, the results it is about to write) stays true.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyElement, Context, Div, Entity, Menu, MenuItem, MouseButton, WeakEntity, Window,
    WindowHandle, actions, div, point, prelude::*, px,
};

use super::Workbook;

actions!(zcel, [NewWindowOnBook]);

/// How far a new window is from the one it was opened from, both ways.
const NEW_WINDOW_STEP: f32 = 23.;

/// The windows open on one workbook.
#[derive(Default)]
pub(super) struct Siblings {
    /// In the order they were opened.
    windows: RefCell<Vec<WeakEntity<Workbook>>>,
    /// The one with a dialog or a question open, which the others wait
    /// for.
    asking: RefCell<Option<WeakEntity<Workbook>>>,
}

impl Siblings {
    /// The window the others wait for, if it is still open.
    fn asking(&self) -> Option<Entity<Workbook>> {
        self.asking.borrow().as_ref()?.upgrade()
    }
}

/// What the windows share besides the document: whether it is saved,
/// and where.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Saved {
    revision: u64,
    path: Option<std::path::PathBuf>,
    template: Option<super::templates::Template>,
    seen: Option<zcel_io::Stamp>,
    access: super::elsewhere::Access,
    keys: super::encryption::Keys,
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
        root.on_action(cx.listener(|this, _: &NewWindowOnBook, window, cx| {
            this.open_sibling(window, cx);
        }))
    }

    /// The other windows on this book that are still open.
    pub(super) fn others(&self, cx: &Context<Self>) -> Vec<WeakEntity<Workbook>> {
        let me = cx.entity().downgrade();
        self.siblings
            .as_ref()
            .map(|s| {
                s.windows
                    .borrow()
                    .iter()
                    .filter(|w| **w != me && w.upgrade().is_some())
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `  -  2` for the second of several windows on a book, nothing for a
    /// book in one window.
    pub(super) fn window_number(&self) -> String {
        let Some(siblings) = &self.siblings else {
            return String::new();
        };
        let open: Vec<_> = siblings
            .windows
            .borrow()
            .iter()
            .filter_map(|w| w.upgrade())
            .collect();
        if open.len() < 2 {
            return String::new();
        }
        open.iter()
            .position(|e| e.entity_id() == self.entity_id)
            .map_or_else(String::new, |i| format!("  -  {}", i + 1))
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
            .windows
            .borrow()
            .iter()
            .filter_map(|w| w.upgrade())
            .next()
            .is_none_or(|e| e.entity_id() == self.entity_id)
    }

    /// Window > New Window: another window on this book, as large as this
    /// one and a step below it to the right, as Excel's.
    pub(super) fn open_sibling(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        self.state.commit();
        let me = cx.entity().downgrade();
        let siblings = self
            .siblings
            .get_or_insert_with(|| {
                Rc::new(Siblings {
                    windows: RefCell::new(vec![me]),
                    ..Siblings::default()
                })
            })
            .clone();
        let state = self.state.new_view();
        let mut bounds = window.window_bounds().get_bounds();
        bounds.origin += point(px(NEW_WINDOW_STEP), px(NEW_WINDOW_STEP));
        let path = self.path.clone();
        let template = self.template.clone();
        let keys = self.keys.clone();
        let saved_revision = self.saved_revision;
        let file_seen = self.file_seen;
        let access = self.access.clone();
        let recovery_id = self.recovery_id;
        let stamp = self.state.doc_stamp();
        // Opening draws the new window at once, and its first frame hands
        // the document round, which cannot reach this one mid-update.
        cx.defer(move |cx| {
            super::document::open_window_with(cx, Some(bounds), move |cx| {
                let mut wb = Workbook::new(zcel_core::Book::new(), path, None, cx);
                wb.state = state;
                wb.template = template;
                wb.keys = keys;
                // Start-up checks are the first window's.
                wb.print_ui.started = true;
                wb.saved_revision = saved_revision;
                wb.file_seen = file_seen;
                wb.access = access;
                // The windows keep one recovery copy between them.
                wb.recovery_id = recovery_id;
                wb.autosaved_revision = saved_revision;
                wb.synced = stamp;
                siblings.windows.borrow_mut().push(cx.entity().downgrade());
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
        // A theme only shown is this window's.
        if self.siblings.is_none() || self.state.is_previewing_theme() {
            return;
        }
        let stamp = self.state.doc_stamp();
        let saved = Saved {
            revision: self.saved_revision,
            path: self.path.clone(),
            template: self.template.clone(),
            seen: self.file_seen,
            access: self.access.clone(),
            keys: self.keys.clone(),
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
                wb.template = saved.template.clone();
                wb.file_seen = saved.seen;
                wb.access = saved.access.clone();
                wb.keys = saved.keys.clone();
                wb.synced_saved = Some(saved);
                wb.settle_calculation(cx);
                cx.notify();
            });
        }
    }

    /// Has the other windows on the book wait while this one has a dialog
    /// or a question open, and go on once it has not. Looked at whenever
    /// this window changes, drawn or not (`watch_dialogs`).
    pub(super) fn hold_siblings(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(siblings) = &self.siblings else {
            return;
        };
        let asks = self.modal_dialog_open() || window.has_active_prompt();
        let holder = siblings.asking().map(|w| w.entity_id());
        let now = match (asks, holder) {
            // The first to ask holds the others, a question a window asks
            // of itself meanwhile (its file was changed) included.
            (true, None) => Some(cx.entity().downgrade()),
            (false, Some(id)) if id == self.entity_id => None,
            _ => return,
        };
        *siblings.asking.borrow_mut() = now;
        for other in self.others(cx) {
            let _ = other.update(cx, |_, cx| cx.notify());
        }
    }

    /// Calls [`Self::hold_siblings`] after every change of this window
    /// from now on: one that is minimised or covered draws no frame when
    /// its work ends.
    pub(super) fn watch_dialogs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.siblings.is_some() && self.dialogs_watched.is_none() {
            let me = cx.entity();
            self.dialogs_watched = Some(cx.observe_in(&me, window, |this, _, window, cx| {
                this.hold_siblings(window, cx);
            }));
        }
    }

    /// Whether this window waits for the dialog of another on its book.
    /// One with a dialog of its own does not: it could never be closed.
    pub(super) fn waits_for_sibling(&self) -> bool {
        self.asking_sibling().is_some() && !self.modal_dialog_open()
    }

    fn asking_sibling(&self) -> Option<Entity<Workbook>> {
        let asking = self.siblings.as_ref()?.asking()?;
        (asking.entity_id() != self.entity_id).then_some(asking)
    }

    /// Over the whole of a window that waits: a press goes nowhere but
    /// brings the window with the dialog to the front.
    pub(super) fn waiting_cover(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.waits_for_sibling() {
            return None;
        }
        let forward = |button: MouseButton, cover: Div, cx: &mut Context<Self>| {
            cover.on_mouse_down(
                button,
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.show_asking_sibling(cx);
                }),
            )
        };
        let mut cover = div().absolute().top_0().left_0().size_full().occlude();
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            cover = forward(button, cover, cx);
        }
        Some(cover.into_any_element())
    }

    fn show_asking_sibling(&self, cx: &mut Context<Self>) {
        let Some(asking) = self.asking_sibling() else {
            return;
        };
        cx.defer(move |cx| {
            let handle = (cx.windows().into_iter())
                .filter_map(|w| w.downcast::<Workbook>())
                .find(|w: &WindowHandle<Workbook>| w.entity(cx).is_ok_and(|e| e == asking));
            if let Some(handle) = handle {
                super::arrange::bring_forward(handle, cx);
            }
        });
    }

    /// The book as a save writes it. A file has the view of one window:
    /// that is the first one's, whichever is saved from.
    pub(super) fn book_to_save(&mut self, cx: &mut Context<Self>) -> zcel_core::Book {
        self.state.end_theme_preview();
        self.sync_siblings(cx);
        let first = (!self.leads_siblings())
            .then(|| self.others(cx).into_iter().next())
            .flatten();
        let book = first.and_then(|first| {
            first
                .update(cx, |wb, _| {
                    wb.state.store_views();
                    wb.state.redraw_all_linked_pictures();
                    wb.state.book.clone()
                })
                .ok()
        });
        book.unwrap_or_else(|| {
            self.state.store_views();
            self.state.redraw_all_linked_pictures();
            self.state.book.clone()
        })
    }

    /// Remembers in every window on the book that its file has `notes` now:
    /// any of them may be the one the next save writes.
    pub(super) fn remember_saved_notes(
        &mut self,
        notes: &zcel_core::NoteSnapshot,
        cx: &mut Context<Self>,
    ) {
        self.state.book.remember_saved_notes(notes.clone());
        for other in self.others(cx) {
            let _ = other.update(cx, |wb, _| {
                wb.state.book.remember_saved_notes(notes.clone());
            });
        }
    }

    /// The same for what drawings are made of.
    pub(super) fn remember_saved_drawings(
        &mut self,
        file: &zcel_io::Prepared,
        cx: &mut Context<Self>,
    ) {
        file.remember_in(&mut self.state.book);
        for other in self.others(cx) {
            let _ = other.update(cx, |wb, _| file.remember_in(&mut wb.state.book));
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
            siblings.windows.borrow_mut().retain(|w| *w != me);
            // Nobody waits for a window that has gone.
            siblings.asking.borrow_mut().take_if(|w| *w == me);
        }
        // Their titles lose or change their numbers.
        for other in others {
            let _ = other.update(cx, |wb, cx| {
                // One of them goes on with what this one calculated.
                wb.settle_calculation(cx);
                cx.notify();
            });
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::key_bindings;
    use crate::workbook::text_input::TextTarget;
    use crate::workbook::toolpak::DataAnalysis;

    /// Actions that open windows or files, or change which there are.
    const APART: [&str; 9] = [
        "NewWindow",
        "Print",
        "Save",
        "Open",
        "Hide",
        "Close",
        "SideBySide",
        "Arrange",
        "Quit",
    ];

    fn at(cell: &str) -> CellRef {
        cell.parse().unwrap()
    }

    /// Two windows on a book with 3, 5 and 8 in A1:A3 and `mine` in D1.
    fn two(cx: &mut TestAppContext) -> [WindowHandle<Workbook>; 2] {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, value) in [("A1", "3"), ("A2", "5"), ("A3", "8"), ("D1", "mine")] {
            book.set_input(sheet, at(cell), value).unwrap();
        }
        let one = cx.add_window(|window, cx| {
            let wb = Workbook::new(book, None, None, cx);
            window.focus(&wb.focus, cx);
            wb
        });
        cx.run_until_parked();
        run(one, NewWindowOnBook, cx);
        let all: Vec<_> = cx.update(|cx| {
            let windows = cx.windows().into_iter();
            windows.filter_map(|w| w.downcast::<Workbook>()).collect()
        });
        let other = all.into_iter().find(|w| *w != one).unwrap();
        other
            .update(cx, |wb, window, cx| window.focus(&wb.focus, cx))
            .unwrap();
        cx.run_until_parked();
        [one, other]
    }

    fn run(window: WindowHandle<Workbook>, action: impl gpui::Action, cx: &mut TestAppContext) {
        let action: Box<dyn gpui::Action> = Box::new(action);
        run_boxed(window, action, cx);
    }

    fn run_boxed(
        window: WindowHandle<Workbook>,
        action: Box<dyn gpui::Action>,
        cx: &mut TestAppContext,
    ) {
        window
            .update(cx, |_, window, cx| window.dispatch_action(action, cx))
            .unwrap();
        cx.run_until_parked();
    }

    fn keys(window: WindowHandle<Workbook>, keys: &str, cx: &mut TestAppContext) {
        cx.simulate_keystrokes(window.into(), keys);
        cx.run_until_parked();
    }

    fn waits(window: WindowHandle<Workbook>, cx: &mut TestAppContext) -> bool {
        window
            .read_with(cx, |wb, _| wb.waits_for_sibling())
            .unwrap()
    }

    fn revision(window: WindowHandle<Workbook>, cx: &mut TestAppContext) -> u64 {
        window.read_with(cx, |wb, _| wb.state.revision()).unwrap()
    }

    fn value(window: WindowHandle<Workbook>, cell: &str, cx: &mut TestAppContext) -> String {
        window
            .read_with(cx, |wb, _| wb.state.display(at(cell)).unwrap_or_default())
            .unwrap()
    }

    /// The fault this came from: rows inserted in one window while a tool
    /// of Data Analysis asked its question in the other moved the cells,
    /// and the results went over what was typed before the change.
    #[gpui::test]
    fn a_window_waits_for_the_dialog_of_another(cx: &mut TestAppContext) {
        let [one, two] = two(cx);
        run(one, DataAnalysis, cx);
        assert!(waits(two, cx) && !waits(one, cx));
        // Rank and Percentile, over D1.
        one.update(cx, |wb, window, cx| {
            wb.show_rank("$A$1:$A$3", "$D$1", window, cx);
        })
        .unwrap();
        cx.run_until_parked();
        let was = revision(two, cx);
        run(two, crate::workbook::InsertRows, cx);
        keys(two, "7 enter delete ctrl-z ctrl-1", cx);
        assert_eq!(revision(two, cx), was);
        assert!(waits(two, cx), "it opened no dialog of its own");
        keys(one, "enter", cx);
        assert!(cx.has_pending_prompt());
        assert!(waits(two, cx), "it waits for the question too");
        run(two, crate::workbook::InsertRows, cx);
        assert_eq!(revision(two, cx), was);
        cx.simulate_prompt_answer("OK");
        cx.run_until_parked();
        assert_eq!(value(two, "D1", cx), "Point");
        // And then goes on.
        assert!(!waits(two, cx));
        run(two, crate::workbook::InsertRows, cx);
        assert_eq!(value(one, "D2", cx), "Point");
    }

    #[gpui::test]
    fn every_dialog_of_the_ribbon_holds_the_other_window(cx: &mut TestAppContext) {
        cx.update(crate::workbook::prompt::draw_prompts);
        let [one, two] = two(cx);
        let mut tried = std::collections::HashSet::new();
        let mut held = 0;
        for (_, action) in crate::ribbon::group_off::every_action() {
            if !tried.insert(action.name()) || APART.iter().any(|a| action.name().contains(a)) {
                continue;
            }
            let name = action.name();
            run_boxed(one, action, cx);
            let open = one
                .update(cx, |wb, window, _| {
                    wb.modal_dialog_open() || window.has_active_prompt()
                })
                .unwrap();
            assert_eq!(waits(two, cx), open, "{name}");
            if !open {
                // A tab being renamed is left.
                keys(one, "escape", cx);
                continue;
            }
            held += 1;
            let was = revision(two, cx);
            keys(two, "7 enter delete", cx);
            run(two, crate::workbook::InsertRows, cx);
            assert_eq!(revision(two, cx), was, "{name}");
            keys(one, "escape escape escape", cx);
            // A question that has only OK is not left by Escape, and the
            // answer may lead to another.
            for _ in 0..3 {
                let asks = one.update(cx, |_, window, _| window.has_active_prompt());
                if asks.unwrap() {
                    keys(one, "enter", cx);
                }
                keys(one, "escape", cx);
            }
            assert!(!waits(two, cx), "{name}");
        }
        assert!(held > 30, "{held}");
    }

    #[gpui::test]
    fn a_waiting_window_runs_no_command(cx: &mut TestAppContext) {
        let [one, two] = two(cx);
        run(one, crate::workbook::names::NameManager, cx);
        let was = revision(two, cx);
        for (id, action) in crate::ribbon::group_off::every_action() {
            run_boxed(two, action, cx);
            assert!(waits(two, cx), "{id}");
        }
        assert_eq!(revision(two, cx), was);
        // Closing the window that asks lets the other go on.
        one.update(cx, |wb, _, cx| wb.leave_siblings(cx)).unwrap();
        cx.run_until_parked();
        assert!(!waits(two, cx));
    }

    /// A field being typed in waits, and has the keyboard back after.
    #[gpui::test]
    fn a_field_has_the_keyboard_back(cx: &mut TestAppContext) {
        let [one, two] = two(cx);
        two.update(cx, |wb, window, cx| wb.open_find(true, window, cx))
            .unwrap();
        cx.run_until_parked();
        let field = |cx: &mut TestAppContext| {
            two.update(cx, |wb, window, _| wb.focused_text(window))
                .unwrap()
        };
        assert!(matches!(field(cx), Some(TextTarget::Find(_))));
        run(one, crate::workbook::names::NameManager, cx);
        assert_eq!(field(cx), None);
        keys(one, "escape", cx);
        assert!(!waits(two, cx));
        assert!(matches!(field(cx), Some(TextTarget::Find(_))));
    }
}
