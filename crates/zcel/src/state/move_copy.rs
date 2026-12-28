//! Sheets copied and moved: Duplicate, Move or Copy, and a tab dragged. With
//! several tabs selected all of them go, in tab order, as in Excel, and the
//! copies are selected in their place. What a copy takes along is
//! `zcel_core`'s `book/across.rs`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use zcel_core::{Arrival, Book, SheetError, SheetId, SheetVisibility, SheetsUndo};

use super::{Change, GridState, SheetStep};

/// What Excel says when no sheet would be left to show.
const NONE_LEFT: &str = "A workbook must contain at least one visible worksheet. To hide, \
                         delete, or move the selected sheet(s), you must first insert a new \
                         sheet or unhide a sheet that is already hidden.";

/// Why sheets do not leave with an entry half made.
pub const ENTRY_OPEN: &str = "This workbook has an entry open that cannot be finished.";

/// What Excel says when the structure of the workbook the sheets are to go
/// to is protected.
const TAKES_NONE: &str = "That workbook is protected and cannot be changed.";

/// Why the workbook sheets moved to does not undo that alone.
const ONLY_HERE: &str = "The sheets moved here are in no other workbook now. Undo the move in \
                         the workbook they came from first, or delete them here.";

/// Why the workbook sheets moved from does not take them out anew.
const NOT_AGAIN: &str = "Sheets moved to another workbook are not moved again with Redo. Use \
                         Move or Copy Sheet, or delete them here.";

/// Sheets that move to another workbook, a step in each of the two: undoing
/// one alone must not leave them in neither.
#[derive(Debug, Clone, Default)]
pub struct Moved(Arc<AtomicBool>);

impl Moved {
    /// Says that the first workbook has them no more.
    pub fn leave(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Says that it has them again.
    pub(super) fn stay(&self) {
        self.0.store(false, Ordering::Relaxed);
    }

    fn have_left(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Which of the two workbooks a step of moving sheets is in.
#[derive(Debug, Clone)]
pub(super) enum MoveSide {
    Came(Moved),
    Went(Moved),
}

impl Change {
    /// Why this step, undone or done again, would leave sheets that were
    /// moved in no workbook.
    pub(super) fn loses_sheets(&self, undo: bool) -> Option<&'static str> {
        match &self.sheet {
            Some(SheetStep::Copied(_, Some(MoveSide::Came(moved)))) => {
                (undo && moved.have_left()).then_some(ONLY_HERE)
            }
            Some(SheetStep::Copied(_, Some(MoveSide::Went(_)))) => (!undo).then_some(NOT_AGAIN),
            _ => None,
        }
    }
}

/// The sheets brought from another workbook with what each became here,
/// what they came without, and the names called otherwise here.
#[derive(Debug, Default)]
pub struct Brought {
    pub sheets: Vec<(SheetId, SheetId)>,
    pub left: Vec<&'static str>,
    pub renamed: Vec<(String, String)>,
    /// For [`GridState::give_sheets`], if they are moved.
    pub moved: Moved,
}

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
        self.record_sheet(SheetStep::Copied(Box::new(copied.undo), None), view);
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

    /// Why `sheets` may not leave for another workbook, if they may not: a
    /// new one, or one that is open, which may take them all.
    pub fn keeps_sheets(&self, sheets: &[SheetId], to_new: bool) -> Option<String> {
        if let Some(why) = self.final_reason() {
            return Some(why.to_owned());
        }
        if self.book.structure_locked() {
            return Some(super::protection::STRUCTURE.to_owned());
        }
        let ids = self.book.sheet_ids();
        let mut left = ids.iter().filter(|s| !sheets.contains(s)).peekable();
        if left.peek().is_none() && !to_new {
            return None;
        }
        let shows = |s: &SheetId| self.book.sheet_visibility(*s) == SheetVisibility::Visible;
        (!left.any(shows)).then(|| NONE_LEFT.to_owned())
    }

    /// Why no sheet of another workbook can be put in this one.
    pub fn takes_no_sheets(&self) -> Option<String> {
        if let Some(why) = self.final_reason() {
            return Some(why.to_owned());
        }
        (self.book.structure_locked()).then(|| TAKES_NONE.to_owned())
    }

    /// Puts copies of `sheets` of another workbook at position `index` in
    /// tab order and shows them, as one undoable step.
    pub fn bring_sheets(
        &mut self,
        arrival: &Arrival<'_>,
        sheets: &[SheetId],
        index: usize,
    ) -> Result<Brought, String> {
        if let Some(why) = self.takes_no_sheets() {
            return Err(why);
        }
        if !self.commit() {
            return Err("That workbook has an entry open that cannot be finished.".to_owned());
        }
        let view = self.view();
        let made = self.book.bring_sheets(arrival, sheets, index);
        let made = made.map_err(|e| e.to_string())?;
        let moved = Moved::default();
        let side = arrival.moved.then(|| MoveSide::Came(moved.clone()));
        self.record_sheet(SheetStep::Copied(Box::new(made.undo), side), view);
        self.show_copies(&made.sheets, sheets[0]);
        Ok(Brought {
            sheets: made.sheets,
            left: made.left,
            renamed: made.renamed,
            moved,
        })
    }

    /// Takes out sheets that went to the workbook `to`, which links call
    /// `path`, as one undoable step: each with what it is there. `moved` is
    /// what bringing them there gave. Where it cannot be, says why.
    pub fn give_sheets(
        &mut self,
        sheets: &[(SheetId, SheetId)],
        to: &Book,
        path: &str,
        moved: &Moved,
    ) -> Result<(), String> {
        let going: Vec<SheetId> = sheets.iter().map(|s| s.0).collect();
        if let Some(why) = self.keeps_sheets(&going, true) {
            return Err(why);
        }
        if !self.commit() {
            return Err(ENTRY_OPEN.to_owned());
        }
        let view = self.view();
        let next = self.shown_after(&going);
        let undo = self.book.give_sheets(sheets, to, path);
        let undo = undo.map_err(|e| e.to_string())?;
        moved.leave();
        self.ungroup_sheets();
        for sheet in going {
            self.leave_sheet(sheet, next);
        }
        let side = Some(MoveSide::Went(moved.clone()));
        self.record_sheet(SheetStep::Copied(Box::new(undo), side), view);
        Ok(())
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
