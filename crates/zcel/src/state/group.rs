//! Several sheets selected at once, a group: Ctrl+click and Shift+click
//! on the tabs, Select All Sheets and Ungroup Sheets. What is typed,
//! cleared, filled, pasted, formatted, sized, hidden, inserted or deleted
//! on the sheet shown is then done to the same cells of every sheet of
//! the group, as one undoable step, and Fill > Across Worksheets copies
//! the selection to them.
//!
//! The group is the window's, like the selection: each window of a book
//! has its own. What Excel does with a group was read from Excel 365
//! through COM (`Worksheet.Select(False)` and `ExecuteMso`): a format
//! is laid over what each sheet has, a toggle goes by the active cell of
//! the sheet shown, the sheets share the selection, and one Undo takes
//! the change back on all of them and leaves them grouped.

use zcel_core::{Axis, CellInput, CellRange, CellRef, ColWidth, RowHeight, SheetError, SheetId};

use super::{Change, FormatLayers, GridState};

/// What is said to a change to drawings while sheets are grouped.
pub(super) const NO_DRAWING: &str =
    "This command is not available while sheets are grouped. Ungroup the sheets first.";

/// The sheets selected with the one shown.
#[derive(Debug, Clone, Default)]
pub(super) struct Group {
    /// Every sheet of the group, the one shown among them, or none.
    sheets: Vec<SheetId>,
    /// Set while a command runs once for each sheet.
    spreading: bool,
}

/// What Fill > Across Worksheets copies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FillAcross {
    #[default]
    All,
    Contents,
    Formats,
}

impl Group {
    /// Whether a command is running once for each sheet of the group.
    pub(super) fn spreading(&self) -> bool {
        self.spreading
    }
}

impl GridState {
    /// The sheets grouped with the one shown, itself among them, in the
    /// book's order: none unless two or more are. A sheet since hidden
    /// or deleted is not counted, and a group the sheet shown is not in
    /// is no group.
    pub fn grouped_sheets(&self) -> Vec<SheetId> {
        if !self.group.sheets.contains(&self.sheet) {
            return Vec::new();
        }
        let mut sheets = self.book.visible_sheet_ids();
        sheets.retain(|s| self.group.sheets.contains(s));
        if sheets.len() < 2 {
            sheets.clear();
        }
        sheets
    }

    /// Whether sheets are grouped, which the title bar says.
    pub fn is_grouped(&self) -> bool {
        !self.grouped_sheets().is_empty()
    }

    /// Whether sheets are grouped; refuses a change to drawings if so. In
    /// Excel every command on them is grey then, and none can be selected.
    pub(super) fn refuse_group(&mut self) -> bool {
        if self.is_grouped() {
            self.refuse(NO_DRAWING);
        }
        self.is_grouped()
    }

    /// Whether `sheet`'s tab is drawn selected: the sheet shown, and
    /// those grouped with it.
    pub fn tab_selected(&self, sheet: SheetId) -> bool {
        sheet == self.sheet || self.grouped_sheets().contains(&sheet)
    }

    /// Forgets the group when `sheet`, about to be shown, is not of it.
    pub(super) fn leave_group_for(&mut self, sheet: SheetId) {
        if !self.group.sheets.contains(&sheet) {
            self.group.sheets.clear();
        }
    }

    /// Ctrl+Shift+Page Down (`delta` 1) and Ctrl+Shift+Page Up (-1): the
    /// next tab that way joins the group and is shown.
    pub fn group_toward(&mut self, delta: isize) {
        if !self.commit() {
            return;
        }
        let tabs = self.book.visible_sheet_ids();
        let here = tabs.iter().position(|s| *s == self.sheet);
        let next = here
            .and_then(|i| i.checked_add_signed(delta))
            .and_then(|i| tabs.get(i).copied());
        let Some(next) = next else {
            return;
        };
        let mut group = self.grouped_sheets();
        if group.is_empty() {
            group.push(self.sheet);
        }
        if !group.contains(&next) {
            group.push(next);
        }
        self.set_group(group);
        self.show_grouped(next);
    }

    /// Groups `sheets`. A drawing selected is let go: in a group only
    /// cells are.
    pub(super) fn set_group(&mut self, sheets: Vec<SheetId>) {
        self.group.sheets = sheets;
        if self.is_grouped() {
            self.drawing = None;
            self.also_drawings.1.clear();
        }
    }

    /// Ungroup Sheets: the sheet shown is the only one selected.
    pub fn ungroup_sheets(&mut self) {
        self.group.sheets.clear();
    }

    /// Select All Sheets.
    pub fn group_all_sheets(&mut self) {
        if !self.commit() {
            return;
        }
        self.set_group(self.book.visible_sheet_ids());
    }

    /// A click on `sheet`'s tab: shows it. A sheet of the group is shown
    /// with the group kept, unless every sheet is in the group, when the
    /// click ungroups, as in Excel; a sheet outside it ungroups.
    pub fn click_sheet(&mut self, sheet: SheetId) {
        let group = self.grouped_sheets();
        let all = group.len() == self.book.visible_sheet_ids().len();
        if sheet == self.sheet {
            return;
        }
        if group.contains(&sheet) && !all {
            self.show_grouped(sheet);
        } else {
            self.ungroup_sheets();
            self.switch_sheet(sheet);
        }
    }

    /// A right-click on `sheet`'s tab: as a click, but that a sheet of
    /// the group never ungroups, so the menu is for all of them.
    pub fn menu_sheet(&mut self, sheet: SheetId) {
        if self.grouped_sheets().contains(&sheet) {
            self.show_grouped(sheet);
        } else {
            self.click_sheet(sheet);
        }
    }

    /// Ctrl+click on `sheet`'s tab: adds it to the group, or takes it
    /// out. Taking out the sheet shown shows the next of the group; the
    /// only sheet selected stays.
    pub fn ctrl_click_sheet(&mut self, sheet: SheetId) {
        if !self.commit() || !self.book.visible_sheet_ids().contains(&sheet) {
            return;
        }
        let mut group = self.grouped_sheets();
        if group.is_empty() {
            group.push(self.sheet);
        }
        if let Some(i) = group.iter().position(|s| *s == sheet) {
            if group.len() < 2 {
                return;
            }
            group.remove(i);
            if sheet == self.sheet {
                let next = group[i.min(group.len() - 1)];
                self.group.sheets.clone_from(&group);
                self.show_grouped(next);
            }
        } else {
            group.push(sheet);
        }
        self.set_group(group);
    }

    /// Shift+click on `sheet`'s tab: the group is the sheets from the one
    /// shown to it.
    pub fn shift_click_sheet(&mut self, sheet: SheetId) {
        if !self.commit() {
            return;
        }
        let tabs = self.book.visible_sheet_ids();
        let (Some(a), Some(b)) = (
            tabs.iter().position(|s| *s == self.sheet),
            tabs.iter().position(|s| *s == sheet),
        ) else {
            return;
        };
        self.set_group(tabs[a.min(b)..=a.max(b)].to_vec());
    }

    /// Shows `sheet`, one of the group, with the cells selected on the
    /// sheet shown: the sheets of a group share the selection.
    fn show_grouped(&mut self, sheet: SheetId) {
        let group = std::mem::take(&mut self.group.sheets);
        let (anchor, extent, active) = (self.anchor, self.extent, self.active);
        let held = self.held_areas();
        self.switch_sheet(sheet);
        if self.sheet == sheet {
            (self.anchor, self.extent, self.active) = (anchor, extent, active);
            self.keep_areas(held);
            self.scroll_into_view(active);
        }
        self.group.sheets = group;
    }

    /// The sheets a command for cells is to be done to besides the one
    /// shown: the worksheets grouped with it, unless it is already running
    /// for one of them. Chart sheets have no cells and are passed over, as
    /// in Excel.
    pub(super) fn group_others(&self) -> Vec<SheetId> {
        let mut sheets = self.tabs_grouped();
        sheets.retain(|s| !self.book.is_chart_sheet(*s));
        sheets
    }

    /// [`GridState::group_others`] with the chart sheets, for what is done
    /// to the sheets' tabs.
    fn tabs_grouped(&self) -> Vec<SheetId> {
        if self.group.spreading {
            return Vec::new();
        }
        let mut sheets = self.grouped_sheets();
        sheets.retain(|s| *s != self.sheet);
        sheets
    }

    /// `input` for the cell `at` of the sheet shown and of every sheet
    /// grouped with it: what is typed goes into them all.
    pub(super) fn for_group(
        &self,
        at: CellRef,
        input: &CellInput,
    ) -> Vec<(SheetId, CellRef, CellInput)> {
        let mut inputs = vec![(self.sheet, at, input.clone())];
        let others = self.group_others();
        inputs.extend(others.into_iter().map(|s| (s, at, input.clone())));
        inputs
    }

    /// Runs `command` once for each sheet of the group, as one undoable
    /// step, when sheets are grouped: each in turn is the sheet shown
    /// while it runs, with the same cells selected, and the sheet really
    /// shown comes last, so what the command leaves selected stays.
    /// Should protection or anything else refuse it for one sheet, what
    /// it did for the others is taken back. Returns `false`, having done
    /// nothing, with no group (or from inside itself): the command then
    /// goes on as it always did.
    pub(super) fn over_group(&mut self, mut command: impl FnMut(&mut Self)) -> bool {
        self.over_group_while(|s| {
            command(s);
            true
        })
    }

    /// [`GridState::over_group`] for a command that may fail: one that
    /// returns `false` ends it, and what was done is taken back.
    pub(super) fn over_group_while(&mut self, command: impl FnMut(&mut Self) -> bool) -> bool {
        self.over_sheets(self.group_others(), command)
    }

    /// [`GridState::over_group`] for what is done to the sheets' tabs,
    /// which chart sheets have too.
    pub(super) fn over_tabs(&mut self, mut command: impl FnMut(&mut Self)) -> bool {
        self.over_sheets(self.tabs_grouped(), |s| {
            command(s);
            true
        })
    }

    /// Runs `command` for each of `others` and for the sheet shown.
    fn over_sheets(
        &mut self,
        others: Vec<SheetId>,
        mut command: impl FnMut(&mut Self) -> bool,
    ) -> bool {
        if others.is_empty() {
            return false;
        }
        if !self.commit() {
            return true;
        }
        let home = self.sheet;
        let was = (self.anchor, self.extent, self.active, self.origin);
        let held = self.held_areas();
        let (view, undo_len, refusals) = (self.view(), self.undo.len(), self.refusal_count());
        self.error = None;
        self.group.spreading = true;
        let mut done = true;
        for sheet in others.into_iter().chain([home]) {
            self.sheet = sheet;
            (self.anchor, self.extent, self.active, self.origin) = was;
            self.keep_areas(held.clone());
            if !command(self) || self.refusal_count() != refusals || self.error.is_some() {
                done = false;
                break;
            }
        }
        self.group.spreading = false;
        if self.sheet != home {
            self.sheet = home;
            (self.anchor, self.extent, self.active, self.origin) = was;
            self.keep_areas(held);
        }
        // The steps taken become one, each still done on its own sheet.
        let steps = self.undo.len().saturating_sub(undo_len);
        if steps > 0 {
            let mut parts: Vec<Change> = (0..steps).filter_map(|_| self.undo.pop()).collect();
            parts.reverse();
            let step = Change {
                parts,
                ..Change::at(view)
            };
            if done {
                self.undo.push(step);
            } else {
                let _ = self.revert(step);
            }
        }
        self.lay_out_after_steps();
        true
    }

    /// Runs `command`, which takes the sheet shown out of sight (Hide,
    /// Delete), for every sheet of the group, the one shown last, as one
    /// undoable step if it records any; the sheets are ungrouped by it,
    /// as in Excel. A group of every sheet is refused: a workbook keeps
    /// one sheet in sight. `None`, having done nothing, with no group.
    pub(super) fn each_grouped_sheet(
        &mut self,
        mut command: impl FnMut(&mut Self) -> Result<(), SheetError>,
    ) -> Option<Result<(), SheetError>> {
        let group = self.grouped_sheets();
        if group.is_empty() {
            return None;
        }
        if group.len() == self.book.visible_sheet_ids().len() {
            return Some(Err(SheetError::LastSheet));
        }
        let home = self.sheet;
        let (view, undo_len) = (self.view(), self.undo.len());
        self.ungroup_sheets();
        let mut result = Ok(());
        let others = group.iter().filter(|s| **s != home);
        for sheet in others.chain([&home]) {
            self.switch_sheet(*sheet);
            result = command(self);
            if result.is_err() {
                break;
            }
        }
        let steps = self.undo.len().saturating_sub(undo_len);
        if steps > 0 {
            let mut parts: Vec<Change> = (0..steps).filter_map(|_| self.undo.pop()).collect();
            parts.reverse();
            self.undo.push(Change {
                parts,
                ..Change::at(view)
            });
        }
        Some(result)
    }

    /// A column sized or shut by dragging on the sheet shown, whose
    /// setting was `before`: the sheets grouped with it take what it has
    /// now, in the same undoable step. Returns `false` with no group.
    pub(super) fn col_resized_in_group(&mut self, col: u32, before: Option<ColWidth>) -> bool {
        let home = self.sheet;
        let now = self.col_width_setting(col);
        let hidden = self.is_col_hidden(col);
        self.over_group(|s| {
            if s.sheet == home {
                return s.record_col_resize(col, before);
            }
            let before = s.col_width_setting(col);
            s.book.put_col_width(s.sheet, col, now);
            s.book.set_line_hidden(s.sheet, Axis::Cols, col, hidden);
            s.record_col_resize(col, before);
        })
    }

    /// [`GridState::col_resized_in_group`] for a row.
    pub(super) fn row_resized_in_group(&mut self, row: u32, before: Option<RowHeight>) -> bool {
        let home = self.sheet;
        let now = self.row_height_setting(row);
        let hidden = self.is_row_hidden(row);
        self.over_group(|s| {
            if s.sheet == home {
                return s.record_row_resize(row, before);
            }
            let before = s.row_height_setting(row);
            s.book.set_row_height(s.sheet, row, now);
            s.book.set_line_hidden(s.sheet, Axis::Rows, row, hidden);
            s.record_row_resize(row, before);
        })
    }

    /// Fill > Across Worksheets: the cells selected on the sheet shown
    /// are copied to the same cells of every sheet grouped with it, their
    /// contents, their formats or both, as one undoable step. As in
    /// Excel a formula is copied as it reads, so it reads the sheet it
    /// lands on, and column widths, notes and the rest stay behind.
    /// Returns `false` with no group.
    pub fn fill_across_sheets(&mut self, what: FillAcross) -> bool {
        if !self.commit() {
            return false;
        }
        let others = self.group_others();
        if others.is_empty() {
            return false;
        }
        let home = self.sheet;
        let areas = self.areas();
        self.over_group(|s| {
            if s.sheet != home {
                s.fill_from(home, &areas, what);
            }
        });
        true
    }

    /// Copies `areas` of the sheet `from` onto the same cells of the
    /// sheet shown, as one step.
    fn fill_from(&mut self, from: SheetId, areas: &[CellRange], what: FillAcross) {
        let to = self.sheet;
        let view = self.view();
        let mut edits = Vec::new();
        let mut layers = None;
        if what != FillAcross::Contents {
            layers = Some(FormatLayers::capture(&self.book, to));
            for area in areas {
                let _ = self.book.paint_formats(from, *area, to, *area);
            }
        }
        if what != FillAcross::Formats {
            for area in areas {
                // What the cells there hold goes, and the source's comes.
                let there = self.book.inputs_in(to, *area);
                let gone = there
                    .into_iter()
                    .filter(|(at, _)| self.book.input(from, *at).is_none())
                    .map(|(at, _)| (to, at, CellInput::Typed(String::new())));
                edits.extend(gone.collect::<Vec<_>>());
                let come = self.book.inputs_in(from, *area);
                edits.extend(come.into_iter().map(|(at, text)| {
                    let shown = self.book.get(from, at);
                    (to, at, self.book.copied_input(text.into_owned(), shown))
                }));
            }
        }
        if edits.is_empty() && layers.is_none() {
            return;
        }
        let inverse = self.book.apply_inputs(&edits);
        self.revision += 1;
        self.push_change(Change {
            edits: inverse,
            formats: layers.map(super::FormatStep::Layers),
            ..Change::at(view)
        });
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, Color, StylePatch};

    use super::*;
    use crate::state::FontToggle;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    #[test]
    fn no_drawing_is_selected_in_a_group() {
        let (mut s, ids) = four();
        s.set_cell(at("A1"), "1").unwrap();
        s.set_cell(at("A2"), "2").unwrap();
        s.insert_chart(zcel_core::chart::ChartType::Column).unwrap();
        let id = s.selected_drawing().expect("a new chart is selected").id;
        s.ctrl_click_sheet(ids[1]);
        assert!(s.is_grouped());
        assert!(s.selected_drawing().is_none(), "grouping lets go of it");
        s.select_drawing(Some(id));
        assert!(!s.delete_drawing(), "Delete is for cells");
        assert_eq!(s.drawings().count(), 1);
        s.ungroup_sheets();
        s.select_drawing(Some(id));
        assert!(s.selected_drawing().is_some());
    }

    /// A book of four sheets, the first shown.
    fn four() -> (GridState, Vec<SheetId>) {
        let mut s = GridState::new(Book::new());
        for _ in 0..3 {
            s.add_sheet();
        }
        let ids = s.book.sheet_ids();
        s.switch_sheet(ids[0]);
        (s, ids)
    }

    fn typed(s: &mut GridState, cell: &str, text: &str) {
        s.select(at(cell), false);
        s.type_text(text);
        assert!(s.commit());
    }

    fn input(s: &GridState, sheet: SheetId, cell: &str) -> String {
        s.book.input(sheet, at(cell)).unwrap_or_default().into()
    }

    /// Read from Excel 365, two sheets grouped: AutoSum with cells
    /// selected writes on both, and Clear Comments and Notes, Delete
    /// Note, Clear Hyperlinks and Ctrl+8 are done to both.
    #[test]
    fn autosum_and_what_clears_go_to_every_sheet_of_the_group() {
        let (mut s, ids) = four();
        s.shift_click_sheet(ids[1]);
        for (cell, text) in [("A1", "1"), ("A2", "2"), ("B1", "3"), ("B2", "4")] {
            typed(&mut s, cell, text);
        }
        let function = zcel_core::autosum::AutoSumFunction::Sum;
        s.select(at("A1"), false);
        s.select(at("B3"), true);
        s.auto_sum(function).unwrap();
        for sheet in &ids[..2] {
            assert_eq!(input(&s, *sheet, "A3"), "=SUM(A1:A2)");
            assert_eq!(input(&s, *sheet, "B3"), "=SUM(B1:B2)");
        }
        assert_eq!(input(&s, ids[2], "A3"), "");
        s.undo();
        for sheet in &ids[..2] {
            assert_eq!(input(&s, *sheet, "A3"), "");
        }

        s.ungroup_sheets();
        for sheet in &ids[..2] {
            s.switch_sheet(*sheet);
            s.select(at("D1"), false);
            s.set_hyperlink("https://example.org/", None).unwrap();
            s.set_note("a note").unwrap();
        }
        s.shift_click_sheet(ids[0]);
        s.select(at("D1"), false);
        let notes = |s: &GridState| {
            let on = |sheet: &SheetId| s.book.notes(*sheet).map_or(0, |n| n.len());
            [on(&ids[0]), on(&ids[1])]
        };
        assert_eq!(notes(&s), [1, 1]);
        s.clear_notes().unwrap();
        assert_eq!(notes(&s), [0, 0]);
        s.undo();
        assert_eq!(notes(&s), [1, 1]);
        s.delete_note().unwrap();
        assert_eq!(notes(&s), [0, 0]);
        s.undo();
        assert_eq!(notes(&s), [1, 1]);
        let links = |s: &GridState| {
            let on = |sheet: &SheetId| s.book.hyperlink_at(*sheet, at("D1")).is_some();
            [on(&ids[0]), on(&ids[1])]
        };
        assert_eq!(links(&s), [true, true]);
        s.clear_hyperlink();
        assert_eq!(links(&s), [false, false]);
        s.undo();
        assert_eq!(links(&s), [true, true]);

        s.toggle_outline_symbols();
        let shown = |s: &GridState, i: usize| s.book.show_outline_symbols(ids[i]);
        assert_eq!(
            [shown(&s, 0), shown(&s, 1), shown(&s, 2)],
            [false, false, true]
        );
    }

    #[test]
    fn typing_in_a_group_keeps_an_array_on_another_sheet_whole() {
        let (mut s, ids) = four();
        let block = CellRange::new(at("B1"), at("B3"));
        s.book
            .set_array_formula(ids[1], block, "=ROW(A1:A3)")
            .unwrap();
        s.shift_click_sheet(ids[1]);
        s.select(at("B2"), false);
        s.type_text("7");
        assert!(!s.commit());
        assert_eq!(s.error(), Some("You can't change part of an array"));
        assert_eq!(input(&s, ids[0], "B2"), "");
        assert_eq!(s.book.fixed_array(ids[1], at("B2")), Some(block));
        s.cancel();
        s.ungroup_sheets();
        typed(&mut s, "B2", "7");
        assert_eq!(input(&s, ids[0], "B2"), "7");
    }

    /// Excel 365: with two sheets grouped, an array entered over C1:C3
    /// is on both, each reading its own cells; where one has part of
    /// another array there it is refused, and neither takes it.
    #[test]
    fn an_array_goes_to_every_sheet_of_a_group() {
        let (mut s, ids) = four();
        for (sheet, n) in ids.iter().zip(["1", "2"]) {
            s.book.set_input(*sheet, at("A1"), n).unwrap();
        }
        s.shift_click_sheet(ids[1]);
        let block = CellRange::new(at("C1"), at("C3"));
        let enter = |s: &mut GridState| {
            s.select(block.start, false);
            s.select(block.end, true);
            s.type_text("=A1*{2;3;4}");
            s.confirm_array();
        };
        let steps = s.undo.len();
        enter(&mut s);
        assert!(s.is_grouped());
        assert_eq!(s.undo.len(), steps + 1);
        let shown = |s: &GridState, i: usize| s.book.display(ids[i], at("C3"));
        assert_eq!(shown(&s, 0).as_deref(), Some("4"));
        assert_eq!(shown(&s, 1).as_deref(), Some("8"));
        assert_eq!(shown(&s, 2), None, "not in the group");
        s.undo();
        for sheet in &ids[..2] {
            assert_eq!(s.book.fixed_array(*sheet, at("C1")), None);
        }
        s.redo();
        assert_eq!(s.book.fixed_array(ids[1], at("C2")), Some(block));
        s.undo();

        let lower = CellRange::new(at("C3"), at("C5"));
        s.book
            .set_array_formula(ids[1], lower, "=ROW(A1:A3)")
            .unwrap();
        enter(&mut s);
        assert_eq!(s.error(), Some("You can't change part of an array"));
        assert!(s.editor().is_some());
        assert_eq!(s.book.fixed_array(ids[0], at("C1")), None);
        assert_eq!(s.book.fixed_array(ids[1], at("C3")), Some(lower));
    }

    /// Excel 365: Delete Comment in a group takes the thread of the
    /// active cell off the sheet shown, and the thread or the note there
    /// off the others, replies and all.
    #[test]
    fn a_thread_is_deleted_on_every_sheet_of_a_group() {
        let (mut s, ids) = four();
        for sheet in &ids[..3] {
            s.switch_sheet(*sheet);
            s.select(at("B2"), false);
            s.start_thread("asked").unwrap();
            s.reply_to_thread("answered").unwrap();
        }
        s.switch_sheet(ids[1]);
        s.select(at("D4"), false);
        s.set_note("a note").unwrap();
        s.switch_sheet(ids[0]);
        s.select(at("D4"), false);
        s.start_thread("asked").unwrap();
        s.shift_click_sheet(ids[1]);
        let has = |s: &GridState, cell: &str| {
            [0, 1, 2].map(|i| s.book.note_at(ids[i], at(cell)).is_some())
        };
        s.select(at("B2"), false);
        s.delete_thread_comment(1).unwrap();
        assert_eq!(has(&s, "B2"), [true; 3], "a reply is the sheet's own");
        let steps = s.undo.len();
        s.delete_thread_comment(0).unwrap();
        assert_eq!(has(&s, "B2"), [false, false, true]);
        assert_eq!(s.undo.len(), steps + 1);
        s.undo();
        assert_eq!(has(&s, "B2"), [true; 3]);
        s.select(at("D4"), false);
        s.delete_thread_comment(0).unwrap();
        assert_eq!(has(&s, "D4"), [false; 3]);
    }

    #[test]
    fn page_layout_view_and_its_rulers_are_the_groups() {
        use zcel_core::SheetViewMode;
        let (mut s, ids) = four();
        s.set_viewport(600., 800.);
        s.select(at("C5"), false);
        s.split_view();
        assert!(s.split().is_some());
        s.switch_sheet(ids[1]);
        s.shift_click_sheet(ids[0]);
        s.set_view_mode(SheetViewMode::PageLayout);
        s.set_show_rulers(false);
        s.set_page_whitespace_hidden(true);
        for sheet in &ids[..2] {
            assert!(!s.book.show_ruler(*sheet));
            assert!(!s.book.show_white_space(*sheet));
        }
        assert!(s.book.show_ruler(ids[2]) && s.book.show_white_space(ids[2]));
        s.click_sheet(ids[0]);
        assert!(s.in_page_layout() && s.split().is_none());
    }

    /// Read from Excel 365: with Sheet1 to Sheet3 grouped, showing Sheet2
    /// keeps the group and showing Sheet4 ends it; with every sheet
    /// grouped, showing another ends it.
    #[test]
    fn tabs_group_and_ungroup_as_excels_do() {
        let (mut s, ids) = four();
        assert!(!s.is_grouped());
        s.shift_click_sheet(ids[2]);
        assert_eq!(s.grouped_sheets(), ids[..3]);
        s.click_sheet(ids[1]);
        assert_eq!(s.sheet(), ids[1]);
        assert_eq!(s.grouped_sheets(), ids[..3], "inside, the group stays");
        s.click_sheet(ids[3]);
        assert_eq!(s.sheet(), ids[3]);
        assert!(!s.is_grouped(), "outside, it goes");

        s.group_all_sheets();
        assert_eq!(s.grouped_sheets(), ids);
        s.menu_sheet(ids[0]);
        assert_eq!(s.grouped_sheets(), ids, "a right-click keeps it");
        s.click_sheet(ids[2]);
        assert!(!s.is_grouped(), "all grouped, a click ungroups");
        assert_eq!(s.sheet(), ids[2]);

        // Ctrl+click adds and takes out; the sheet shown gives way to
        // the next of the group.
        s.ctrl_click_sheet(ids[0]);
        assert_eq!(s.grouped_sheets(), [ids[0], ids[2]]);
        assert!(s.tab_selected(ids[0]) && !s.tab_selected(ids[1]));
        s.ctrl_click_sheet(ids[3]);
        s.ctrl_click_sheet(ids[2]);
        assert_eq!(s.sheet(), ids[3]);
        assert_eq!(s.grouped_sheets(), [ids[0], ids[3]]);
        s.ctrl_click_sheet(ids[0]);
        assert!(!s.is_grouped());
        s.ctrl_click_sheet(ids[3]);
        assert_eq!(s.sheet(), ids[3], "the last one stays");
        // A sheet hidden or deleted is out of the group.
        s.group_all_sheets();
        s.book
            .set_sheet_visibility(ids[0], zcel_core::SheetVisibility::Hidden)
            .unwrap();
        assert_eq!(s.grouped_sheets(), ids[1..]);
        s.ungroup_sheets();
        assert!(!s.is_grouped());
        // The keys group toward the next tab; a sheet outside the group,
        // shown any way, ends it for good.
        s.switch_sheet(ids[1]);
        s.group_toward(1);
        s.group_toward(1);
        assert_eq!((s.sheet(), s.grouped_sheets()), (ids[3], ids[1..].to_vec()));
        s.group_toward(1);
        assert_eq!(s.grouped_sheets(), ids[1..], "no tab further");
        s.switch_sheet(ids[2]);
        assert_eq!(s.grouped_sheets(), ids[1..]);
        s.book
            .set_sheet_visibility(ids[0], zcel_core::SheetVisibility::Visible)
            .unwrap();
        s.switch_sheet(ids[0]);
        s.switch_sheet(ids[2]);
        assert!(!s.is_grouped());
    }

    /// Read from Excel 365 (`ExecuteMso` over Sheet1 and Sheet2 grouped):
    /// typing and Clear Contents reach both sheets and not a third, one
    /// Undo takes them back from both, and the group is still there.
    #[test]
    fn what_is_typed_and_cleared_goes_to_every_sheet_of_the_group() {
        let (mut s, ids) = four();
        s.switch_sheet(ids[1]);
        typed(&mut s, "A1", "b1");
        s.switch_sheet(ids[0]);
        s.ctrl_click_sheet(ids[1]);
        typed(&mut s, "A2", "=A1&\"!\"");
        typed(&mut s, "B1", "x");
        for sheet in &ids[..2] {
            assert_eq!(input(&s, *sheet, "A2"), "=A1&\"!\"");
            assert_eq!(input(&s, *sheet, "B1"), "x");
        }
        assert_eq!(input(&s, ids[2], "B1"), "");
        // The formula reads the sheet it is on.
        assert_eq!(s.book.display(ids[1], at("A2")).as_deref(), Some("b1!"));
        s.undo();
        assert_eq!(input(&s, ids[0], "B1"), "");
        assert_eq!(input(&s, ids[1], "B1"), "");
        assert!(s.is_grouped());
        s.redo();
        assert_eq!(input(&s, ids[1], "B1"), "x");

        s.select(at("A1"), false);
        s.select(at("B2"), true);
        s.clear_contents();
        for sheet in &ids[..2] {
            assert_eq!(input(&s, *sheet, "A1"), "");
            assert_eq!(input(&s, *sheet, "A2"), "");
        }
        s.undo();
        assert_eq!(input(&s, ids[1], "A1"), "b1");
        assert_eq!(input(&s, ids[0], "B1"), "x");
        assert_eq!(s.sheet(), ids[0]);
    }

    /// Read from Excel 365: Bold over a group is laid over what each
    /// sheet has (Sheet2!A1 stays italic and red), goes by the active
    /// cell of the sheet shown (with Sheet2 shown and its B2 bold, Bold
    /// takes it off on both), and one Undo puts both sheets back.
    /// Read from Excel 365: with a chart sheet grouped with two
    /// worksheets, Bold goes to the worksheets.
    #[test]
    fn a_chart_sheet_in_the_group_is_passed_over() {
        let (mut s, ids) = four();
        typed(&mut s, "A1", "1");
        s.insert_chart_sheet().unwrap();
        let chart = s.sheet();
        s.switch_sheet(ids[0]);
        s.ctrl_click_sheet(ids[1]);
        s.ctrl_click_sheet(chart);
        assert_eq!(s.grouped_sheets().len(), 3);
        typed(&mut s, "B1", "x");
        assert_eq!(input(&s, ids[0], "B1"), "x");
        assert_eq!(input(&s, ids[1], "B1"), "x");
        s.toggle_font(FontToggle::Bold);
        assert!(s.book.style_at(ids[1], at("B1")).bold);
        // The tab is the chart sheet's too.
        let red = Some(Color::rgb(0xFF0000));
        s.set_tab_color(red);
        assert_eq!(s.book.tab_color(chart), red);
        s.undo();
        assert_eq!(s.book.tab_color(chart), None);
        s.undo();
        s.undo();
        assert_eq!(input(&s, ids[1], "B1"), "");
    }

    #[test]
    fn a_format_is_laid_over_each_sheet_of_the_group() {
        let (mut s, ids) = four();
        let red = Color::rgb(0xFF0000);
        s.book.set_style(
            ids[1],
            CellRange::single(at("A1")),
            StylePatch {
                italic: Some(true),
                fill: Some(Some(red)),
                ..StylePatch::default()
            },
        );
        s.book.set_style(
            ids[1],
            CellRange::single(at("B2")),
            StylePatch {
                bold: Some(true),
                ..StylePatch::default()
            },
        );
        s.ctrl_click_sheet(ids[1]);
        s.select(at("A1"), false);
        s.select(at("B2"), true);
        s.toggle_font(FontToggle::Bold);
        let style = |s: &GridState, sheet, cell: &str| s.book.style_at(sheet, at(cell));
        assert!(style(&s, ids[0], "A1").bold && style(&s, ids[1], "A1").bold);
        assert!(style(&s, ids[1], "A1").italic);
        assert_eq!(style(&s, ids[1], "A1").fill, Some(red));
        assert!(!style(&s, ids[2], "A1").bold);
        s.undo();
        assert!(!style(&s, ids[0], "A1").bold && !style(&s, ids[1], "A1").bold);
        assert!(style(&s, ids[1], "B2").bold);
        assert!(s.is_grouped());
        // The sheets share the selection.
        s.click_sheet(ids[1]);
        assert_eq!(s.selection(), CellRange::new(at("A1"), at("B2")));
        s.select(at("B2"), false);
        s.toggle_font(FontToggle::Bold);
        assert!(!style(&s, ids[0], "B2").bold && !style(&s, ids[1], "B2").bold);
        // A number format and a border likewise.
        s.set_number_format(zcel_core::NumberFormat::new("0.00"));
        assert_eq!(
            s.book.format_at(ids[0], at("B2")).map(|f| f.code()),
            Some("0.00")
        );
        s.set_bottom_border(zcel_core::Border::thin());
        assert!(style(&s, ids[0], "B2").borders.bottom.is_some());
        s.undo();
        assert!(style(&s, ids[0], "B2").borders.bottom.is_none());
        assert!(style(&s, ids[1], "B2").borders.bottom.is_none());
    }

    /// Read from Excel 365: a row inserted or deleted, a column width
    /// and Hide go to both sheets of a group, each one Undo.
    #[test]
    fn rows_and_columns_change_on_every_sheet_of_the_group() {
        let (mut s, ids) = four();
        s.switch_sheet(ids[1]);
        typed(&mut s, "A1", "b1");
        typed(&mut s, "A2", "b2");
        s.switch_sheet(ids[0]);
        typed(&mut s, "A1", "a1");
        typed(&mut s, "A2", "a2");
        s.ctrl_click_sheet(ids[1]);
        s.select(at("A2"), false);
        s.insert_lines(Axis::Rows).unwrap();
        assert_eq!(input(&s, ids[0], "A3"), "a2");
        assert_eq!(input(&s, ids[1], "A3"), "b2");
        s.undo();
        assert_eq!(input(&s, ids[0], "A2"), "a2");
        assert_eq!(input(&s, ids[1], "A2"), "b2");
        s.select(at("A1"), false);
        s.delete_lines(Axis::Rows).unwrap();
        assert_eq!(input(&s, ids[0], "A1"), "a2");
        assert_eq!(input(&s, ids[1], "A1"), "b2");
        s.undo();

        s.select(at("B1"), false);
        s.set_selected_col_chars(20.);
        let width = |s: &GridState, sheet| s.book.col_width(sheet, 1);
        assert!(width(&s, ids[0]).is_some());
        assert_eq!(width(&s, ids[0]), width(&s, ids[1]));
        assert_eq!(width(&s, ids[2]), None);
        s.undo();
        assert_eq!(width(&s, ids[1]), None);
        s.select(at("D1"), false);
        s.hide_lines(Axis::Cols).unwrap();
        let hidden = |s: &GridState, sheet| s.book.is_line_hidden(sheet, Axis::Cols, 3);
        assert!(hidden(&s, ids[0]) && hidden(&s, ids[1]) && !hidden(&s, ids[2]));
        s.undo();
        assert!(!hidden(&s, ids[0]) && !hidden(&s, ids[1]));
        // Fill Down fills each sheet from its own cells.
        s.select(at("A1"), false);
        s.select(at("A3"), true);
        s.fill_down();
        assert_eq!(input(&s, ids[0], "A3"), "a1");
        assert_eq!(input(&s, ids[1], "A3"), "b1");
    }

    /// Read from Excel 365 (`ExecuteMso` of `SheetHide` and `SheetDelete`
    /// with Sheet1 and Sheet2 of five grouped): both go, the next sheet
    /// is shown by itself, and with every sheet grouped nothing happens.
    /// A tab colour goes to each sheet of the group.
    #[test]
    fn hide_delete_and_tab_color_take_the_whole_group() {
        let (mut s, ids) = four();
        let red = Color::rgb(0xFF0000);
        s.ctrl_click_sheet(ids[1]);
        s.set_tab_color(Some(red));
        assert_eq!(s.book.tab_color(ids[0]), Some(red));
        assert_eq!(s.book.tab_color(ids[1]), Some(red));
        assert_eq!(s.book.tab_color(ids[2]), None);
        s.undo();
        assert_eq!(s.book.tab_color(ids[1]), None);

        let steps = s.undo_len();
        s.hide_sheet().unwrap();
        assert_eq!(s.book.visible_sheet_ids(), ids[2..]);
        assert_eq!(s.sheet(), ids[2]);
        assert!(!s.is_grouped());
        assert_eq!(s.undo_len(), steps + 1);
        s.undo();
        assert_eq!(s.book.visible_sheet_ids(), ids);
        assert_eq!(s.sheet(), ids[0]);

        s.ctrl_click_sheet(ids[1]);
        s.remove_sheet().unwrap();
        assert_eq!(s.book.sheet_ids(), ids[2..]);
        assert_eq!(s.sheet(), ids[2]);
        assert!(!s.is_grouped());
        // Every sheet grouped: the book keeps them.
        s.group_all_sheets();
        assert_eq!(s.hide_sheet(), Err(SheetError::LastSheet));
        assert_eq!(s.remove_sheet(), Err(SheetError::LastSheet));
        assert_eq!(s.book.visible_sheet_ids(), ids[2..]);
        assert!(s.is_grouped());
    }

    /// A command that is several steps folded into one on each sheet
    /// leaves the steps made before it alone.
    #[test]
    fn undoing_a_grouped_command_takes_back_that_command_only() {
        type Command = fn(&mut GridState);
        let commands: [(&str, Command); 5] = [
            ("delete cells", |s| {
                s.shift_cells(false, Axis::Cols).unwrap()
            }),
            ("insert cells", |s| s.shift_cells(true, Axis::Rows).unwrap()),
            ("insert rows", |s| s.insert_lines(Axis::Rows).unwrap()),
            ("clear", |s| s.delete()),
            ("cut and paste", |s| {
                s.copy(true);
                s.select(at("D4"), false);
                s.paste(None);
            }),
        ];
        for (name, command) in commands {
            let (mut s, ids) = four();
            for (cell, text) in [("A1", "1"), ("B1", "2"), ("A2", "3"), ("B2", "4")] {
                typed(&mut s, cell, text);
            }
            s.ctrl_click_sheet(ids[1]);
            typed(&mut s, "C1", "5");
            s.select(at("A1"), false);
            let steps = s.undo_len();
            command(&mut s);
            assert_eq!(s.undo_len(), steps + 1, "{name}");
            s.undo();
            assert_eq!(s.undo_len(), steps, "{name}");
            let cells = ["A1", "B1", "A2", "B2", "C1"].map(|c| input(&s, ids[0], c));
            assert_eq!(cells, ["1", "2", "3", "4", "5"], "{name}");
            assert_eq!(input(&s, ids[1], "C1"), "5", "{name}");
        }
    }

    /// Read from Excel 365 (`Sheets.FillAcrossSheets` of A1:A2, with 5
    /// formatted 0.00 on red and a bold `=A1*2`, onto a sheet holding
    /// italic text): All and Contents bring the number and the formula
    /// as it reads; All and Formats put the source's formats in place of
    /// the cells' own; the column's width and a note stay behind, and a
    /// sheet outside the group is not touched.
    #[test]
    fn fill_across_worksheets_copies_contents_formats_or_both() {
        for what in [FillAcross::All, FillAcross::Contents, FillAcross::Formats] {
            let (mut s, ids) = four();
            s.switch_sheet(ids[1]);
            typed(&mut s, "A1", "old");
            typed(&mut s, "B1", "keep");
            s.select(at("A1"), false);
            s.toggle_font(FontToggle::Italic);
            s.switch_sheet(ids[0]);
            typed(&mut s, "A1", "5");
            typed(&mut s, "A2", "=A1*2");
            s.toggle_font(FontToggle::Bold);
            s.select(at("A1"), false);
            s.set_number_format(zcel_core::NumberFormat::new("0.00"));
            assert!(!s.fill_across_sheets(what), "no group, nothing to fill");
            s.ctrl_click_sheet(ids[1]);
            s.select(at("A2"), true);
            let steps = s.undo_len();
            assert!(s.fill_across_sheets(what));
            assert_eq!(s.undo_len(), steps + 1);
            let (contents, formats) = (what != FillAcross::Formats, what != FillAcross::Contents);
            assert_eq!(
                input(&s, ids[1], "A1"),
                if contents { "5" } else { "old" },
                "{what:?}"
            );
            assert_eq!(input(&s, ids[1], "A2"), if contents { "=A1*2" } else { "" });
            assert_eq!(input(&s, ids[1], "B1"), "keep");
            assert_eq!(input(&s, ids[2], "A1"), "");
            let style = |cell: &str| s.book.style_at(ids[1], at(cell));
            assert_eq!(style("A2").bold, formats, "{what:?}");
            assert_eq!(style("A1").italic, !formats, "{what:?}");
            assert_eq!(s.book.format_at(ids[1], at("A1")).is_some(), formats);
            s.undo();
            assert_eq!(input(&s, ids[1], "A1"), "old");
            assert_eq!(input(&s, ids[1], "A2"), "");
            assert!(s.book.style_at(ids[1], at("A1")).italic);
            assert!(!s.book.style_at(ids[1], at("A2")).bold);
            assert_eq!(s.sheet(), ids[0]);
        }
    }

    /// Read from Excel with `ExecuteMso` on two sheets grouped.
    #[test]
    fn merging_and_how_sheets_show_and_print_go_to_the_group() {
        let (mut s, ids) = four();
        s.book.set_input(ids[1], at("B1"), "goes").unwrap();
        s.book.set_input(ids[1], at("A1"), "stays").unwrap();
        s.ctrl_click_sheet(ids[1]);
        s.select(at("A1"), false);
        s.select(at("B2"), true);
        let merged = |s: &GridState| ids.iter().map(|i| s.book.merges(*i).len()).collect();
        let counts: Vec<usize> = {
            assert_eq!(s.merge_cells(crate::state::MergeKind::Center), Ok(1));
            merged(&s)
        };
        assert_eq!(counts, [1, 1, 0, 0]);
        s.undo();
        let counts: Vec<usize> = merged(&s);
        assert_eq!(counts, [0, 0, 0, 0], "one step");
        assert_eq!(s.book.input(ids[1], at("B1")).as_deref(), Some("goes"));

        s.toggle_gridlines();
        s.toggle_headings();
        s.toggle_zeros();
        s.toggle_show_formulas();
        for (i, on) in [(0, false), (1, false), (2, true)] {
            assert_eq!(s.book.show_gridlines(ids[i]), on);
            assert_eq!(s.book.show_headings(ids[i]), on);
            assert_eq!(s.book.show_zeros(ids[i]), on);
            assert_eq!(s.book.show_formulas(ids[i]), !on);
        }

        // The breaks each sheet has of its own stay.
        let mut own = s.book.page_setup(ids[1]).clone();
        own.scale = 70;
        own.row_breaks.insert(9);
        s.book.set_page_setup(ids[1], own);
        s.select(at("A4"), false);
        s.insert_page_break();
        let mut setup = s.page_setup().clone();
        setup.paper = 9;
        s.set_page_setup(setup);
        let other = s.book.page_setup(ids[1]);
        assert_eq!((other.scale, other.paper), (100, 9), "copied whole");
        assert_eq!(other.row_breaks, [3, 9].into());
        assert!(s.book.page_setup(ids[2]).is_default());
    }

    /// What one sheet of the group refuses is done to none.
    #[test]
    fn a_protected_sheet_in_the_group_keeps_all_as_they_are() {
        let (mut s, ids) = four();
        s.switch_sheet(ids[1]);
        s.protect_sheet(zcel_core::SheetProtection::default(), "");
        s.switch_sheet(ids[0]);
        s.ctrl_click_sheet(ids[1]);
        s.select(at("A1"), false);
        s.type_text("x");
        s.commit();
        s.toggle_font(FontToggle::Bold);
        assert!(s.insert_lines(Axis::Rows).is_err() || s.take_refusal().is_some());
        for id in &ids {
            assert_eq!(s.book.input(*id, at("A1")), None);
            assert!(!s.book.style_at(*id, at("A1")).bold);
        }
    }

    #[test]
    fn filling_painting_and_replacing_go_to_the_group() {
        let (mut s, ids) = four();
        for id in &ids {
            s.book.set_input(*id, at("A1"), "7").unwrap();
        }
        s.toggle_font(FontToggle::Bold);
        s.ctrl_click_sheet(ids[1]);
        s.select(at("A1"), false);
        s.fill_to_with(CellRange::new(at("A1"), at("A3")), false);
        let shows = |s: &GridState, cell: &str| {
            let cells = ids.iter().map(|i| s.book.input(*i, at(cell)));
            cells
                .map(|c| c.unwrap_or_default().into_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(shows(&s, "A3"), ["7", "7", "", ""]);
        s.undo();
        assert_eq!(shows(&s, "A3"), ["", "", "", ""]);

        s.select(at("A1"), false);
        s.toggle_format_painter(false);
        s.select(at("C1"), false);
        s.paint_formats().unwrap();
        let bold = ids.iter().map(|i| s.book.style_at(*i, at("C1")).bold);
        assert_eq!(bold.collect::<Vec<_>>(), [true, true, false, false]);

        s.set_default_col_chars(20.).unwrap();
        let widths = ids.iter().map(|i| s.book.default_col_width(*i).width);
        let widths: Vec<bool> = widths.map(|w| w.is_some()).collect();
        assert_eq!(widths, [true, true, false, false]);

        let seven = zcel_core::Search::new("7", Default::default()).unwrap();
        let done = s.replace_all(&seven, s.search_scope(false), "8");
        assert_eq!(done.cells, 2);
        assert_eq!(shows(&s, "A1"), ["8", "8", "7", "7"]);
        s.undo();
        assert_eq!(shows(&s, "A1"), ["7", "7", "7", "7"]);
    }
}
