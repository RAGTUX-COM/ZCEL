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

use zcel_core::{
    Axis, CellRange, CellRef, Drawing, DrawingId, PasswordHash, SheetProtection, WorkbookProtection,
};

use super::data::DataStep;
use super::{Change, GridState, LinesStep, SizeStep};

pub const LOCKED: &str = "The cell you're trying to change is on a protected sheet. Unprotect \
                          the sheet (Sheet > Unprotect Sheet) to change it.";
pub(super) const FORMAT: &str = "Formatting cells isn't allowed on this protected sheet.";
const MERGE: &str = "Cells can't be merged or unmerged on a protected sheet.";
const INSERT_ROWS: &str = "Rows can't be inserted on this protected sheet.";
const INSERT_COLUMNS: &str = "Columns can't be inserted on this protected sheet.";
const DELETE_ROWS: &str = "Rows with locked cells can't be deleted on a protected sheet.";
const DELETE_COLUMNS: &str = "Columns with locked cells can't be deleted on a protected sheet.";
const SORT: &str = "Sorting locked cells isn't allowed on this protected sheet.";
pub(super) const FILTER: &str = "Filtering isn't allowed on this protected sheet.";
const TABLE: &str = "Tables can't be changed on a protected sheet.";
pub(super) const PIVOTS: &str =
    "Pivot tables can't be changed or refreshed on this protected sheet.";
const VALIDATION: &str = "Data validation can't be changed on a protected sheet.";
const LINKS: &str = "Hyperlinks can't be inserted on this protected sheet.";
const OBJECTS: &str = "Notes, pictures, charts and sparklines can't be changed on this \
                       protected sheet.";
const OUTLINE: &str = "Groups can't be changed, hidden or shown on a protected sheet.";
pub(super) const DATA_TOOL: &str = "The data tools can't be used on a protected sheet.";
const ROWS: &str = "Rows can't be resized, hidden or shown on this protected sheet.";
const COLUMNS: &str = "Columns can't be resized, hidden or shown on this protected sheet.";
const WRONG_RANGE_PASSWORD: &str = "The password you supplied is not correct. Passwords are \
                                    case-sensitive.";
const UNCHECKED_RANGE_PASSWORD: &str = "The range's password is kept with a method zcel can't \
                                        check, so it can't be unlocked here.";
pub const STRUCTURE: &str = "The workbook's structure is protected: sheets can't be added, \
                             deleted, renamed, moved, hidden or shown. Unprotect the workbook \
                             (Sheet > Unprotect Workbook) first.";

/// What to do once an editable range's password has been given: what
/// was being done when it was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum AfterUnlock {
    Nothing,
    /// Typing began with this text.
    Type(String),
    /// Editing the cell in place began.
    Edit,
}

/// How a protected sheet limits selecting, when it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SelectLimit {
    /// Only unlocked cells may be selected.
    Unlocked,
    /// No cell may be selected (or, as no Excel dialog can set, only the
    /// locked ones): the keys move nothing.
    Nothing,
}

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
        let tool = |b: &zcel_core::BatchUndo| !b.of_scenarios();
        if change.batch.as_ref().is_some_and(tool) || change.table_made.is_some() {
            return Some(DATA_TOOL);
        }
        if let Some(step) = &change.formats
            && !change.of_insertion
        {
            if let Some(layers) = step.layers()
                && layers.merges() != self.book.merges(sheet)
            {
                return Some(MERGE);
            }
            // Conditional formats go by it too, as in Excel.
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
            Some(DataStep::UndoSort(undo, _))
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
        if !p.insert_hyperlinks
            && change
                .links
                .as_ref()
                .is_some_and(|before| before.adds_to(&self.book, sheet))
        {
            return Some(LINKS);
        }
        // Unlocked objects are changed, and form controls worked, as on
        // any other sheet.
        let drawings = change
            .drawings
            .as_ref()
            .is_some_and(|before| !before.0.allows_locked(&self.book, sheet));
        if (change.notes.is_some() || drawings || change.sparklines.is_some()) && !p.edit_objects {
            return Some(OBJECTS);
        }
        // Groups cannot be changed on a protected sheet; hiding and
        // showing grouped lines by hand goes by the rows' or columns' rule.
        let sized = change.size.as_ref().filter(|_| !change.of_insertion);
        let mut axes = sized.map_or_else(Vec::new, SizeStep::axes);
        if let Some(step) = &change.outline {
            match step.hid {
                Some(axis) => axes.push(axis),
                None => return Some(OUTLINE),
            }
        }
        if axes.contains(&Axis::Rows) && !p.format_rows {
            Some(ROWS)
        } else if axes.contains(&Axis::Cols) && !p.format_columns {
            Some(COLUMNS)
        } else {
            None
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

    /// Whether the sheet shown is protected; refuses with `reason` if so:
    /// for what changes more than the sheet, which no step's own check
    /// stops.
    pub fn refuse_protected(&mut self, reason: &str) -> bool {
        let protected = self.book.active_protection(self.sheet).is_some();
        if protected {
            self.refuse(reason);
        }
        protected
    }

    /// Whether Define Name and Create from Selection are refused, as
    /// Excel greys them on a protected sheet.
    pub fn refuse_naming(&mut self) -> bool {
        self.refuse_protected("Names can't be defined on a protected sheet.")
    }

    /// Whether a new PivotTable is refused, even one for another sheet:
    /// Excel greys the command on a protected sheet.
    pub fn refuse_new_pivot(&mut self) -> bool {
        self.refuse_protected("PivotTables can't be inserted from a protected sheet.")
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
        if self.refuse_final() {
            return true;
        }
        if self.book.structure_locked() {
            self.refuse(STRUCTURE);
            return true;
        }
        false
    }

    /// Whether nothing may be put on `sheet`, as its objects are kept from
    /// being changed; refuses if so.
    pub(super) fn refuse_objects_on(&mut self, sheet: zcel_core::SheetId) -> bool {
        let kept = self.book.active_protection(sheet);
        let kept = kept.is_some_and(|p| !p.edit_objects);
        if kept {
            self.refuse(OBJECTS);
        }
        kept
    }

    /// Whether the active cell may not be typed into; refuses if so, or
    /// when an editable range's password would open it, asks for that
    /// and does `then` once it is given.
    pub(super) fn refuse_entry(&mut self, then: AfterUnlock) -> bool {
        if self.refuse_final() {
            return true;
        }
        if self.on_chart_sheet() {
            self.refuse(super::chart_sheets::NO_CELLS);
            return true;
        }
        if !self.book.cell_locked(self.sheet, self.active) {
            return false;
        }
        match self.book.range_to_unlock(self.sheet, self.active) {
            Some(name) => self.ask_unlock(name.to_owned(), then),
            None => self.refuse(LOCKED),
        }
        true
    }

    /// The editable range whose password would let `change` write the
    /// first locked cell it writes on this sheet, if one would.
    pub(super) fn range_to_unlock_in(&self, change: &Change) -> Option<String> {
        let (sheet, at, _) = change
            .edits
            .iter()
            .find(|(sheet, at, _)| self.book.cell_locked(*sheet, *at))?;
        (*sheet == self.sheet)
            .then(|| self.book.range_to_unlock(*sheet, *at))
            .flatten()
            .map(str::to_owned)
    }

    /// Asks the window for range `name`'s password; `then` is done once
    /// it is given. What was asked is refused meanwhile.
    pub(super) fn ask_unlock(&mut self, name: String, then: AfterUnlock) {
        self.refusals += 1;
        self.unlock_asked = Some(name);
        self.unlock_then = Some(then);
    }

    /// The editable range whose password the window should ask for, once.
    pub fn take_unlock_request(&mut self) -> Option<String> {
        self.unlock_asked.take()
    }

    /// Unlocks the current sheet's editable ranges that `password` opens,
    /// until the sheet is protected again (as Excel does, every range of
    /// the sheet under that password), then carries on with what asked.
    pub fn unlock_range(&mut self, password: &str) -> Result<(), &'static str> {
        match self.book.unlock_ranges(self.sheet, password) {
            None => return Err(UNCHECKED_RANGE_PASSWORD),
            Some(0) => return Err(WRONG_RANGE_PASSWORD),
            Some(_) => {}
        }
        match self.unlock_then.take() {
            Some(AfterUnlock::Type(text)) => self.type_text(&text),
            Some(AfterUnlock::Edit) => self.begin_edit(),
            Some(AfterUnlock::Nothing) | None => {}
        }
        Ok(())
    }

    /// The password was not given: nothing is carried on with.
    pub fn cancel_unlock(&mut self) {
        self.unlock_then = None;
    }

    /// Whether `at` may be selected on the current sheet. Only the cell's
    /// Locked format counts, as in Excel: an editable range does not make
    /// its locked cells selectable.
    pub fn selectable(&self, at: CellRef) -> bool {
        let Some(p) = self.book.active_protection(self.sheet) else {
            return true;
        };
        if self.book.style_at(self.sheet, at).unlocked {
            p.select_unlocked_cells
        } else {
            p.select_locked_cells
        }
    }

    /// How the current sheet's protection limits selecting, if it does.
    pub(super) fn select_limit(&self) -> Option<SelectLimit> {
        let p = self.book.active_protection(self.sheet)?;
        match (p.select_locked_cells, p.select_unlocked_cells) {
            (true, true) => None,
            (false, true) => Some(SelectLimit::Unlocked),
            _ => Some(SelectLimit::Nothing),
        }
    }

    /// Moves to the next unlocked cell, or the one before, a row (or a
    /// column) at a time and round the sheet's ends, where only unlocked
    /// cells may be selected; with nothing selectable, stays.
    pub(super) fn limited_step(&mut self, forward: bool, by_rows: bool) {
        if self.select_limit() != Some(SelectLimit::Unlocked) {
            return;
        }
        if let Some(to) = self
            .book
            .next_unlocked(self.sheet, self.active, forward, by_rows)
        {
            self.select(to, false);
        }
    }

    /// Home and Ctrl+Home where only unlocked cells may be selected: the
    /// sheet's first unlocked cell, a row at a time, as in Excel.
    pub(super) fn limited_home(&mut self) {
        if self.select_limit() != Some(SelectLimit::Unlocked) {
            return;
        }
        let a1 = CellRef::new(0, 0);
        let first = if self.book.style_at(self.sheet, a1).unlocked {
            Some(a1)
        } else {
            self.book.next_unlocked(self.sheet, a1, true, true)
        };
        if let Some(to) = first {
            self.select(to, false);
        }
    }

    /// Whether row heights (`Axis::Rows`) or column widths may be dragged
    /// on the current sheet; refuses when they may not, so a drag that
    /// protection would put back does not start.
    pub fn may_resize(&mut self, axis: Axis) -> bool {
        let Some(p) = self.book.active_protection(self.sheet) else {
            return true;
        };
        match axis {
            Axis::Rows if !p.format_rows => self.refuse(ROWS),
            Axis::Cols if !p.format_columns => self.refuse(COLUMNS),
            _ => return true,
        }
        false
    }

    /// Whether the current sheet's protection keeps its locked objects as
    /// they are.
    fn keeps_objects(&self) -> bool {
        self.book
            .active_protection(self.sheet)
            .is_some_and(|p| !p.edit_objects)
    }

    /// Whether protection keeps a drawing of the current sheet from being
    /// selected and changed.
    pub fn is_kept(&self, id: DrawingId) -> bool {
        self.keeps_objects()
            && self
                .book
                .drawing(self.sheet, id)
                .is_some_and(Drawing::is_locked)
    }

    /// Whether protection keeps the text of a drawing from being changed.
    pub fn is_text_kept(&self, id: DrawingId) -> bool {
        self.keeps_objects()
            && self
                .book
                .drawing(self.sheet, id)
                .is_some_and(Drawing::is_text_locked)
    }

    /// Whether a drawing may be selected: a locked one is not while its
    /// sheet is protected, unless its text is free to be typed.
    pub fn may_select_drawing(&self, id: DrawingId) -> bool {
        !(self.is_kept(id) && self.is_text_kept(id))
    }

    /// Says that a protected sheet's objects stay as they are.
    pub(super) fn may_not_change_objects(&mut self) {
        self.refuse(OBJECTS);
    }

    /// Whether drawings can be put on the current sheet or changed: not
    /// on a protected one that keeps them, nor in a group of sheets.
    pub fn can_edit_objects(&self) -> bool {
        let protection = self.book.active_protection(self.sheet);
        protection.is_none_or(|p| p.edit_objects) && !self.is_grouped() && !self.on_chart_sheet()
    }

    /// Whether objects may be put on the current sheet; refuses when they
    /// may not.
    pub fn may_add_drawing(&mut self) -> bool {
        if self.refuse_group() {
            return false;
        }
        if self.keeps_objects() {
            self.refuse(OBJECTS);
            return false;
        }
        true
    }

    /// Whether the selected drawings may be moved and changed; refuses
    /// when one of them is locked.
    pub fn may_change_drawings(&mut self) -> bool {
        self.may_change_all(&self.selected_drawings())
    }

    /// [`Self::may_change_drawings`] of the drawings `ids`.
    pub(super) fn may_change_all(&mut self, ids: &[DrawingId]) -> bool {
        if self.refuse_group() {
            return false;
        }
        if ids.iter().any(|id| self.is_kept(*id)) {
            self.refuse(OBJECTS);
            return false;
        }
        true
    }

    /// Whether the text of a drawing may be typed; refuses when it may
    /// not.
    pub fn may_type_in_drawing(&mut self, id: DrawingId) -> bool {
        if self.refuse_group() {
            return false;
        }
        if self.is_text_kept(id) {
            self.refuse(OBJECTS);
            return false;
        }
        true
    }

    /// Whether the selection may be picked up and moved (not copied):
    /// moving empties its cells, so a locked cell among them refuses the
    /// drag before it starts, or asks for its range's password.
    pub fn may_move_selection(&mut self) -> bool {
        let Some(at) = self.book.first_locked_in(self.sheet, self.selection()) else {
            return true;
        };
        match self.book.range_to_unlock(self.sheet, at) {
            Some(name) => self.ask_unlock(name.to_owned(), AfterUnlock::Nothing),
            None => self.refuse(LOCKED),
        }
        false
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
        if !self.commit() || self.refuse_final() {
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
        if let Some(reason) = self.final_reason() {
            return Err(reason);
        }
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
        if !self.commit() || self.refuse_final() {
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
        if let Some(reason) = self.final_reason() {
            return Err(reason);
        }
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
    pub(super) fn protection_changed(&mut self) {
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
        assert_eq!(s.input(at("A1")).as_deref(), Some("1"));
        // Delete, paste, fill and clearing put the cells back.
        s.select(at("A1"), false);
        s.select(at("A2"), true);
        s.delete();
        assert_eq!(s.input(at("A1")).as_deref(), Some("1"));
        assert!(s.take_refusal().is_some());
        s.select(at("B1"), false);
        s.copy(false);
        s.select(at("A1"), false);
        s.paste(None);
        assert_eq!(s.input(at("A1")).as_deref(), Some("1"));
        assert!(s.take_refusal().is_some());
        s.select(at("A1"), false);
        s.select(at("A2"), true);
        s.fill_down();
        assert_eq!(s.input(at("A2")).as_deref(), Some("2"));
        assert!(s.take_refusal().is_some());
        // Unlocked cells take edits.
        s.select(at("B1"), false);
        s.type_text("z");
        s.confirm(true);
        assert_eq!(s.input(at("B1")).as_deref(), Some("z"));
        assert_eq!(s.take_refusal(), None);
        // A paste that reaches a locked cell is refused as a whole.
        s.select(at("B1"), false);
        s.select(at("B2"), true);
        s.copy(false);
        s.select(at("A5"), false);
        s.paste(None);
        assert_eq!(s.input(at("A5")), None);
        assert_eq!(s.input(at("B1")).as_deref(), Some("z"));
    }

    #[test]
    fn sorting_takes_the_sheets_leave_and_unlocked_cells() {
        // As `Range.Sort` on a protected sheet: refused without
        // AllowSorting, and with it when any cell sorted is locked.
        let sorted =
            |s: &GridState| [s.input(at("B1")), s.input(at("B2"))].map(|i| i.unwrap().into_owned());
        let mut s = protected();
        s.select(at("B1"), false);
        s.select(at("B2"), true);
        let _ = s.sort_by_active(true, false);
        assert_eq!(s.take_refusal().as_deref(), Some(SORT));
        assert_eq!(sorted(&s), ["x", "y"]);
        s.unprotect_sheet("pw").unwrap();
        let allow = SheetProtection {
            sort: true,
            ..SheetProtection::default()
        };
        s.protect_sheet(allow, "");
        s.select(at("B1"), false);
        s.select(at("B2"), true);
        let _ = s.sort_by_active(true, false);
        assert_eq!(s.take_refusal(), None);
        assert_eq!(sorted(&s), ["y", "x"], "unlocked cells are sorted");
        // A1:B2 holds locked cells.
        s.select(at("A1"), false);
        s.select(at("B2"), true);
        let _ = s.sort_by_active(true, false);
        assert_eq!(s.take_refusal().as_deref(), Some(SORT));
        assert_eq!(sorted(&s), ["y", "x"]);
        assert_eq!(s.input(at("A1")).as_deref(), Some("1"));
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
        assert_eq!(
            s.input(at("A1")).as_deref(),
            Some("1"),
            "the row insert was put back"
        );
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

    /// Unlocked B2, D2, E3, B4, C5 and B8, with only unlocked cells
    /// selectable: Excel's own `Select` sheet in protection.xlsx.
    fn unlocked_only() -> GridState {
        let mut s = state();
        for cell in ["B2", "D2", "E3", "B4", "C5", "B8"] {
            s.select(at(cell), false);
            s.set_style(StylePatch {
                unlocked: Some(true),
                ..StylePatch::default()
            });
        }
        for cell in ["B2", "B3", "B4", "B5", "B6"] {
            s.set_cell(at(cell), "1").unwrap();
        }
        s.select(at("B2"), false);
        let p = SheetProtection {
            select_locked_cells: false,
            ..SheetProtection::default()
        };
        s.protect_sheet(p, "");
        s
    }

    #[test]
    fn keys_skip_cells_that_may_not_be_selected_as_excels_do() {
        // What Excel 365 did, key by key, on the same sheet.
        let mut s = unlocked_only();
        let keys = |s: &mut GridState, keys: &[&str]| {
            keys.iter()
                .map(|k| {
                    match *k {
                        "Right" => s.arrow(Direction::Right, false),
                        "Left" => s.arrow(Direction::Left, false),
                        "Up" => s.arrow(Direction::Up, false),
                        "Down" => s.arrow(Direction::Down, false),
                        "Tab" => s.tab(true),
                        "ShiftTab" => s.tab(false),
                        "Enter" => s.confirm(true),
                        "ShiftEnter" => s.confirm(false),
                        "CtrlDown" => s.jump(Direction::Down, false),
                        "ShiftRight" => s.arrow(Direction::Right, true),
                        "Home" => s.home(false),
                        _ => unreachable!(),
                    }
                    s.active().to_string()
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            keys(
                &mut s,
                &[
                    "Right", "Right", "Right", "Right", "Down", "Down", "Left", "Up"
                ]
            ),
            ["D2", "E3", "B4", "C5", "D2", "E3", "D2", "C5"]
        );
        assert_eq!(
            keys(&mut s, &["Tab", "Tab", "Enter", "Enter", "ShiftTab"]),
            ["B8", "B2", "B4", "B8", "C5"]
        );
        s.select(at("D2"), false);
        assert_eq!(
            keys(&mut s, &["ShiftEnter", "ShiftTab", "Left", "Left"]),
            ["C5", "B4", "E3", "D2"]
        );
        s.select(at("B2"), false);
        assert_eq!(keys(&mut s, &["CtrlDown", "ShiftRight"]), ["B2", "B2"]);
        assert_eq!(s.selection(), CellRange::single(at("B2")));
        s.select(at("C5"), false);
        assert_eq!(keys(&mut s, &["Home"]), ["B2"]);
        // Clicks on locked cells do nothing.
        s.click(at("C2"), false);
        assert_eq!(s.active(), at("B2"));
        // With nothing selectable, the keys move nothing.
        s.unprotect_sheet("").unwrap();
        let p = SheetProtection {
            select_locked_cells: false,
            select_unlocked_cells: false,
            ..SheetProtection::default()
        };
        s.protect_sheet(p, "");
        assert_eq!(keys(&mut s, &["Right", "Tab", "Enter"]), ["B2", "B2", "B2"]);
    }

    #[test]
    fn typing_in_a_range_with_a_password_asks_for_it() {
        let mut s = state();
        s.book.set_protected_ranges(
            s.sheet,
            vec![
                zcel_core::ProtectedRange {
                    name: "One".into(),
                    ranges: vec![CellRange::new(at("A1"), at("A3"))],
                    password: Some(PasswordHash::legacy("one")),
                    file_extras: Vec::new(),
                    unlocked: false,
                },
                zcel_core::ProtectedRange {
                    name: "Same".into(),
                    ranges: vec![CellRange::new(at("C1"), at("C3"))],
                    password: Some(PasswordHash::new("one")),
                    file_extras: Vec::new(),
                    unlocked: false,
                },
            ],
        );
        s.protect_sheet(SheetProtection::default(), "");
        s.select(at("A1"), false);
        s.type_text("5");
        assert!(s.editor().is_none());
        assert_eq!(s.take_unlock_request().as_deref(), Some("One"));
        assert_eq!(s.take_refusal(), None, "asked, not refused");
        assert_eq!(s.unlock_range("One"), Err(WRONG_RANGE_PASSWORD));
        // The right password opens it and the typing carries on.
        s.unlock_range("one").unwrap();
        assert_eq!(s.editor().map(|e| e.buffer.text()), Some("5"));
        s.confirm(true);
        assert_eq!(s.input(at("A1")).as_deref(), Some("5"));
        // Every range of the sheet under that password is open now.
        s.select(at("C2"), false);
        s.type_text("7");
        s.confirm(true);
        assert_eq!(s.input(at("C2")).as_deref(), Some("7"));
        assert_eq!(s.take_unlock_request(), None);
        // A paste into a locked range asks too, and does nothing; locked
        // cells outside any range are refused as before.
        s.unprotect_sheet("").unwrap();
        s.protect_sheet(SheetProtection::default(), "");
        s.select(at("C2"), false);
        s.delete();
        assert_eq!(s.input(at("C2")).as_deref(), Some("7"));
        assert_eq!(s.take_unlock_request().as_deref(), Some("Same"));
        s.cancel_unlock();
        s.select(at("B1"), false);
        s.type_text("x");
        assert_eq!(s.take_unlock_request(), None);
        assert_eq!(s.take_refusal().as_deref(), Some(LOCKED));
        // F2 asks as well, and edits once unlocked.
        s.select(at("A2"), false);
        s.begin_edit();
        assert!(s.editor().is_none());
        assert!(s.take_unlock_request().is_some());
        s.unlock_range("one").unwrap();
        assert!(s.editor().is_some());
    }

    #[test]
    fn protected_ranges_follow_inserted_and_deleted_lines() {
        let mut s = state();
        s.book.set_protected_ranges(
            s.sheet,
            vec![zcel_core::ProtectedRange {
                name: "Box".into(),
                ranges: vec![CellRange::new(at("B3"), at("D6"))],
                password: None,
                file_extras: Vec::new(),
                unlocked: false,
            }],
        );
        let ranges = |s: &GridState| {
            s.book
                .protected_ranges(s.sheet)
                .iter()
                .flat_map(|r| r.ranges.iter().map(ToString::to_string))
                .collect::<Vec<_>>()
        };
        s.select(at("A7"), false);
        s.insert_lines(Axis::Rows).unwrap();
        assert_eq!(ranges(&s), ["B3:D7"], "the line just after grows it");
        s.select(at("C1"), false);
        s.insert_lines(Axis::Cols).unwrap();
        assert_eq!(ranges(&s), ["B3:E7"]);
        s.undo();
        s.undo();
        assert_eq!(ranges(&s), ["B3:D6"]);
        s.select(at("A1"), false);
        s.select(at("A9"), true);
        s.delete_lines(Axis::Rows).unwrap();
        assert!(ranges(&s).is_empty(), "a range all deleted goes");
        s.undo();
        assert_eq!(ranges(&s), ["B3:D6"]);
    }

    /// What Excel lets be done to a shape on a protected sheet goes by the
    /// shape's own Locked and Lock text.
    #[test]
    fn unlocked_objects_change_on_a_protected_sheet() {
        use zcel_core::shape::gallery::by_label;
        let mut s = GridState::new(zcel_core::Book::new());
        // Locked with its text free, unlocked with it locked, and two
        // unlocked altogether.
        let ids = [(true, false), (false, true), (false, false), (false, false)]
            .into_iter()
            .enumerate()
            .map(|(i, (locked, text_locked))| {
                let rect = crate::state::Rect {
                    x: 20. + 100. * i as f32,
                    y: 20.,
                    w: 60.,
                    h: 40.,
                };
                assert!(s.insert_shape(by_label("Oval").unwrap(), rect, (false, false)));
                let mut drawing = s.selected_drawing().unwrap().clone();
                (drawing.rules.locked, drawing.rules.text_locked) = (locked, text_locked);
                let id = drawing.id;
                s.book.set_drawing(s.sheet, drawing);
                id
            })
            .collect::<Vec<_>>();
        s.protect_sheet(SheetProtection::default(), "");
        let refused = |s: &mut GridState| s.take_refusal().as_deref() == Some(OBJECTS);
        // The locked one is selected for its text alone.
        s.select_drawing(Some(ids[0]));
        assert!(!s.move_drawings(10., 0.) && refused(&mut s));
        assert!(!s.name_drawing(ids[0], "Else") && refused(&mut s));
        assert!(s.may_type_in_drawing(ids[0]) && s.type_in_shape(ids[0], "typed"));
        s.delete_drawing();
        assert!(refused(&mut s));
        // The unlocked one is moved, and its text is not typed.
        s.select_drawing(Some(ids[1]));
        assert!(s.move_drawings(10., 0.) && s.name_drawing(ids[1], "Mine"));
        assert!(!s.type_in_shape(ids[1], "no") && refused(&mut s));
        assert!(!s.may_type_in_drawing(ids[1]) && refused(&mut s));
        // Nothing new comes, but two unlocked ones become one.
        let rect = s.anchor_rect(&s.selected_drawing().unwrap().anchor);
        assert!(!s.insert_shape(by_label("Oval").unwrap(), rect, (false, false)));
        assert!(refused(&mut s));
        s.select_drawings(&ids[2..]);
        assert!(s.group_drawings(None) && !s.selected_drawing().unwrap().is_locked());
        assert!(s.ungroup_drawings());
        s.delete_drawing();
        assert_eq!((s.drawings().count(), s.take_refusal()), (2, None));
        s.undo();
        assert_eq!(s.drawings().count(), 4);
        // Locked altogether, it is not selected, nor reached with Tab.
        s.unprotect_sheet("").unwrap();
        let mut drawing = s.book.drawing(s.sheet, ids[0]).unwrap().clone();
        drawing.rules.text_locked = true;
        s.book.set_drawing(s.sheet, drawing);
        s.protect_sheet(SheetProtection::default(), "");
        s.select_drawing(Some(ids[0]));
        assert!(s.selected_drawing().is_none() && s.take_refusal().is_none());
        s.select_drawing(Some(ids[1]));
        for _ in 0..4 {
            assert!(s.next_drawing(true));
            assert_ne!(s.selected_drawing().unwrap().id, ids[0]);
        }
    }

    /// A locked form control can be used on a protected sheet, and that is
    /// all: it is not renamed, nor hidden in the Selection Pane.
    #[test]
    fn a_locked_control_is_used_and_nothing_else() {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../zcel_io/tests/fixtures/excel-oracle/form-controls.xlsx");
        let mut s = GridState::new(zcel_io::load(&file).unwrap().book);
        let spin = s.drawings().find(|d| d.name == "Spin").unwrap().id;
        s.protect_sheet(SheetProtection::default(), "");
        let refused = |s: &mut GridState| s.take_refusal().as_deref() == Some(OBJECTS);
        assert!(!s.show_drawing(spin, false) && refused(&mut s));
        assert!(!s.name_drawing(spin, "Else") && refused(&mut s));
        assert!(!s.show_drawings(false) && refused(&mut s));
        let now = s.book.drawing(s.sheet, spin).unwrap();
        assert!(!now.hidden && now.name == "Spin");
    }

    /// Seen in Excel 365: the text of a locked shape that is free is
    /// formatted too, and a shape as high as its text grows with it.
    #[test]
    fn a_locked_shape_grows_with_its_free_text() {
        use zcel_io::shapes::{LetterEdit, ShapeEdit, wordart_styles};
        let mut s = state();
        assert!(s.insert_wordart(&wordart_styles()[0]));
        let mut drawing = s.selected_drawing().unwrap().clone();
        (drawing.rules.locked, drawing.rules.text_locked) = (true, false);
        let id = drawing.id;
        s.book.set_drawing(s.sheet, drawing);
        s.protect_sheet(SheetProtection::default(), "");
        s.select_drawing(Some(id));
        let rect = |s: &GridState| s.anchor_rect(&s.selected_drawing().unwrap().anchor);
        let first = rect(&s);
        assert!(s.edit_shapes(&[ShapeEdit::Letters(LetterEdit::Size(80.))]));
        let larger = rect(&s);
        assert!(larger.h > first.h + 10. && s.take_refusal().is_none());
        assert!(s.type_in_shape(id, "Your text here\nand here"));
        assert!(rect(&s).h > larger.h + 10.);
        // Its place and its size are still kept.
        assert!(!s.move_drawings(10., 0.));
        s.place_drawing(id, crate::state::Rect::default());
        assert!(rect(&s).h > larger.h + 10.);
        s.undo();
        s.undo();
        assert_eq!(rect(&s), first);
    }

    /// A chart does not get onto a protected sheet from another.
    #[test]
    fn a_chart_is_not_moved_to_a_protected_sheet() {
        let mut s = state();
        s.book.set_input(s.sheet, at("A1"), "1").unwrap();
        let home = s.sheet;
        let other = s.book.add_sheet(Some("Kept"), None).unwrap();
        s.book
            .set_sheet_protection(other, Some(SheetProtection::default()));
        s.select(at("A1"), false);
        s.select(at("A2"), true);
        s.insert_chart(zcel_core::chart::ChartType::Column).unwrap();
        let place = super::super::chart_design::ChartPlace::ObjectIn(other);
        let _ = s.move_chart(place);
        assert_eq!(s.take_refusal().as_deref(), Some(OBJECTS));
        let count = |s: &GridState, sheet| s.book.drawings(sheet).count();
        assert_eq!((count(&s, home), count(&s, other)), (1, 0));
        assert_eq!(s.sheet, home);
    }

    #[test]
    fn drags_protection_would_refuse_do_not_start() {
        let mut s = protected();
        assert!(!s.may_resize(Axis::Cols));
        assert_eq!(s.take_refusal().as_deref(), Some(COLUMNS));
        assert!(!s.may_resize(Axis::Rows));
        assert_eq!(s.take_refusal().as_deref(), Some(ROWS));
        assert!(!s.may_add_drawing());
        assert_eq!(s.take_refusal().as_deref(), Some(OBJECTS));
        // Unlocked cells may be picked up; locked ones may not.
        s.select(at("B1"), false);
        s.select(at("B2"), true);
        assert!(s.may_move_selection());
        s.select(at("A1"), false);
        assert!(!s.may_move_selection());
        assert_eq!(s.take_refusal().as_deref(), Some(LOCKED));
        s.unprotect_sheet("pw").unwrap();
        let allow = SheetProtection {
            format_columns: true,
            edit_objects: true,
            ..SheetProtection::default()
        };
        s.protect_sheet(allow, "");
        assert!(s.may_resize(Axis::Cols));
        assert!(s.may_add_drawing());
        assert!(!s.may_resize(Axis::Rows));
    }
}
