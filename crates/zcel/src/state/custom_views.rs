//! Custom views in a window: making, showing and deleting them, each a
//! step to undo (`zcel_core`'s `book/custom_views.rs` has what a view
//! records).

use std::rc::Rc;

use zcel_core::{Book, CellRef, SheetId, ViewsSnapshot};

use super::{Change, GridState, View};

/// The views, or with them how the book was looked at, to put back.
#[derive(Debug, Clone)]
pub(super) struct ViewsStep {
    snapshot: Box<ViewsSnapshot>,
    /// A view was shown, so the window goes back too.
    shown: bool,
}

impl GridState {
    /// Records how the workbook is looked at as the custom view `name`,
    /// in place of any of that name; `window` is where the window is, as
    /// a file says it.
    pub fn add_custom_view(
        &mut self,
        name: &str,
        print: bool,
        hidden: bool,
        window: Vec<(String, String)>,
    ) {
        self.views_step(false, |s| {
            s.store_views();
            s.book.add_custom_view(name, print, hidden, window);
        });
    }

    pub fn delete_custom_view(&mut self, id: &str) {
        self.views_step(false, |s| s.book.delete_custom_view(id));
    }

    /// Goes to the custom view `id`.
    pub fn show_custom_view(&mut self, id: &str) {
        self.views_step(true, |s| {
            let whole = s.book.show_custom_view(id);
            s.take_views();
            if !whole {
                s.refuse("Some view settings could not be applied");
            }
        });
    }

    fn views_step(&mut self, shown: bool, change: impl FnOnce(&mut Self)) {
        if !self.commit() {
            return;
        }
        if shown {
            self.store_views();
        }
        let view = self.view();
        let step = ViewsStep {
            snapshot: Box::new(self.book.views_snapshot(shown)),
            shown,
        };
        change(self);
        self.revision += 1;
        self.clip = None;
        self.push_change(Change {
            custom_views: Some(step),
            ..Change::at(view)
        });
    }

    /// Puts a step back and returns the one that reverses that, and
    /// whether the window has gone to where the book was then.
    pub(super) fn revert_views(&mut self, step: ViewsStep) -> (ViewsStep, bool) {
        if step.shown {
            self.store_views();
        }
        let before = ViewsStep {
            snapshot: Box::new(self.book.swap_views(*step.snapshot)),
            shown: step.shown,
        };
        if step.shown {
            self.take_views();
        }
        (before, step.shown)
    }

    /// Goes to where the book says each of its sheets was left, as
    /// opening it does.
    fn take_views(&mut self) {
        let front = self
            .book
            .active_sheet()
            .filter(|s| self.book.sheet_visibility(*s) == zcel_core::SheetVisibility::Visible);
        self.views = self
            .book
            .sheet_ids()
            .into_iter()
            .map(|s| (s, View::stored(&self.book, s)))
            .collect();
        self.zooms.clear();
        self.sheet = front.unwrap_or_else(|| self.book.first_visible_sheet());
        let start = View::stored(&self.book, self.sheet);
        self.views.remove(&self.sheet);
        self.drop_areas();
        self.active = start.active;
        self.anchor = start.anchor;
        self.extent = start.extent;
        if let Some(areas) = &start.areas {
            self.keep_areas(areas.as_ref().clone());
        }
        self.tab_origin = None;
        self.origin = start.origin;
        self.drawing = None;
        self.split = None;
        self.pane = zcel_core::PaneId::BottomRight;
        self.active_pane = zcel_core::PaneId::BottomRight;
        self.fitted.clear();
        self.resizes += 1;
        self.take_zoom();
        self.take_file_splits();
        let (height, width) = self.full_view;
        self.set_full_view(height, width);
        self.origin = self.clamp_origin(self.origin);
    }
}

impl View {
    /// `sheet` from its first cell.
    pub(super) fn at_top(sheet: SheetId) -> Self {
        let a1 = CellRef::new(0, 0);
        Self {
            sheet,
            active: a1,
            anchor: a1,
            extent: a1,
            areas: None,
            origin: a1,
            split: None,
            pane: zcel_core::PaneId::BottomRight,
            drawings: Vec::new(),
        }
    }

    /// Where `book` says `sheet` was left, but for a split.
    pub(super) fn stored(book: &Book, sheet: SheetId) -> Self {
        let view = book.sheet_view(sheet).unwrap_or_default();
        // The other areas selected, and where the view's own stands among
        // them.
        let mut others = book.selection_areas(sheet).to_vec();
        let slot = others.iter().position(|a| *a == view.selection);
        let areas = slot.map(|slot| {
            others.remove(slot);
            Rc::new((others, slot))
        });
        Self {
            sheet,
            active: view.active,
            anchor: view.selection.start,
            extent: view.selection.end,
            areas,
            origin: view.top_left,
            split: None,
            pane: zcel_core::PaneId::BottomRight,
            drawings: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::CellRange;

    use super::*;

    fn at(cell: &str) -> CellRef {
        cell.parse().unwrap()
    }

    #[test]
    fn showing_a_view_goes_where_it_was_made_and_undo_comes_back() {
        let mut s = GridState::new(Book::new());
        let one = s.sheet();
        s.add_sheet();
        let two = s.sheet();
        s.select(at("C5"), false);
        s.set_zoom(0.7);
        s.add_custom_view("two", true, true, Vec::new());
        let id = s.book.custom_views()[0].id.clone();
        s.switch_sheet(one);
        s.select(at("B9"), false);
        s.set_zoom(1.5);
        s.show_custom_view(&id);
        assert_eq!((s.sheet(), s.active(), s.zoom()), (two, at("C5"), 0.7));
        s.switch_sheet(one);
        assert_eq!((s.active(), s.zoom()), (at("A1"), 1.));
        s.switch_sheet(two);
        s.undo();
        assert_eq!((s.sheet(), s.active(), s.zoom()), (one, at("B9"), 1.5));
        s.redo();
        assert_eq!((s.sheet(), s.active(), s.zoom()), (two, at("C5"), 0.7));
        s.undo();
        // Undoing the making of it leaves the window as it is.
        s.undo();
        assert!(s.book.custom_views().is_empty());
        assert_eq!(s.zoom(), 0.7);
        s.redo();
        assert_eq!(s.book.custom_views().len(), 1);
        s.delete_custom_view(&id);
        assert!(s.book.custom_views().is_empty());
        s.undo();
        assert!(s.book.sheet_custom_view(one, &id).is_some());
    }

    #[test]
    fn a_view_has_every_area_selected() {
        let mut s = GridState::new(Book::new());
        s.select(at("C5"), false);
        s.select(at("D6"), true);
        s.add_area(at("F8"));
        let areas: Vec<String> = s.areas().iter().map(CellRange::to_string).collect();
        assert_eq!(areas, ["C5:D6", "F8"]);
        s.add_custom_view("two areas", true, true, Vec::new());
        let id = s.book.custom_views()[0].id.clone();
        let shown = |s: &GridState| -> Vec<String> {
            let areas = s.areas();
            areas.iter().map(CellRange::to_string).collect()
        };
        s.select(at("A1"), false);
        s.add_custom_view("one cell", true, true, Vec::new());
        let one = s.book.custom_views()[0].id.clone();
        s.show_custom_view(&id);
        assert_eq!(shown(&s), areas);
        assert_eq!(s.active(), at("F8"));
        s.show_custom_view(&one);
        assert_eq!(shown(&s), ["A1"], "none of them are left");
        s.undo();
        assert_eq!(shown(&s), areas);
        s.undo();
        assert_eq!(shown(&s), ["A1"]);
    }

    #[test]
    fn what_protection_keeps_is_said() {
        let mut s = GridState::new(Book::new());
        s.add_custom_view("v", true, true, Vec::new());
        let id = s.book.custom_views()[0].id.clone();
        let protection = zcel_core::SheetProtection {
            on: true,
            ..Default::default()
        };
        let sheet = s.sheet();
        s.book.set_sheet_protection(sheet, Some(protection));
        assert_eq!(s.take_refusal(), None);
        s.show_custom_view(&id);
        assert!(s.take_refusal().unwrap().starts_with("Some view settings"));
        assert!(s.can_undo());
    }
}
