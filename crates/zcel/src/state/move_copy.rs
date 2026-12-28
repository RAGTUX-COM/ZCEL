//! Sheets copied and moved: Duplicate, Move or Copy, and a tab dragged. With
//! several tabs selected all of them go, in tab order, as in Excel, and the
//! copies are selected in their place. What a copy takes along is
//! `zcel_core`'s `book/across.rs`.

use zcel_core::{SheetError, SheetId, SheetsUndo};

use super::{GridState, SheetStep};

impl GridState {
    /// The sheets whose tabs are selected, in tab order.
    pub fn picked_sheets(&self) -> Vec<SheetId> {
        let group = self.grouped_sheets();
        match group.is_empty() {
            true => vec![self.sheet()],
            false => group,
        }
    }

    /// Copies the sheets selected to new ones after them and shows the
    /// copies, as one undoable step.
    pub fn duplicate_sheet(&mut self) -> Result<(), SheetError> {
        let picked = self.picked_sheets();
        let last = picked.last().and_then(|s| self.book.sheet_index(*s));
        self.copy_sheet_to(last.map_or(0, |i| i + 1))
    }

    /// Move or Copy with "Create a copy": copies the sheets selected to
    /// position `index` in tab order (past the last tab is the end) and
    /// shows the copies, as one undoable step.
    pub fn copy_sheet_to(&mut self, index: usize) -> Result<(), SheetError> {
        if self.refuse_structure() || !self.commit() {
            return Ok(());
        }
        let picked = self.picked_sheets();
        let (view, shown) = (self.view(), self.sheet());
        let copied = self.book.copy_sheets(&picked, index)?;
        self.record_sheet(SheetStep::Copied(Box::new(copied.undo)), view);
        for (old, new) in &copied.sheets {
            self.look_alike(*old, *new);
        }
        self.show_copies(&copied.sheets, shown);
        Ok(())
    }

    /// Has the sheet `new`, a copy of `old`, zoomed and scrolled as that.
    fn look_alike(&mut self, old: SheetId, new: SheetId) {
        let mut view = match old == self.sheet() {
            true => self.view(),
            false => match self.views.get(&old) {
                Some(view) => view.clone(),
                None => return,
            },
        };
        view.sheet = new;
        view.drawings.clear();
        self.views.insert(new, view);
        if let Some(zoom) = self.zooms.get(&old).copied() {
            self.zooms.insert(new, zoom);
        }
    }

    /// Shows the copy of `shown` and groups the copies if they are several.
    pub(super) fn show_copies(&mut self, copied: &[(SheetId, SheetId)], shown: SheetId) {
        self.ungroup_sheets();
        let copy = copied.iter().find(|c| c.0 == shown).or(copied.first());
        if let Some((_, copy)) = copy {
            self.switch_sheet(*copy);
        }
        if copied.len() > 1 {
            self.set_group(copied.iter().map(|c| c.1).collect());
        }
    }

    /// Move or Copy: moves the sheets selected before the one now at
    /// position `before` in tab order (past the last tab is the end), as
    /// one undoable step.
    pub fn move_sheet_before(&mut self, before: usize) {
        if self.refuse_structure() || !self.commit() {
            return;
        }
        let picked = self.picked_sheets();
        let was = self.book.sheet_ids();
        let before = before.min(was.len());
        let stays = |s: &&SheetId| !picked.contains(s);
        let mut now: Vec<SheetId> = was[..before].iter().filter(stays).copied().collect();
        now.extend(&picked);
        now.extend(was[before..].iter().filter(stays));
        if now == was {
            return;
        }
        let view = self.view();
        self.order_sheets(&now);
        self.record_sheet(SheetStep::Ordered(was), view);
    }

    /// Puts the sheets in this order; one that is not there any more is
    /// passed over.
    pub(super) fn order_sheets(&mut self, order: &[SheetId]) {
        let there = order.iter().filter(|s| self.book.contains_sheet(**s));
        let there: Vec<SheetId> = there.copied().collect();
        for (index, sheet) in there.into_iter().enumerate() {
            self.book.move_sheet(sheet, index);
        }
    }

    /// The sheet to show once `going` have left: the next that stays, or
    /// the one before.
    fn shown_after(&self, going: &[SheetId]) -> Option<SheetId> {
        let tabs = self.book.visible_sheet_ids();
        let at = tabs.iter().position(|s| *s == self.sheet()).unwrap_or(0);
        let stays = |s: &&SheetId| !going.contains(s);
        let after = tabs[at..].iter().find(stays);
        after.or_else(|| tabs[..at].iter().rfind(stays)).copied()
    }

    /// Undoes or redoes copying sheets, or taking them to another workbook.
    /// Returns what does the opposite.
    pub(super) fn revert_sheets(&mut self, undo: SheetsUndo) -> SheetsUndo {
        let going: Vec<SheetId> = undo.added().to_vec();
        // Leave them first, as deleting a sheet does.
        let next = self.shown_after(&going);
        let now = self.book.undo_sheets(undo);
        // Those put back may be all there is to show.
        let next = next.or_else(|| now.added().first().copied());
        for sheet in going {
            self.leave_sheet(sheet, next);
        }
        now
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, CellRef};

    use super::*;

    fn state() -> GridState {
        let mut book = Book::new();
        for name in ["Two", "Three", "Four"] {
            book.add_sheet(Some(name), None).unwrap();
        }
        GridState::new(book)
    }

    fn names(s: &GridState) -> Vec<&str> {
        let ids = s.book.sheet_ids().into_iter();
        ids.map(|i| s.book.sheet_name(i)).collect()
    }

    fn group(s: &mut GridState, places: &[usize]) {
        let ids = s.book.sheet_ids();
        s.switch_sheet(ids[places[0]]);
        s.set_group(places.iter().map(|p| ids[*p]).collect());
    }

    #[test]
    fn a_group_is_copied_and_moved_as_one_step() {
        let mut s = state();
        group(&mut s, &[2, 0]);
        s.copy_sheet_to(1).unwrap();
        let copied = ["Sheet1", "Sheet1 (2)", "Three (2)", "Two", "Three", "Four"];
        assert_eq!(names(&s), copied);
        assert_eq!(s.book.sheet_name(s.sheet()), "Three (2)");
        assert_eq!(s.grouped_sheets().len(), 2);
        s.undo();
        assert_eq!(names(&s), ["Sheet1", "Two", "Three", "Four"]);
        assert_eq!(s.book.sheet_name(s.sheet()), "Three");
        s.redo();
        assert_eq!(names(&s), copied);
        s.undo();

        group(&mut s, &[0, 2]);
        s.move_sheet_before(4);
        assert_eq!(names(&s), ["Two", "Four", "Sheet1", "Three"]);
        assert_eq!(s.grouped_sheets().len(), 2);
        s.undo();
        assert_eq!(names(&s), ["Sheet1", "Two", "Three", "Four"]);
        s.redo();
        assert_eq!(names(&s), ["Two", "Four", "Sheet1", "Three"]);
    }

    #[test]
    fn a_copy_comes_back_with_its_names() {
        let mut s = state();
        let first = s.sheet();
        s.book
            .define_name("Mine", Some(first), "Sheet1!$A$1*2")
            .unwrap();
        s.set_cell(CellRef::new(0, 0), "21").unwrap();
        s.set_cell(CellRef::new(1, 0), "=Mine").unwrap();
        s.set_zoom(2.);
        s.duplicate_sheet().unwrap();
        assert_eq!(s.zoom(), 2.);
        s.undo();
        assert_eq!(s.sheet(), first);
        s.redo();
        assert_eq!(s.book.sheet_name(s.sheet()), "Sheet1 (2)");
        s.set_cell(CellRef::new(0, 0), "1").unwrap();
        assert_eq!(s.display(CellRef::new(1, 0)).as_deref(), Some("2"));
    }

    #[test]
    fn a_protected_workbook_keeps_its_sheets() {
        let mut s = state();
        s.protect_workbook("");
        s.duplicate_sheet().unwrap();
        s.move_sheet_before(3);
        assert_eq!(names(&s), ["Sheet1", "Two", "Three", "Four"]);
        assert!(s.take_refusal().is_some());
    }
}
