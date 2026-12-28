//! Several areas selected at once: Ctrl+click and Ctrl+drag add an area
//! to the selection or take cells out of it, Shift+F8 does the same from
//! the keyboard, and Enter and Tab go from one area into the next.
//!
//! The anchor and extent of [`GridState`] stay the area being worked in,
//! the one the active cell is in; the others are kept here. What each
//! command makes of several areas (all of them, or a refusal) is Excel's
//! (`tools/oracle/windows/multi-areas.ps1`).

use zcel_core::{Axis, CellRange, CellRef, MAX_COLS, MAX_ROWS, SheetId};

use super::{Change, GridState};

/// What Excel says when a command takes one area only.
pub const MULTIPLE_SELECTIONS: &str = "This action won\u{2019}t work on multiple selections.";
/// What Excel says when rows, columns or cells to insert or delete are
/// selected twice.
pub const OVERLAPPING_SELECTIONS: &str = "Cannot use that command on overlapping selections.";

/// Shift+F8's mode, "Add or Remove Selection".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Adding {
    #[default]
    Off,
    /// The next move starts a new area and leaves the others selected.
    Armed,
    /// The new area is started: moves take it along.
    Placed,
}

/// The areas selected besides the one the anchor and extent give.
#[derive(Debug, Clone, Default)]
pub(super) struct Areas {
    /// In the order they were selected.
    others: Vec<CellRange>,
    /// Where among them the current area was selected.
    slot: usize,
    /// The sheet and anchor they were selected with: a selection made
    /// anew some other way has another anchor, and they are not of it.
    held: Option<(SheetId, CellRef)>,
    adding: Adding,
    /// The corners of the cells a Ctrl+drag that began on a selected
    /// cell is taking out of the selection.
    removing: Option<(CellRef, CellRef)>,
    /// Set while a command runs once for each area.
    spreading: bool,
    /// Set while a command takes steps that are folded into one.
    folding: bool,
    /// F8's mode, "Extend Selection": every move of the selection
    /// extends it, as with Shift held.
    extending: bool,
}

/// `range` without `cut`: up to four pieces, the rows above and below
/// whole and what is left and right of the cut between them.
pub(super) fn without(range: CellRange, cut: CellRange) -> Vec<CellRange> {
    let Some(hole) = range.intersection(&cut) else {
        return vec![range];
    };
    let mut pieces = Vec::new();
    if hole.start.row > range.start.row {
        pieces.push(CellRange::new(
            range.start,
            CellRef::new(hole.start.row - 1, range.end.col),
        ));
    }
    if hole.start.col > range.start.col {
        pieces.push(CellRange::new(
            CellRef::new(hole.start.row, range.start.col),
            CellRef::new(hole.end.row, hole.start.col - 1),
        ));
    }
    if hole.end.col < range.end.col {
        pieces.push(CellRange::new(
            CellRef::new(hole.start.row, hole.end.col + 1),
            CellRef::new(hole.end.row, range.end.col),
        ));
    }
    if hole.end.row < range.end.row {
        pieces.push(CellRange::new(
            CellRef::new(hole.end.row + 1, range.start.col),
            range.end,
        ));
    }
    pieces
}

/// Whether any two of `areas` share a cell.
pub(super) fn overlapping(areas: &[CellRange]) -> bool {
    areas
        .iter()
        .enumerate()
        .any(|(i, a)| areas[i + 1..].iter().any(|b| a.intersection(b).is_some()))
}

/// The spans of rows and of columns `areas` cover, first to last, when
/// they can be copied together: Excel copies several areas only when
/// they make a block once the rows and columns between them are closed
/// up, each cell of it selected once.
pub(super) type Spans = Vec<(u32, u32)>;

pub(super) fn copy_grid(areas: &[CellRange]) -> Option<(Spans, Spans)> {
    if overlapping(areas) {
        return None;
    }
    let spans = |of: &dyn Fn(&CellRange) -> (u32, u32)| {
        let mut spans: Spans = areas.iter().map(of).collect();
        spans.sort_unstable();
        spans.dedup();
        spans
    };
    let rows = spans(&|a| (a.start.row, a.end.row));
    let cols = spans(&|a| (a.start.col, a.end.col));
    // The spans along each axis are apart, and every pairing of one with
    // another is an area.
    let apart = |spans: &Spans| spans.windows(2).all(|w| w[0].1 < w[1].0);
    (apart(&rows) && apart(&cols) && rows.len() * cols.len() == areas.len()).then_some((rows, cols))
}

impl Areas {
    /// Whether a command is running once for each area.
    pub(super) fn spreading(&self) -> bool {
        self.spreading
    }

    /// Whether a command is taking steps that will be folded into one.
    pub(super) fn taking_steps(&self) -> bool {
        self.folding
    }
}

impl GridState {
    /// The areas selected besides the current one, if they are still of
    /// this selection.
    fn other_areas(&self) -> &[CellRange] {
        if self.areas.held == Some((self.sheet, self.anchor)) {
            &self.areas.others
        } else {
            &[]
        }
    }

    /// Every area selected, in the order they were selected. Mostly one.
    pub fn areas(&self) -> Vec<CellRange> {
        let others = self.other_areas();
        let slot = self.areas.slot.min(others.len());
        let mut all = others.to_vec();
        all.insert(slot, self.selection());
        all
    }

    /// Whether more than one area is selected.
    pub fn several_areas(&self) -> bool {
        !self.other_areas().is_empty()
    }

    /// Whether `at` is in any area selected.
    pub fn in_selection(&self, at: CellRef) -> bool {
        self.selection().contains(at) || self.other_areas().iter().any(|a| a.contains(at))
    }

    /// Whether `row`, or `col`, crosses any area selected, which lights
    /// its header.
    pub fn row_in_selection(&self, row: u32) -> bool {
        self.selection().contains_row(row) || self.other_areas().iter().any(|a| a.contains_row(row))
    }

    pub fn col_in_selection(&self, col: u32) -> bool {
        self.selection().contains_col(col) || self.other_areas().iter().any(|a| a.contains_col(col))
    }

    /// Leaves the current area the only one.
    pub(super) fn drop_areas(&mut self) {
        self.areas.others.clear();
        self.areas.held = None;
        self.areas.removing = None;
    }

    /// Makes `others` the areas beside the current one, which was
    /// selected after the first `slot` of them.
    fn hold_areas(&mut self, others: Vec<CellRange>, slot: usize) {
        self.areas.held = (!others.is_empty()).then_some((self.sheet, self.anchor));
        self.areas.slot = slot.min(others.len());
        self.areas.others = others;
    }

    /// The areas beside the current one with where it stands among
    /// them, to put back after a selection that keeps them moved the
    /// anchor.
    pub(super) fn held_areas(&self) -> (Vec<CellRange>, usize) {
        (self.other_areas().to_vec(), self.areas.slot)
    }

    pub(super) fn keep_areas(&mut self, (others, slot): (Vec<CellRange>, usize)) {
        self.hold_areas(others, slot);
    }

    /// Ctrl+click on a cell: starts a new area there, the ones selected
    /// staying; on a cell already selected, starts taking cells out
    /// (see [`GridState::end_selecting`]).
    pub fn add_area(&mut self, cell: CellRef) {
        if !self.commit() || !self.selectable(cell) {
            return;
        }
        let all = self.areas();
        let cells: u64 = all
            .iter()
            .map(|a| u64::from(a.rows()) * u64::from(a.cols()))
            .sum();
        if self.in_selection(cell) {
            // The only cell selected stays selected.
            if cells > 1 {
                self.areas.removing = Some((cell, cell));
            }
            return;
        }
        self.start_area(cell, all);
    }

    /// Selects `cell` as a new area after `all`.
    fn start_area(&mut self, cell: CellRef, all: Vec<CellRange>) {
        self.select_alone(cell);
        let slot = all.len();
        self.hold_areas(all, slot);
    }

    /// Selects `cell` and nothing else, for a command about to work
    /// there: the modes of F8 and Shift+F8, which extend and add to what
    /// the user selects, stay for the user.
    pub(super) fn select_alone(&mut self, cell: CellRef) {
        let adding = std::mem::take(&mut self.areas.adding);
        let extending = std::mem::take(&mut self.areas.extending);
        self.select(cell, false);
        self.areas.adding = adding;
        self.areas.extending = extending;
    }

    /// Whether the whole line `line` is selected, by itself or in an area
    /// of whole lines.
    pub fn line_selected(&self, axis: Axis, line: u32) -> bool {
        self.areas().iter().any(|a| match axis {
            Axis::Rows => a.is_whole_rows() && a.contains_row(line),
            Axis::Cols => a.is_whole_columns() && a.contains_col(line),
        })
    }

    /// Ctrl+click on a column's or a row's header: the whole line as a
    /// new area; on a line already selected, starts taking lines out.
    pub fn add_columns(&mut self, col: u32) {
        if !self.commit() {
            return;
        }
        if self.line_selected(Axis::Cols, col) {
            let last = CellRef::new(MAX_ROWS - 1, col);
            self.areas.removing = Some((CellRef::new(0, col), last));
            return;
        }
        let all = self.areas();
        self.select_columns(col, false);
        let slot = all.len();
        self.hold_areas(all, slot);
    }

    pub fn add_rows(&mut self, row: u32) {
        if !self.commit() {
            return;
        }
        if self.line_selected(Axis::Rows, row) {
            let last = CellRef::new(row, MAX_COLS - 1);
            self.areas.removing = Some((CellRef::new(row, 0), last));
            return;
        }
        let all = self.areas();
        self.select_rows(row, false);
        let slot = all.len();
        self.hold_areas(all, slot);
    }

    /// The cells a Ctrl+drag is taking out of the selection, to draw.
    pub fn removing_range(&self) -> Option<CellRange> {
        let (from, to) = self.areas.removing?;
        Some(self.selected(from, to))
    }

    /// Carries a Ctrl+drag that takes cells out on to `cell`. Returns
    /// whether one is under way.
    pub(super) fn drag_removal_to(&mut self, cell: CellRef) -> bool {
        match &mut self.areas.removing {
            Some((_, to)) => {
                *to = cell;
                true
            }
            None => false,
        }
    }

    /// The mouse let go after selecting: cells a Ctrl+drag marked are
    /// taken out of the selection, each area they cut left as the pieces
    /// around them. The active cell stays if it is still selected, and
    /// is else the first cell of the last piece; taking out everything
    /// changes nothing.
    pub fn end_selecting(&mut self) {
        let Some(cut) = self.removing_range() else {
            return;
        };
        self.areas.removing = None;
        let pieces: Vec<CellRange> = self
            .areas()
            .into_iter()
            .flat_map(|area| without(area, cut))
            .collect();
        let Some(last) = pieces.last().copied() else {
            return;
        };
        let active = if pieces.iter().any(|p| p.contains(self.active)) {
            self.active
        } else {
            self.merge_anchor(last.start)
        };
        self.select_areas(pieces, active);
    }

    /// Selects `areas` with `active` the active cell: the area it is in
    /// (the last, if it is in none) becomes the current one.
    pub fn select_areas(&mut self, mut areas: Vec<CellRange>, active: CellRef) {
        let Some(last) = areas.len().checked_sub(1) else {
            return;
        };
        let slot = areas
            .iter()
            .position(|a| a.contains(active))
            .unwrap_or(last);
        let current = areas.remove(slot);
        self.anchor = current.start;
        self.extent = current.end;
        self.active = if current.contains(active) {
            active
        } else {
            self.merge_anchor(current.start)
        };
        self.drawing = None;
        self.tab_origin = None;
        self.hold_areas(areas, slot);
    }

    /// Shift+F8: the next move of the selection starts a new area and
    /// leaves the others selected, and a click adds as Ctrl+click does,
    /// until Escape.
    pub fn toggle_adding(&mut self) {
        if self.editor.is_some() {
            return;
        }
        self.areas.extending = false;
        self.areas.adding = Adding::Armed;
    }

    /// F8: turns "Extend Selection" on, in which the arrows, the other
    /// moves and a click extend the selection as they do with Shift
    /// held, or off again. Escape ends it too, and it ends Shift+F8's
    /// mode as that ends it.
    pub fn toggle_extending(&mut self) {
        if self.editor.is_some() {
            return;
        }
        self.areas.extending = !self.areas.extending;
        self.areas.adding = Adding::Off;
    }

    /// Whether F8's mode is on, which the status bar says.
    pub fn extending_selection(&self) -> bool {
        self.areas.extending
    }

    /// Whether a move of the selection extends it: Shift is held, or
    /// F8's mode is on and no cell is being edited.
    pub(super) fn extends(&self, extend: bool) -> bool {
        extend || (self.areas.extending && self.editor.is_none())
    }

    /// Whether Shift+F8's mode is on, which the status bar says.
    pub fn adding_to_selection(&self) -> bool {
        self.areas.adding != Adding::Off
    }

    /// Ends Shift+F8's mode. Returns whether it was on.
    pub(super) fn stop_adding(&mut self) -> bool {
        let extending = std::mem::take(&mut self.areas.extending);
        std::mem::take(&mut self.areas.adding) != Adding::Off || extending
    }

    /// What a selection made anew does to the other areas: drops them,
    /// or in Shift+F8's mode keeps them. Called before the anchor moves;
    /// returns what to hold once it has.
    pub(super) fn areas_before_move(&mut self) -> Option<(Vec<CellRange>, usize)> {
        match self.areas.adding {
            Adding::Off => {
                self.drop_areas();
                None
            }
            Adding::Armed => {
                self.areas.adding = Adding::Placed;
                let all = self.areas();
                let slot = all.len();
                Some((all, slot))
            }
            Adding::Placed => Some(self.held_areas()),
        }
    }

    /// Enter or Tab past the end of the current area: goes into the
    /// next area (or the one before), which becomes the current one.
    /// Returns its range, or `None` with one area selected.
    pub(super) fn cycle_area(&mut self, forward: bool) -> Option<CellRange> {
        if !self.several_areas() {
            return None;
        }
        let mut all = self.areas();
        let slot = self.areas.slot.min(all.len() - 1);
        let next = if forward {
            (slot + 1) % all.len()
        } else {
            (slot + all.len() - 1) % all.len()
        };
        let current = all.remove(next);
        self.anchor = current.start;
        self.extent = current.end;
        self.hold_areas(all, next);
        Some(current)
    }

    /// Refuses a command that takes one area when several are selected,
    /// as Excel does. Returns whether it refused.
    pub fn refuse_several_areas(&mut self) -> bool {
        if !self.spreads() {
            return false;
        }
        self.refuse(MULTIPLE_SELECTIONS);
        true
    }

    /// Refuses to insert or delete whole lines when whole rows or columns
    /// are selected along with other cells, as Excel does. Returns whether
    /// it refused.
    pub fn refuse_mixed_lines(&mut self) -> bool {
        let areas = self.areas();
        let (rows, cols) = (CellRange::is_whole_rows, CellRange::is_whole_columns);
        let mixed = areas.iter().any(|a| rows(a) || cols(a))
            && !areas.iter().all(rows)
            && !areas.iter().all(cols);
        mixed && self.refuse_several_areas()
    }

    /// Runs `command` once for each area selected, as one undoable step,
    /// when several are: each in turn is the selection while it runs.
    /// Should protection or anything else refuse it for one area, what
    /// it did for the others is taken back. Returns `false`, having done
    /// nothing, with one area selected (or from inside itself): the
    /// command then goes on as it always did.
    pub(super) fn over_areas(&mut self, mut command: impl FnMut(&mut Self)) -> bool {
        if !self.spreads() {
            return false;
        }
        let areas = self.areas();
        self.over_these(areas, |s| {
            command(s);
            true
        });
        true
    }

    /// The areas a command formats in one go: all those selected, of a
    /// filtered list what shows, or the one it is run for.
    pub(super) fn areas_to_format(&self) -> Vec<CellRange> {
        if !self.areas.spreading {
            self.areas_taken()
        } else {
            vec![self.selection()]
        }
    }

    /// Whether a command is to run for each of several areas: they are
    /// selected, and it is not already running for one of them.
    pub(super) fn spreads(&self) -> bool {
        !self.areas.spreading && self.several_areas()
    }

    /// Runs `command` with each of `areas` the selection in turn, as one
    /// undoable step, and leaves the selection as it was. A command that
    /// returns `false` or is refused ends it: what was done for the
    /// areas before is taken back. Returns whether all went through.
    pub(super) fn over_these(
        &mut self,
        areas: Vec<CellRange>,
        mut command: impl FnMut(&mut Self) -> bool,
    ) -> bool {
        if !self.commit() {
            return false;
        }
        let was = (self.anchor, self.extent, self.active, self.origin);
        let held = self.held_areas();
        self.error = None;
        let nested = std::mem::replace(&mut self.areas.spreading, true);
        let done = self.one_step(|s| {
            areas.iter().all(|area| {
                s.anchor = area.start;
                s.extent = area.end;
                s.active = if area.contains(was.2) {
                    was.2
                } else {
                    s.merge_anchor(area.start)
                };
                let refusals = s.refusal_count();
                command(s) && s.refusal_count() == refusals && s.error.is_none()
            })
        });
        self.areas.spreading = nested;
        (self.anchor, self.extent, self.active, self.origin) = was;
        self.keep_areas(held);
        done
    }

    /// Runs `run`, and makes one undoable step of the steps it takes.
    /// When it returns `false`, or anything it did was refused, what it
    /// did is taken back, and the selection and what could be redone are
    /// as they were. Returns whether it went through.
    pub(super) fn one_step(&mut self, run: impl FnOnce(&mut Self) -> bool) -> bool {
        let (view, undo_len, refusals) = (self.view(), self.undo.len(), self.refusal_count());
        let (held, redo) = (self.held_areas(), self.redo.clone());
        let steps_made = self.steps_made;
        let chosen = self.selected_in_order();
        let nested = std::mem::replace(&mut self.areas.folding, true);
        let done = run(self) && self.refusal_count() == refusals;
        self.areas.folding = nested;
        // Counted by what is there: a step made of several is one.
        let steps = self.undo.len().saturating_sub(undo_len);
        self.fold_steps(steps, view.clone());
        if steps > 0 {
            self.frame_drawings(chosen);
        }
        if !done {
            if steps > 0
                && let Some(change) = self.undo.pop()
            {
                let _ = self.revert(change);
            }
            self.restore(view);
            self.keep_areas(held);
            self.redo = redo;
            self.steps_made = steps_made;
        }
        self.lay_out_after_steps();
        self.trim_undo();
        done
    }

    /// Has the step just made select, undone, the drawings `before` it and,
    /// done again, those selected now, not the ones its first and its last
    /// part were for.
    fn frame_drawings(&mut self, before: Vec<zcel_core::DrawingId>) {
        let now = self.selected_in_order();
        let Some(change) = self.undo.last_mut() else {
            return;
        };
        if change.parts.is_empty() {
            if let Some(step) = &mut change.drawings {
                (step.1, step.2) = (before, now);
            }
            return;
        }
        if let Some(step) = change.parts.first_mut().and_then(|p| p.drawings.as_mut()) {
            step.1 = before;
        }
        if let Some(step) = change.parts.last_mut().and_then(|p| p.drawings.as_mut()) {
            step.2 = now;
        }
    }

    /// Makes the last `steps` steps of the history one, made from `view`.
    pub(super) fn fold_steps(&mut self, steps: usize, view: super::View) {
        let steps = steps.min(self.undo.kept());
        if steps < 2 {
            if let (1, Some(change)) = (steps, self.undo.last_mut()) {
                change.view = view;
            }
            return;
        }
        let mut parts: Vec<Change> = (0..steps).filter_map(|_| self.undo.pop()).collect();
        parts.reverse();
        self.undo.push(Change {
            parts,
            ..Change::at(view)
        });
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use zcel_core::Book;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(s: &str) -> CellRange {
        match s.split_once(':') {
            Some((a, b)) => CellRange::new(at(a), at(b)),
            None => CellRange::single(at(s)),
        }
    }

    fn ranges(s: &str) -> Vec<CellRange> {
        s.split(',').map(range).collect()
    }

    /// The areas selected, as Excel writes them.
    pub(crate) fn shown(s: &GridState) -> String {
        let all: Vec<String> = s
            .areas()
            .iter()
            .map(|a| {
                if a.is_single() {
                    a.start.to_string()
                } else {
                    a.to_string()
                }
            })
            .collect();
        all.join(",")
    }

    /// A grid with `areas` selected the way Ctrl+click and Ctrl+drag
    /// select them.
    pub(crate) fn selecting(s: &mut GridState, areas: &str) {
        for (i, area) in ranges(areas).into_iter().enumerate() {
            if i == 0 {
                s.select(area.start, false);
            } else {
                s.add_area(area.start);
            }
            s.drag_to(area.end);
            s.end_selecting();
        }
    }

    #[test]
    fn ctrl_click_and_drag_add_areas_and_a_plain_click_drops_them() {
        let mut s = GridState::new(Book::new());
        selecting(&mut s, "A2:A3,C2:C3");
        assert_eq!(shown(&s), "A2:A3,C2:C3");
        assert_eq!(s.active(), at("C2"), "the active cell is in the last");
        assert!(s.several_areas());
        assert!(s.in_selection(at("A3")) && !s.in_selection(at("B2")));
        assert!(s.col_in_selection(0) && !s.col_in_selection(1));
        // Shift+arrow and Shift+click extend the area being worked in.
        s.arrow(super::super::Direction::Down, true);
        assert_eq!(shown(&s), "A2:A3,C2:C4");
        s.select(at("D5"), true);
        assert_eq!(shown(&s), "A2:A3,C2:D5");
        // A click on the cell the last area began at still drops the rest.
        s.click(at("C2"), false);
        assert_eq!(shown(&s), "C2");
        assert!(!s.several_areas());
        selecting(&mut s, "A1,B2,C3");
        s.arrow(super::super::Direction::Right, false);
        assert_eq!(shown(&s), "D3");
    }

    #[test]
    fn ctrl_click_on_selected_cells_takes_them_out() {
        let mut s = GridState::new(Book::new());
        selecting(&mut s, "A1:D4");
        // The middle of a block leaves the four pieces round it.
        s.add_area(at("B2"));
        s.drag_to(at("C3"));
        assert_eq!(s.removing_range(), Some(range("B2:C3")));
        s.end_selecting();
        assert_eq!(shown(&s), "A1:D1,A2:A3,D2:D3,A4:D4");
        assert_eq!(s.active(), at("A1"));
        // The active cell taken out: the last piece's first cell is it.
        s.add_area(at("A1"));
        s.end_selecting();
        assert_eq!(shown(&s), "B1:D1,A2:A3,D2:D3,A4:D4");
        assert_eq!(s.active(), at("A4"));
        // The only cell selected stays selected.
        let mut s = GridState::new(Book::new());
        s.select(at("B2"), false);
        s.add_area(at("B2"));
        s.end_selecting();
        assert_eq!(shown(&s), "B2");
    }

    #[test]
    fn ctrl_click_on_headers_adds_whole_lines() {
        let mut s = GridState::new(Book::new());
        s.select_columns(0, false);
        s.add_columns(2);
        assert_eq!(shown(&s), "A:A,C:C");
        s.add_rows(4);
        assert_eq!(shown(&s), "A:A,C:C,5:5");
        s.select_rows(1, false);
        assert_eq!(shown(&s), "2:2");
    }

    #[test]
    fn enter_and_tab_go_through_every_area_in_turn() {
        let mut s = GridState::new(Book::new());
        selecting(&mut s, "A1:A2,C1,E1:F1");
        assert_eq!(s.active(), at("E1"));
        let mut seen = Vec::new();
        for _ in 0..6 {
            s.confirm(true);
            seen.push(s.active().to_string());
        }
        assert_eq!(seen, ["F1", "A1", "A2", "C1", "E1", "F1"]);
        assert_eq!(shown(&s), "A1:A2,C1,E1:F1", "the areas keep their order");
        let mut seen = Vec::new();
        for _ in 0..5 {
            s.tab(false);
            seen.push(s.active().to_string());
        }
        assert_eq!(seen, ["E1", "C1", "A2", "A1", "F1"]);
        // What is typed goes into the active cell alone, and Enter goes on.
        s.type_text("7");
        s.confirm(true);
        assert_eq!(s.display(at("F1")).as_deref(), Some("7"));
        assert_eq!(s.active(), at("A1"));
        assert_eq!(shown(&s), "A1:A2,C1,E1:F1");
    }

    #[test]
    fn shift_f8_adds_areas_from_the_keyboard_until_escape() {
        use super::super::Direction;
        let mut s = GridState::new(Book::new());
        s.select(at("A1"), false);
        s.arrow(Direction::Down, true);
        s.toggle_adding();
        assert!(s.adding_to_selection());
        // The first move starts the new area; further ones take it along.
        s.arrow(Direction::Right, false);
        s.arrow(Direction::Right, false);
        assert_eq!(shown(&s), "A1:A2,C1");
        s.arrow(Direction::Down, true);
        assert_eq!(shown(&s), "A1:A2,C1:C2");
        // Shift+F8 again keeps that one too.
        s.toggle_adding();
        s.arrow(Direction::Right, false);
        assert_eq!(shown(&s), "A1:A2,C1:C2,D1");
        // A click adds, as with Ctrl.
        s.click(at("F6"), false);
        assert_eq!(shown(&s), "A1:A2,C1:C2,D1,F6");
        s.cancel();
        assert!(!s.adding_to_selection());
        assert_eq!(shown(&s), "A1:A2,C1:C2,D1,F6", "Escape keeps the selection");
        s.arrow(Direction::Down, false);
        assert_eq!(shown(&s), "F7");
    }

    #[test]
    fn areas_copy_together_when_they_close_up_into_a_block() {
        // What Excel's Range.Copy took and refused.
        let lines = |spans: &Spans| spans.iter().map(|(a, b)| b - a + 1).sum::<u32>();
        let grid = |s: &str| copy_grid(&ranges(s)).map(|(r, c)| (lines(&r), lines(&c)));
        assert_eq!(grid("A2:A3,C2:C3"), Some((2, 2)));
        assert_eq!(grid("A2:B2,A4:B4"), Some((2, 2)));
        assert_eq!(grid("A1,C1,A3,C3"), Some((2, 2)));
        assert_eq!(grid("A1:A2,C1:C2,A4,C4"), Some((3, 2)));
        assert_eq!(grid("A1:B2,D1:D2"), Some((2, 3)));
        assert_eq!(grid("A2:A3,C4:D6"), None);
        assert_eq!(grid("A2:A3,C3:C4"), None);
        assert_eq!(grid("A2:B3,B3:C4"), None);
        assert_eq!(grid("A1,C1,A3"), None);
        assert_eq!(grid("A1,A1"), None);
        assert_eq!(grid("A1:B1,A3:C3"), None);
    }

    #[test]
    fn a_command_over_several_areas_is_one_step_and_all_or_nothing() {
        let mut s = GridState::new(Book::new());
        for cell in ["A1", "A2", "C1", "C2"] {
            s.set_cell(at(cell), "5").unwrap();
        }
        selecting(&mut s, "A1:A2,C1");
        s.delete();
        assert_eq!(s.display(at("A2")), None);
        assert_eq!(s.display(at("C1")), None);
        assert_eq!(s.display(at("C2")).as_deref(), Some("5"));
        assert_eq!(shown(&s), "A1:A2,C1", "the selection stays");
        s.undo();
        assert_eq!(s.display(at("A1")).as_deref(), Some("5"));
        assert_eq!(s.display(at("C1")).as_deref(), Some("5"));
        assert!(!s.can_undo());
        s.redo();
        assert_eq!(s.display(at("A2")), None);
        assert_eq!(s.display(at("C1")), None);
        s.undo();

        // A locked cell in the second area: nothing is cleared.
        selecting(&mut s, "C2");
        s.set_style(zcel_core::StylePatch {
            unlocked: Some(true),
            ..Default::default()
        });
        s.protect_sheet(zcel_core::SheetProtection::default(), "");
        selecting(&mut s, "C2,A1");
        s.delete();
        assert!(s.take_refusal().is_some());
        assert_eq!(s.display(at("C2")).as_deref(), Some("5"));
        assert_eq!(s.display(at("A1")).as_deref(), Some("5"));
    }

    #[test]
    fn formats_go_on_every_area_and_come_off_in_one_step() {
        use zcel_core::{Border, NumberFormat, Side};
        let mut s = GridState::new(Book::new());
        selecting(&mut s, "A2:A3,C4:D6");
        s.toggle_font(super::super::FontToggle::Bold);
        let bold = |s: &GridState, cell: &str| s.own_style(at(cell)).bold;
        assert!(bold(&s, "A2") && bold(&s, "A3") && bold(&s, "C4") && bold(&s, "D6"));
        assert!(!bold(&s, "B2") && !bold(&s, "C3"));
        s.undo();
        assert!(!bold(&s, "A2") && !bold(&s, "D6"));
        assert!(!s.can_undo());
        s.redo();
        assert!(bold(&s, "A3") && bold(&s, "C5"));

        // Each area is outlined by itself, as Range.BorderAround left
        // them: C4:D6 has no line between its cells.
        selecting(&mut s, "A2:A3,C4:D6");
        s.set_outside_borders(Border::thin());
        let side = |cell: &str, side: Side| s.own_style(at(cell)).borders.get(side).is_some();
        assert!(side("A2", Side::Top) && side("A2", Side::Left) && side("A2", Side::Right));
        assert!(!side("A2", Side::Bottom) && side("A3", Side::Bottom));
        assert!(side("C4", Side::Top) && side("C4", Side::Left) && !side("C4", Side::Right));
        assert!(side("D6", Side::Bottom) && side("D6", Side::Right) && !side("D6", Side::Top));

        selecting(&mut s, "A2:A3,C4:D6");
        s.set_number_format(NumberFormat::new("0.00".to_owned()));
        assert!(s.format_at(at("A3")).is_some() && s.format_at(at("D5")).is_some());
        assert!(s.format_at(at("B4")).is_none());
        s.clear_formatting();
        assert!(!bold(&s, "A2") && s.format_at(at("D5")).is_none());
        s.undo();
        assert!(bold(&s, "A2") && s.format_at(at("D5")).is_some());
    }

    #[test]
    fn the_status_bar_names_and_rules_take_every_area() {
        let mut s = GridState::new(Book::new());
        for (cell, value) in [("A2", "1"), ("A3", "2"), ("B3", "4"), ("C4", "8")] {
            s.set_cell(at(cell), value).unwrap();
        }
        selecting(&mut s, "A2:A3,C4:D6");
        let stats = s.selection_stats();
        assert_eq!((stats.count, stats.sum), (3, 11.));
        // A cell in two areas counts twice, as for Excel.
        s.select_areas(ranges("A2:B3,B3:C4"), at("A2"));
        let stats = s.selection_stats();
        assert_eq!((stats.count, stats.sum), (5, 19.));

        selecting(&mut s, "A2:A3,C4:D6");
        assert_eq!(s.name_box_text(), "C4", "the active cell");
        assert_eq!(
            s.selection_definition(),
            "Sheet1!$A$2:$A$3,Sheet1!$C$4:$D$6",
            "as Names.Add wrote it"
        );
        s.set_print_area();
        assert_eq!(s.page_setup().print_area, ranges("A2:A3,C4:D6"));

        use zcel_core::{DataValidation, Rule, StylePatch, ValidationKind};
        s.set_validation(DataValidation {
            formula1: "1".into(),
            formula2: "5".into(),
            ..DataValidation::new(ValidationKind::WholeNumber)
        })
        .unwrap();
        let ruled = |s: &GridState, cell: &str| s.book.validation_at(s.sheet(), at(cell)).is_some();
        assert!(ruled(&s, "A3") && ruled(&s, "D6") && !ruled(&s, "B3"));
        s.undo();
        assert!(!ruled(&s, "A3") && !ruled(&s, "D6"));
        s.redo();
        s.select_areas(ranges("A3,C4"), at("A3"));
        s.clear_validation();
        assert!(ruled(&s, "A2") && !ruled(&s, "A3") && !ruled(&s, "C4") && ruled(&s, "D4"));

        selecting(&mut s, "A2:A3,C4:D6");
        let bold = StylePatch {
            bold: Some(true),
            ..StylePatch::default()
        };
        s.add_conditional_rule(Rule::Blanks { not: true }, bold, false)
            .unwrap();
        assert_eq!(s.conditional_rules().len(), 1, "one rule over both");
        assert_eq!(s.conditional_rules()[0].ranges, ranges("A2:A3,C4:D6"));
    }

    #[test]
    fn a_copy_of_several_areas_pastes_as_one_block() {
        let mut s = GridState::new(Book::new());
        for (cell, input) in [
            ("A1", "1"),
            ("A2", "2"),
            ("B1", "x"),
            ("C1", "=A1*10"),
            ("C2", "=A2*10"),
        ] {
            s.set_cell(at(cell), input).unwrap();
        }
        selecting(&mut s, "A1:A2,C1:C2");
        let text = s.copy(false).unwrap();
        assert_eq!(text, "1\t10\n2\t20", "the block, closed up");
        assert_eq!(s.clip_ranges(), ranges("A1:A2,C1:C2"));
        s.select(at("E5"), false);
        s.try_paste(Some(&text)).unwrap();
        let inputs = |s: &GridState, cells: &[&str]| -> Vec<String> {
            let input = |c: &&str| s.input(at(c)).unwrap_or_default().into_owned();
            cells.iter().map(input).collect()
        };
        // Each formula moves by how far its own cell did.
        assert_eq!(
            inputs(&s, &["E5", "E6", "F5", "F6"]),
            ["1", "2", "=D5*10", "=D6*10"]
        );
        assert_eq!(s.selection(), range("E5:F6"));
        s.undo();
        assert_eq!(inputs(&s, &["E5", "E6", "F5", "F6"]), ["", "", "", ""]);
        assert!(!s.can_undo(), "one step");

        // Areas that do not close up into a block, and a cut, are refused.
        selecting(&mut s, "A1:A2,C1");
        assert_eq!(s.copy(false), None);
        assert_eq!(s.take_refusal().as_deref(), Some(MULTIPLE_SELECTIONS));
        selecting(&mut s, "A1:A2,C1:C2");
        assert_eq!(s.copy(true), None);
        assert_eq!(s.take_refusal().as_deref(), Some(MULTIPLE_SELECTIONS));
        assert_eq!(inputs(&s, &["A1", "C2"]), ["1", "=A2*10"]);

        // Onto areas the copy does not go into a whole number of times,
        // Excel's words.
        s.select(at("A1"), false);
        s.select(at("A2"), true);
        let text = s.copy(false).unwrap();
        selecting(&mut s, "E1:E2,G1:G3");
        s.try_paste(Some(&text)).unwrap();
        assert_eq!(
            s.take_refusal().as_deref(),
            Some(super::super::clipboard::PASTE_SIZES_DIFFER)
        );
        assert_eq!(inputs(&s, &["E1", "G1"]), ["", ""]);
    }

    #[test]
    fn commands_for_one_area_refuse_several_in_excels_words() {
        let mut s = GridState::new(Book::new());
        for cell in ["A1", "A2", "A3", "C1", "C2", "C3"] {
            s.set_cell(at(cell), "5").unwrap();
        }
        selecting(&mut s, "A1:A2,C1:C2");
        assert_eq!(s.sort_by_active(false, false), Err(MULTIPLE_SELECTIONS));
        assert_eq!(s.toggle_filter(), Err(MULTIPLE_SELECTIONS));
        let keys = || vec![zcel_core::SortKey::ascending(0)];
        let sorted = s.sort_with_keys(range("A1:A2"), false, keys());
        assert_eq!(sorted, Err(MULTIPLE_SELECTIONS));
        let sorted = s.sort_left_to_right(range("A1:C1"), keys());
        assert_eq!(sorted, Err(MULTIPLE_SELECTIONS));
        assert_eq!(s.subtotal_list(), Err(MULTIPLE_SELECTIONS));
        assert_eq!(s.duplicates_list(false), Err(MULTIPLE_SELECTIONS));
        assert!(s.text_to_columns_source().is_err());
        assert_eq!(s.advanced_filter_ranges(), Err(MULTIPLE_SELECTIONS));
        let consolidation = zcel_core::Consolidation {
            sources: vec!["Sheet1!$E$1:$E$2".into()],
            ..Default::default()
        };
        let refused = s.consolidate(&consolidation, "Book");
        assert_eq!(refused, Err(MULTIPLE_SELECTIONS.to_owned()));
        assert!(s.make_data_table("A1", "").is_err());
        assert!(s.insert_sparklines(zcel_core::SparklineKind::Line).is_err());
        assert!(s.insert_pivot_table().is_err());
        // A chart is made of areas that close up into a block of
        // numbers, as Excel makes it; as many rows as columns are charted
        // by rows, where each series would read cells that are apart.
        assert!(s.insert_chart(zcel_core::chart::ChartType::Column).is_err());
        selecting(&mut s, "A1:A3,C1:C3");
        assert!(s.insert_chart(zcel_core::chart::ChartType::Column).is_ok());
        s.undo();
        selecting(&mut s, "A1:A2,C2:C3");
        assert!(s.insert_chart(zcel_core::chart::ChartType::Column).is_err());
        selecting(&mut s, "A1:A2,C1:C2");
        s.toggle_format_painter(false);
        assert_eq!(s.take_refusal().as_deref(), Some(MULTIPLE_SELECTIONS));
        assert!(s.format_painter().is_none());
        s.set_hyperlink("https://example.com/", None).unwrap();
        assert_eq!(s.take_refusal().as_deref(), Some(MULTIPLE_SELECTIONS));
        // Rows selected twice are not inserted or deleted.
        s.delete_lines(Axis::Rows).unwrap();
        assert_eq!(s.take_refusal().as_deref(), Some(OVERLAPPING_SELECTIONS));
        assert!(!s.can_undo());
    }

    /// More areas than there are undo steps are still one step, and a
    /// command of several steps is one when the history is full.
    #[test]
    fn a_command_is_one_step_whatever_the_history_holds() {
        let mut s = GridState::new(Book::new());
        for i in 0..150 {
            s.set_cell(CellRef::new(i * 2, 0), "5").unwrap();
        }
        s.type_text("x");
        s.confirm(true);
        let every = (0..150).map(|i| CellRange::single(CellRef::new(i * 2, 0)));
        s.select_areas(every.collect(), at("A1"));
        s.delete();
        let filled = |s: &GridState| {
            let held = |i: &u32| s.display(CellRef::new(i * 2, 0)).is_some();
            (0..150).filter(held).count()
        };
        assert_eq!(filled(&s), 0);
        s.undo();
        assert_eq!(filled(&s), 150);
        s.redo();
        assert_eq!(filled(&s), 0);

        let mut s = GridState::new(Book::new());
        for i in 0..110 {
            s.type_text(&i.to_string());
            s.confirm(true);
        }
        let shown = |s: &GridState, cell: &str| s.input(at(cell)).unwrap_or_default().into_owned();
        s.define_name("Third", None, "Sheet1!$A$3").unwrap();
        selecting(&mut s, "A3");
        s.shift_cells(true, Axis::Rows).unwrap();
        assert_eq!((shown(&s, "A3"), shown(&s, "A4")), ("".into(), "2".into()));
        s.undo();
        assert_eq!((shown(&s, "A3"), shown(&s, "A4")), ("2".into(), "3".into()));
        assert_eq!(s.book.name_formula("Third", None), Some("Sheet1!$A$3"));
    }

    #[test]
    fn a_command_refused_leaves_the_selection_and_what_can_be_redone() {
        let mut s = GridState::new(Book::new());
        selecting(&mut s, "C2");
        s.set_style(zcel_core::StylePatch {
            unlocked: Some(true),
            ..Default::default()
        });
        for cell in ["A1", "C2"] {
            s.set_cell(at(cell), "5").unwrap();
        }
        s.protect_sheet(zcel_core::SheetProtection::default(), "");
        selecting(&mut s, "C2");
        s.type_text("6");
        s.confirm(true);
        s.undo();
        assert!(s.can_redo());
        selecting(&mut s, "C2,A1");
        s.delete();
        assert!(s.take_refusal().is_some());
        assert_eq!(shown(&s), "C2,A1");
        assert_eq!(s.display(at("C2")).as_deref(), Some("5"));
        assert!(s.can_redo());
        s.redo();
        assert_eq!(s.display(at("C2")).as_deref(), Some("6"));
    }

    #[test]
    fn ctrl_click_on_a_selected_header_takes_the_line_out() {
        let mut s = GridState::new(Book::new());
        s.select_columns(0, false);
        s.select_columns(3, true);
        s.add_columns(1);
        s.select_columns(2, true);
        s.end_selecting();
        assert_eq!(shown(&s), "A:A,D:D");
        assert!(s.line_selected(Axis::Cols, 3) && !s.line_selected(Axis::Cols, 1));
        // Rows alone; one across columns would be cut out of those too.
        s.select_rows(1, false);
        s.add_rows(4);
        s.end_selecting();
        s.add_rows(4);
        s.end_selecting();
        assert_eq!(shown(&s), "2:2");
        // The only column selected stays selected.
        s.select_columns(1, false);
        s.add_columns(1);
        s.end_selecting();
        assert_eq!(shown(&s), "B:B");
    }

    /// Read from Excel's `SpecialCells`: one cell among several areas is
    /// itself, not the sheet.
    #[test]
    fn go_to_special_looks_in_the_areas_alone() {
        use zcel_core::{SpecialCells, SpecialValues};
        let mut s = GridState::new(Book::new());
        for cell in ["A1", "A2", "A3", "A4", "A5", "C1", "D9"] {
            s.set_cell(at(cell), "1").unwrap();
        }
        selecting(&mut s, "A1:A5,C1");
        s.select_special(SpecialCells::Constants(SpecialValues::ALL))
            .unwrap();
        assert_eq!(shown(&s), "A1:A5,C1");
        selecting(&mut s, "A1:A7,B2");
        s.select_special(SpecialCells::Blanks).unwrap();
        assert_eq!(shown(&s), "A6:A7,B2");
    }

    #[test]
    fn merging_areas_keeps_those_merged_already() {
        use super::super::MergeKind;
        let mut s = GridState::new(Book::new());
        selecting(&mut s, "A1:B1");
        s.merge_cells(MergeKind::Merge).unwrap();
        selecting(&mut s, "A1:B1,D1:E1");
        s.merge_cells(MergeKind::Merge).unwrap();
        assert_eq!(s.merge_at(at("A1")), Some(range("A1:B1")));
        assert_eq!(s.merge_at(at("D1")), Some(range("D1:E1")));
        s.merge_cells(MergeKind::Merge).unwrap();
        assert!(s.merge_at(at("A1")).is_none() && s.merge_at(at("D1")).is_none());
        s.undo();
        assert!(s.merge_at(at("A1")).is_some() && s.merge_at(at("D1")).is_some());
    }

    #[test]
    fn an_area_that_would_land_past_the_sheets_end_is_left_out() {
        let mut s = GridState::new(Book::new());
        s.set_cell(at("A1"), "1").unwrap();
        s.set_cell(at("C1"), "3").unwrap();
        selecting(&mut s, "A1,C1");
        let text = s.copy(false).unwrap();
        s.select(at("XFD1"), false);
        s.try_paste(Some(&text)).unwrap();
        assert_eq!(s.input(at("XFD1")).as_deref(), Some("1"));
    }

    /// `ClearOutline` and `SparklineGroups` took every area in Excel;
    /// `AutoOutline` refused several.
    #[test]
    fn outlines_and_sparklines_of_every_area() {
        let mut s = GridState::new(Book::new());
        for rows in ["2:4", "8:10"] {
            let (a, b) = rows.split_once(':').unwrap();
            s.select_rows(a.parse::<u32>().unwrap() - 1, false);
            s.select_rows(b.parse::<u32>().unwrap() - 1, true);
            s.group_lines(Axis::Rows).unwrap();
        }
        s.select_areas(ranges("A2:A3,A8:A9"), at("A2"));
        s.auto_outline().unwrap();
        assert!(s.take_refusal().is_some());
        s.clear_outline().unwrap();
        let levels = |s: &GridState| -> Vec<u8> {
            let level = |row| s.book.outline_level(s.sheet(), Axis::Rows, row);
            (0..12).map(level).collect()
        };
        assert_eq!(levels(&s), [0, 0, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0]);
        s.undo();
        assert_eq!(levels(&s), [0, 1, 1, 1, 0, 0, 0, 1, 1, 1, 0, 0]);

        for row in 1..=3 {
            s.set_cell(at(&format!("A{row}")), "1").unwrap();
            s.set_cell(at(&format!("B{row}")), "2").unwrap();
        }
        selecting(&mut s, "A1:B3");
        s.insert_sparklines(zcel_core::SparklineKind::Line).unwrap();
        s.select_areas(ranges("C1,C3"), at("C1"));
        assert!(s.clear_sparklines());
        let drawn = |s: &GridState, cell| s.book.sparkline_group_at(s.sheet(), at(cell)).is_some();
        assert!(!drawn(&s, "C1") && drawn(&s, "C2") && !drawn(&s, "C3"));
        s.undo();
        assert!(drawn(&s, "C1") && drawn(&s, "C3"));
    }

    /// What a case of the oracle leaves: the inputs of A1:H10, with the
    /// merged cells and the hidden rows when there are any.
    fn dumped(s: &GridState) -> String {
        let cells = range("A1:H10");
        let mut inputs = Vec::new();
        let mut merged = Vec::new();
        for row in cells.start.row..=cells.end.row {
            for col in cells.start.col..=cells.end.col {
                let cell = CellRef::new(row, col);
                if let Some(input) = s.input(cell).filter(|i| !i.is_empty()) {
                    inputs.push(format!("{cell}={input}"));
                }
                if s.merge_at(cell).is_some() {
                    merged.push(cell.to_string());
                }
            }
        }
        let hidden: Vec<String> = (0..10)
            .filter(|row| s.is_row_hidden(*row))
            .map(|row| (row + 1).to_string())
            .collect();
        let mut out = inputs.join(" ");
        if !merged.is_empty() {
            out += &format!(" | merged {}", merged.join(" "));
        }
        if !hidden.is_empty() {
            out += &format!(" | hidden {}", hidden.join(" "));
        }
        out
    }

    /// Runs the oracle's `command` on the selection. Returns whether
    /// zcel refused it.
    fn run(s: &mut GridState, command: &str) -> bool {
        let refused = match command {
            "copy-paste-f1" => match s.copy(false) {
                Some(text) => {
                    s.select(at("F1"), false);
                    s.try_paste(Some(&text)).is_err()
                }
                None => true,
            },
            "cut" => s.copy(true).is_none(),
            "clear-contents" => {
                s.delete();
                false
            }
            "delete-up" => s.shift_cells(false, Axis::Rows).is_err(),
            "delete-left" => s.shift_cells(false, Axis::Cols).is_err(),
            "insert-down" => s.shift_cells(true, Axis::Rows).is_err(),
            "insert-right" => s.shift_cells(true, Axis::Cols).is_err(),
            "delete-rows" => s.delete_lines(Axis::Rows).is_err(),
            "insert-rows" => s.insert_lines(Axis::Rows).is_err(),
            "delete-columns" => s.delete_lines(Axis::Cols).is_err(),
            "insert-columns" => s.insert_lines(Axis::Cols).is_err(),
            "merge" => s.merge_cells(super::super::MergeKind::Merge).is_err(),
            // One column has nothing to merge across: Excel does nothing
            // and says nothing, zcel says so.
            "merge-across" => {
                let _ = s.merge_cells(super::super::MergeKind::Across);
                false
            }
            "fill-down" => s.try_fill_down().is_err(),
            "fill-right" => s.try_fill_right().is_err(),
            "fill-up" => s.try_fill_up().is_err(),
            "fill-left" => s.try_fill_left().is_err(),
            "series" => s
                .try_fill_series(super::super::series::SeriesRequest {
                    rows: false,
                    kind: Some(zcel_core::series::SeriesKind::Linear),
                    step: 1.,
                    stop: None,
                    trend: false,
                })
                .is_err(),
            "enter-all" => {
                s.type_text("=ROW()");
                s.confirm_all();
                false
            }
            "paste-cell-onto" | "paste-2x1-onto" => {
                let kept = (s.areas(), s.active());
                s.select(at("D1"), false);
                if command == "paste-2x1-onto" {
                    s.select(at("D2"), true);
                }
                let text = s.copy(false).unwrap();
                s.select_areas(kept.0, kept.1);
                s.try_paste(Some(&text)).is_err()
            }
            "hide-rows" => s.hide_lines(Axis::Rows).is_err(),
            "sort" => s.sort_by_active(false, false).is_err(),
            "filter" => s.toggle_filter().is_err(),
            "table" => {
                let (scope, headers) = s.table_insert_scope();
                s.insert_table(scope, headers).is_err()
            }
            "remove-duplicates" => s.duplicates_list(false).is_err(),
            "text-to-columns" => s.text_to_columns_source().is_err(),
            "subtotal" => s.subtotal_list().is_err(),
            "group" => s.group_lines(Axis::Rows).is_err(),
            other => panic!("no such command: {other}"),
        };
        s.take_refusal().is_some() || refused
    }

    /// Each command on each selection of several areas does what Excel
    /// did (`tools/oracle/windows/multi-areas.ps1`), refusals included.
    #[test]
    fn commands_over_several_areas_do_what_excels_do() {
        let oracle = include_str!("../../../zcel_core/tests/oracle/multi-areas.txt");
        let mut wrong = Vec::new();
        let mut cases = 0;
        for line in oracle.lines().filter(|l| !l.starts_with('#')) {
            let (case, excel) = line.split_once(" => ").unwrap();
            let (command, selection) = case.split_once(" | ").unwrap();
            let mut s = GridState::new(Book::new());
            for row in 1..=6 {
                for (col, name) in ["A", "B", "C", "D"].iter().enumerate() {
                    let value = (row * 10 + col + 1).to_string();
                    s.set_cell(at(&format!("{name}{row}")), &value).unwrap();
                }
            }
            if selection == "A:A,C:C" {
                s.select_columns(0, false);
                s.add_columns(2);
            } else {
                // As `Range.Select` leaves them: the first area's first
                // cell the active one.
                let areas = ranges(selection);
                let active = areas[0].start;
                s.select_areas(areas, active);
            }
            let before = dumped(&s);
            let refused = run(&mut s, command);
            let zcel = if refused {
                assert_eq!(dumped(&s), before, "{case}: refused, yet changed");
                "refused".to_owned()
            } else {
                dumped(&s)
            };
            cases += 1;
            if zcel != excel {
                wrong.push(format!("{case}\n  excel: {excel}\n  zcel:  {zcel}"));
            }
        }
        assert!(cases > 100, "{cases} cases");
        assert!(
            wrong.is_empty(),
            "{} differ:\n{}",
            wrong.len(),
            wrong.join("\n")
        );
    }

    #[test]
    fn undo_and_redo_select_the_areas_a_step_was_made_from() {
        // As Excel's Undo and Redo did after Bold on A1:A2,C1:C2 and a
        // click elsewhere: both left A1:A2,C1:C2 selected.
        let mut s = GridState::new(Book::new());
        selecting(&mut s, "A1:A2,C1:C2");
        s.set_style(zcel_core::StylePatch {
            bold: Some(true),
            ..Default::default()
        });
        s.select(at("E5"), false);
        s.undo();
        assert_eq!(shown(&s), "A1:A2,C1:C2");
        assert_eq!(s.active(), at("C1"));
        s.select(at("E5"), false);
        s.redo();
        assert_eq!(shown(&s), "A1:A2,C1:C2");
        // A step made for the active cell alone too.
        selecting(&mut s, "B4,D4:D5,F4");
        s.type_text("7");
        s.confirm(true);
        s.select(at("A9"), false);
        s.undo();
        assert_eq!(shown(&s), "B4,D4:D5,F4");
        assert_eq!(s.active(), at("F4"));
        // A step made from one area leaves one selected.
        s.select(at("A9"), false);
        s.type_text("1");
        s.confirm(true);
        selecting(&mut s, "A1,C1");
        s.undo();
        assert_eq!(shown(&s), "A9");
    }

    #[test]
    fn each_sheet_keeps_its_areas_and_the_book_is_told_them() {
        let mut book = Book::new();
        let first = book.first_sheet();
        let second = book.add_sheet(None, None).unwrap();
        let mut s = GridState::new(book);
        selecting(&mut s, "B2:B3,D2:E3,G1");
        s.switch_sheet(second);
        assert_eq!(shown(&s), "A1");
        s.switch_sheet(first);
        assert_eq!(shown(&s), "B2:B3,D2:E3,G1");
        s.store_views();
        assert_eq!(s.book.selection_areas(first), ranges("B2:B3,D2:E3,G1"));
        assert!(s.book.selection_areas(second).is_empty());
        // A book that has them opens with them selected.
        let mut book = s.book.clone();
        book.set_sheet_view(
            first,
            Some(zcel_core::SheetView {
                active: at("E3"),
                selection: range("D2:E3"),
                top_left: at("A1"),
            }),
        );
        let opened = GridState::new(book);
        assert_eq!(shown(&opened), "B2:B3,D2:E3,G1");
        assert_eq!(opened.active(), at("E3"));
        assert_eq!(opened.selection(), range("D2:E3"));
    }

    #[test]
    fn f8_extends_the_selection_until_f8_or_escape() {
        use super::super::Direction;
        let mut s = GridState::new(Book::new());
        s.select(at("B2"), false);
        s.toggle_extending();
        assert!(s.extending_selection());
        assert_eq!(s.mode_label(), "Extend Selection");
        s.arrow(Direction::Right, false);
        s.arrow(Direction::Down, false);
        assert_eq!(shown(&s), "B2:C3");
        // A click extends to the cell, as Shift+click does.
        s.click(at("E6"), false);
        assert_eq!(shown(&s), "B2:E6");
        assert_eq!(s.active(), at("B2"));
        s.home(false);
        assert_eq!(shown(&s), "A2:B6");
        s.toggle_extending();
        assert!(!s.extending_selection());
        s.arrow(Direction::Right, false);
        assert_eq!(shown(&s), "C2");
        // Escape ends it, and Shift+F8 takes over from it.
        s.toggle_extending();
        s.cancel();
        assert!(!s.extending_selection());
        s.toggle_extending();
        s.toggle_adding();
        assert!(!s.extending_selection() && s.adding_to_selection());
        s.toggle_extending();
        assert!(s.extending_selection() && !s.adding_to_selection());
        assert_eq!(s.mode_label(), "Extend Selection");
        // The other areas stay while the last is extended.
        s.cancel();
        selecting(&mut s, "A1,C1");
        s.toggle_extending();
        s.arrow(Direction::Down, false);
        assert_eq!(shown(&s), "A1,C1:C2");
    }
}
