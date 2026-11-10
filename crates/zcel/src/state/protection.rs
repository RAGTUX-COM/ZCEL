//! Protection enforced on the grid. Every change the grid makes is one
//! undoable step pushed through [`GridState::push_change`]; that is the
//! choke point: a step that touches a locked cell of a protected sheet,
//! or does what the sheet's protection does not allow, or changes the
//! sheets of a workbook whose structure is locked, is put back at once
//! and refused with a message. Typing into a locked cell is refused
//! before an entry even opens, and a protected sheet's hidden formulas do
//! not show in the formula bar.
//!
//! Protecting and unprotecting are not undoable, as in Excel, and clear
//! the undo history, so undo cannot reach past the protection.

use zcel_core::{Axis, CellRange, CellRef, PasswordHash, SheetProtection, WorkbookProtection};

use super::data::DataStep;
use super::{Change, FormatStep, GridState, LinesStep, SizeStep};

pub const LOCKED: &str = "The cell you're trying to change is on a protected sheet. Unprotect \
                          the sheet (Sheet > Unprotect Sheet) to change it.";
const FORMAT: &str = "Formatting cells isn't allowed on this protected sheet.";
const MERGE: &str = "Cells can't be merged or unmerged on a protected sheet.";
const CONDITIONAL: &str = "Conditional formatting can't be changed on a protected sheet.";
const INSERT_ROWS: &str = "Rows can't be inserted on this protected sheet.";
const INSERT_COLUMNS: &str = "Columns can't be inserted on this protected sheet.";
const DELETE_ROWS: &str = "Rows with locked cells can't be deleted on a protected sheet.";
const DELETE_COLUMNS: &str = "Columns with locked cells can't be deleted on a protected sheet.";
const SORT: &str = "Sorting locked cells isn't allowed on this protected sheet.";
const FILTER: &str = "Filtering isn't allowed on this protected sheet.";
const TABLE: &str = "Tables can't be changed on a protected sheet.";
const PIVOTS: &str = "Pivot tables can't be changed or refreshed on this protected sheet.";
const VALIDATION: &str = "Data validation can't be changed on a protected sheet.";
const LINKS: &str = "Hyperlinks can't be inserted on this protected sheet.";
const OBJECTS: &str = "Notes, pictures, charts and sparklines can't be changed on this \
                       protected sheet.";
const ROWS: &str = "Rows can't be resized, hidden or shown on this protected sheet.";
const COLUMNS: &str = "Columns can't be resized, hidden or shown on this protected sheet.";
pub const STRUCTURE: &str = "The workbook's structure is protected: sheets can't be added, \
                             deleted, renamed, moved, hidden or shown. Unprotect the workbook \
                             (Sheet > Unprotect Workbook) first.";

impl GridState {
    /// Why `change`, just made, is not allowed, if it is not.
    pub(super) fn protection_refusal(&self, change: &Change) -> Option<&'static str> {
        if change.sheet.is_some() && self.book.structure_locked() {
            return Some(STRUCTURE);
        }
        // Pivot tables write their own cells, locked or not, where the
        // sheet allows using them.
        if change.pivots.is_some()
            && let Some(p) = self.book.active_protection(change.view.sheet)
        {
            return (!p.pivot_tables).then_some(PIVOTS);
        }
        if change
            .edits
            .iter()
            .any(|(sheet, at, _)| self.book.cell_locked(*sheet, *at))
        {
            return Some(LOCKED);
        }
        let sheet = change.view.sheet;
        let p = self.book.active_protection(sheet)?;
        if let Some(step) = &change.formats {
            if let FormatStep::Layers(layers) = step {
                if layers.merges() != self.book.merges(sheet) {
                    return Some(MERGE);
                }
                if layers.conditional() != self.book.conditional_rules(sheet) {
                    return Some(CONDITIONAL);
                }
            }
            if !p.format_cells {
                return Some(FORMAT);
            }
        }
        if let Some(LinesStep::Undo(undo)) = &change.lines {
            // Deleting lines that hold locked cells is refused before it
            // happens (see `GridState::edit_lines`).
            let edit = undo.edit();
            match (edit.axis, edit.insert) {
                (Axis::Rows, true) if !p.insert_rows => return Some(INSERT_ROWS),
                (Axis::Cols, true) if !p.insert_columns => return Some(INSERT_COLUMNS),
                (Axis::Rows, false) if !p.delete_rows => return Some(DELETE_ROWS),
                (Axis::Cols, false) if !p.delete_columns => return Some(DELETE_COLUMNS),
                _ => {}
            }
        }
        match &change.data {
            Some(DataStep::UndoSort(undo))
                if !p.sort || self.book.first_locked_in(sheet, undo.range()).is_some() =>
            {
                return Some(SORT);
            }
            Some(DataStep::Filter(..)) if !p.auto_filter => return Some(FILTER),
            Some(DataStep::Tables(undo))
                if !(p.auto_filter && undo.only_filters_differ(&self.book)) =>
            {
                return Some(TABLE);
            }
            _ => {}
        }
        if change.validation.is_some() {
            return Some(VALIDATION);
        }
        if change.links.is_some() && !p.insert_hyperlinks {
            return Some(LINKS);
        }
        if (change.notes.is_some() || change.drawings.is_some() || change.sparklines.is_some())
            && !p.edit_objects
        {
            return Some(OBJECTS);
        }
        match &change.size {
            Some(SizeStep::Row(..) | SizeStep::Hidden(Axis::Rows, _)) if !p.format_rows => {
                Some(ROWS)
            }
            Some(SizeStep::Col(..) | SizeStep::Cols(_) | SizeStep::Hidden(Axis::Cols, _))
                if !p.format_columns =>
            {
                Some(COLUMNS)
            }
            _ => None,
        }
    }

    /// Refuses deleting `edit`'s lines when they hold locked cells, as
    /// Excel does even where deleting is allowed.
    pub(super) fn refuse_deleting(&mut self, edit: &zcel_core::LineEdit) -> bool {
        if edit.insert || self.book.active_protection(self.sheet).is_none() {
            return false;
        }
        let last = edit.start + edit.count - 1;
        let lines = match edit.axis {
            Axis::Rows => CellRange::rows_span(edit.start, last),
            Axis::Cols => CellRange::columns(edit.start, last),
        };
        if self.book.first_locked_in(self.sheet, lines).is_some() {
            self.refuse(match edit.axis {
                Axis::Rows => DELETE_ROWS,
                Axis::Cols => DELETE_COLUMNS,
            });
            return true;
        }
        false
    }

    /// Records a refusal for the window to show.
    pub(super) fn refuse(&mut self, reason: &str) {
        self.refusals += 1;
        self.refusal = Some(reason.to_owned());
    }

    /// The last refusal, once: what protection kept from happening.
    pub fn take_refusal(&mut self) -> Option<String> {
        self.refusal.take()
    }

    /// How many changes protection has refused, to tell whether the step
    /// just pushed stood.
    pub(super) fn refusal_count(&self) -> u64 {
        self.refusals
    }

    /// Whether the workbook's structure is locked; refuses if so. Sheets
    /// are added, deleted, renamed, moved, hidden, shown and coloured
    /// only after this says no.
    pub(super) fn refuse_structure(&mut self) -> bool {
        if self.book.structure_locked() {
            self.refuse(STRUCTURE);
            return true;
        }
        false
    }

    /// Whether the active cell may not be typed into; refuses if so.
    pub(super) fn refuse_entry(&mut self) -> bool {
        if self.book.cell_locked(self.sheet, self.active) {
            self.refuse(LOCKED);
            return true;
        }
        false
    }

    /// Whether `at` may be selected on the current sheet.
    pub fn selectable(&self, at: CellRef) -> bool {
        let Some(p) = self.book.active_protection(self.sheet) else {
            return true;
        };
        if self.book.cell_locked(self.sheet, at) {
            p.select_locked_cells
        } else {
            p.select_unlocked_cells
        }
    }

    /// Whether the cell's formula is hidden: the sheet is protected and
    /// the cell's style hides it.
    pub fn formula_hidden(&self, at: CellRef) -> bool {
        self.book.active_protection(self.sheet).is_some()
            && self.book.style_at(self.sheet, at).formula_hidden
    }

    /// The current sheet's protection, when on.
    pub fn sheet_protection(&self) -> Option<&SheetProtection> {
        self.book.active_protection(self.sheet)
    }

    /// Protects the current sheet with `protection` (its password given
    /// in clear, hashed here).
    pub fn protect_sheet(&mut self, mut protection: SheetProtection, password: &str) {
        if !self.commit() {
            return;
        }
        protection.on = true;
        protection.password = (!password.is_empty()).then(|| PasswordHash::new(password));
        self.book.set_sheet_protection(self.sheet, Some(protection));
        self.protection_changed();
    }

    /// Unprotects the current sheet, if `password` is its password (or it
    /// has none).
    pub fn unprotect_sheet(&mut self, password: &str) -> Result<(), &'static str> {
        let Some(p) = self.book.active_protection(self.sheet).cloned() else {
            return Ok(());
        };
        check(p.password.as_ref(), password)?;
        let kept = SheetProtection {
            on: false,
            password: None,
            ..p
        };
        self.book.set_sheet_protection(self.sheet, Some(kept));
        self.protection_changed();
        Ok(())
    }

    /// Whether the workbook's structure is locked.
    pub fn workbook_protected(&self) -> bool {
        self.book.structure_locked()
    }

    pub fn protect_workbook(&mut self, password: &str) {
        if !self.commit() {
            return;
        }
        self.book.set_workbook_protection(Some(WorkbookProtection {
            structure: true,
            windows: false,
            password: (!password.is_empty()).then(|| PasswordHash::new(password)),
        }));
        self.protection_changed();
    }

    pub fn unprotect_workbook(&mut self, password: &str) -> Result<(), &'static str> {
        let Some(p) = self.book.workbook_protection().cloned() else {
            return Ok(());
        };
        check(p.password.as_ref(), password)?;
        self.book.set_workbook_protection(None);
        self.protection_changed();
        Ok(())
    }

    /// Whether unprotecting the current sheet asks for a password.
    pub fn sheet_has_password(&self) -> bool {
        self.book
            .active_protection(self.sheet)
            .is_some_and(|p| p.password.is_some())
    }

    pub fn workbook_has_password(&self) -> bool {
        self.book
            .workbook_protection()
            .is_some_and(|p| p.password.is_some())
    }

    /// After protection changed: the document changed, and the undo
    /// history is dropped, as Excel drops it.
    fn protection_changed(&mut self) {
        self.revision += 1;
        self.undo.clear();
        self.redo.clear();
    }
}

/// `Ok` when `password` opens `hash` (or there is no password).
fn check(hash: Option<&PasswordHash>, password: &str) -> Result<(), &'static str> {
    match hash.map(|h| h.verify(password)) {
        None | Some(Some(true)) => Ok(()),
        Some(Some(false)) => Err("The password isn't right. Passwords are case-sensitive."),
        Some(None) => Err(
            "The password is kept with a method zcel can't check, so the protection can't be \
             removed here.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::state;
    use super::*;
    use zcel_core::{Direction, StylePatch};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// A sheet with values in A1:B3, B column unlocked, then protected.
    fn protected() -> GridState {
        let mut s = state();
        for (cell, v) in [
            ("A1", "1"),
            ("A2", "2"),
            ("B1", "x"),
            ("B2", "y"),
            ("A3", "=A1+A2"),
        ] {
            s.set_cell(at(cell), v).unwrap();
        }
        s.select(at("B1"), false);
        s.select(at("B9"), true);
        s.set_style(StylePatch {
            unlocked: Some(true),
            ..StylePatch::default()
        });
        s.select(at("A3"), false);
        s.set_style(StylePatch {
            formula_hidden: Some(true),
            ..StylePatch::default()
        });
        s.protect_sheet(SheetProtection::default(), "pw");
        assert!(!s.can_undo(), "protecting drops undo");
        s
    }

    #[test]
    fn locked_cells_refuse_every_kind_of_edit() {
        let mut s = protected();
        // Typing: no entry opens.
        s.select(at("A1"), false);
        s.type_text("9");
        assert!(s.editor().is_none());
        assert_eq!(s.take_refusal().as_deref(), Some(LOCKED));
        assert_eq!(s.input(at("A1")), Some("1"));
        // Delete, paste, fill and clearing put the cells back.
        s.select(at("A1"), false);
        s.select(at("A2"), true);
        s.delete();
        assert_eq!(s.input(at("A1")), Some("1"));
        assert!(s.take_refusal().is_some());
        s.select(at("B1"), false);
        s.copy(false);
        s.select(at("A1"), false);
        s.paste(None);
        assert_eq!(s.input(at("A1")), Some("1"));
        assert!(s.take_refusal().is_some());
        s.select(at("A1"), false);
        s.select(at("A2"), true);
        s.fill_down();
        assert_eq!(s.input(at("A2")), Some("2"));
        assert!(s.take_refusal().is_some());
        // Unlocked cells take edits.
        s.select(at("B1"), false);
        s.type_text("z");
        s.confirm(true);
        assert_eq!(s.input(at("B1")), Some("z"));
        assert_eq!(s.take_refusal(), None);
        // A paste that reaches a locked cell is refused as a whole.
        s.select(at("B1"), false);
        s.select(at("B2"), true);
        s.copy(false);
        s.select(at("A5"), false);
        s.paste(None);
        assert_eq!(s.input(at("A5")), None);
        assert_eq!(s.input(at("B1")), Some("z"));
    }

    #[test]
    fn what_the_sheet_allows_is_honoured() {
        let mut s = protected();
        s.select(at("B1"), false);
        s.set_style(StylePatch {
            bold: Some(true),
            ..StylePatch::default()
        });
        assert!(!s.style_at(at("B1")).bold, "formatting is not allowed");
        assert_eq!(s.take_refusal().as_deref(), Some(FORMAT));
        assert!(s.insert_lines(Axis::Rows).is_ok());
        assert_eq!(s.input(at("A1")), Some("1"), "the row insert was put back");
        assert_eq!(s.take_refusal().as_deref(), Some(INSERT_ROWS));
        // Unprotected with the password, then protected allowing more.
        assert!(s.unprotect_sheet("PW").is_err());
        s.unprotect_sheet("pw").unwrap();
        let allow = SheetProtection {
            format_cells: true,
            insert_rows: true,
            ..SheetProtection::default()
        };
        s.protect_sheet(allow, "");
        s.select(at("B1"), false);
        s.set_style(StylePatch {
            bold: Some(true),
            ..StylePatch::default()
        });
        assert!(s.style_at(at("B1")).bold);
        s.select(at("A5"), false);
        s.insert_lines(Axis::Rows).unwrap();
        assert_eq!(s.input(at("A6")), None);
        assert_eq!(s.take_refusal(), None);
        assert!(s.delete_lines(Axis::Rows).is_ok());
        assert_eq!(s.take_refusal().as_deref(), Some(DELETE_ROWS));
    }

    #[test]
    fn hidden_formulas_and_selection_follow_the_protection() {
        let mut s = protected();
        s.select(at("A3"), false);
        assert_eq!(s.formula_text(), "", "hidden on a protected sheet");
        s.unprotect_sheet("pw").unwrap();
        assert_eq!(s.formula_text(), "=A1+A2");
        let p = SheetProtection {
            select_locked_cells: false,
            ..SheetProtection::default()
        };
        s.protect_sheet(p, "");
        s.select(at("B1"), false);
        s.click(at("A1"), false);
        assert_eq!(s.active(), at("B1"), "locked cells can't be selected");
        s.arrow(Direction::Down, false);
        assert_eq!(s.active(), at("B2"));
    }

    #[test]
    fn a_locked_structure_keeps_the_sheets_as_they_are() {
        let mut s = state();
        s.protect_workbook("");
        let sheets = s.book.sheet_ids();
        s.add_sheet();
        assert_eq!(s.book.sheet_ids(), sheets);
        assert_eq!(s.take_refusal().as_deref(), Some(STRUCTURE));
        assert!(s.rename_sheet("Other").is_ok());
        assert_eq!(s.book.sheet_name(sheets[0]), "Sheet1");
        s.unprotect_workbook("").unwrap();
        s.add_sheet();
        assert_eq!(s.book.sheet_ids().len(), 2);
        // Deleting, moving and hiding are kept from happening too.
        s.protect_workbook("key");
        let two = s.book.sheet_ids();
        assert!(s.remove_sheet().is_ok());
        assert_eq!(s.book.sheet_ids(), two);
        s.move_sheet(two[1], 0);
        assert_eq!(s.book.sheet_ids(), two);
        assert!(s.hide_sheet().is_ok());
        assert!(s.book.visible_sheet_ids().len() == 2);
        assert!(s.unprotect_workbook("nope").is_err());
        s.unprotect_workbook("key").unwrap();
    }
}
