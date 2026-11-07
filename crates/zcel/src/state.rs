//! Grid interaction state: selection, editing modes and the scroll viewport.
//!
//! Deliberately free of GPUI so the keyboard and mouse behaviour can be unit
//! tested. The view in `workbook.rs` only translates events into calls here.

use zcel_core::{CellRange, CellRef, Direction, MAX_COLS, MAX_ROWS, Sheet, TextBuffer};

/// How an in-progress edit was started, which decides what arrow keys do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKind {
    /// Started by typing over a cell: arrow keys commit and move.
    Enter,
    /// Started with F2, a double-click or the formula bar: arrow keys move the caret.
    Edit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Editor {
    pub buffer: TextBuffer,
    pub kind: EditKind,
    /// A reference being chosen with the arrow keys or mouse ("Point" mode).
    pub point: Option<Point>,
}

impl Editor {
    fn new(text: &str, kind: EditKind) -> Self {
        Self {
            buffer: TextBuffer::new(text),
            kind,
            point: None,
        }
    }

    /// Whether a reference may be inserted at the caret: inside a formula,
    /// right after an operator, `(` or `,`.
    fn wants_reference(&self) -> bool {
        let (before, _) = self.buffer.split_at_cursor();
        before.starts_with('=')
            && before
                .trim_end()
                .ends_with(['=', '(', ',', '+', '-', '*', '/', '^', '&', '<', '>'])
    }

    /// Points at `range`: replaces the reference being pointed at, or inserts
    /// a new one at the caret.
    fn point_at(&mut self, anchor: CellRef, extent: CellRef) {
        let at = match &self.point {
            Some(p) => p.start..p.end,
            None => self.buffer.cursor()..self.buffer.cursor(),
        };
        let text = CellRange::new(anchor, extent).to_string();
        let end = at.start + text.len();
        self.buffer.replace(at.clone(), &text);
        self.point = Some(Point {
            start: at.start,
            end,
            anchor,
            extent,
        });
    }
}

/// The reference inserted by pointing: where its text sits in the buffer and
/// which cells it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    start: usize,
    end: usize,
    anchor: CellRef,
    extent: CellRef,
}

impl Point {
    pub fn range(&self) -> CellRange {
        CellRange::new(self.anchor, self.extent)
    }
}

#[derive(Debug)]
pub struct GridState {
    pub sheet: Sheet,
    /// The cell that receives input. It stays put while a selection is extended,
    /// and Enter/Tab move it around inside a multi-cell selection.
    active: CellRef,
    /// The fixed corner of the selection.
    anchor: CellRef,
    /// The far corner of the selection, moved by shift-navigation.
    extent: CellRef,
    editor: Option<Editor>,
    /// Column where a run of Tab presses started, so Enter returns to it.
    tab_origin: Option<u32>,
    /// Why the last commit was refused, e.g. a formula syntax error.
    error: Option<String>,
    /// Top-left visible cell.
    origin: CellRef,
    /// Rows and columns that fit fully in the viewport.
    capacity: (u32, u32),
}

impl GridState {
    pub fn new(sheet: Sheet) -> Self {
        let a1 = CellRef::new(0, 0);
        Self {
            sheet,
            active: a1,
            anchor: a1,
            extent: a1,
            editor: None,
            tab_origin: None,
            error: None,
            origin: a1,
            capacity: (1, 1),
        }
    }

    pub fn active(&self) -> CellRef {
        self.active
    }

    pub fn selection(&self) -> CellRange {
        CellRange::new(self.anchor, self.extent)
    }

    pub fn editor(&self) -> Option<&Editor> {
        self.editor.as_ref()
    }

    pub fn origin(&self) -> CellRef {
        self.origin
    }

    /// Text for the formula bar: the edit buffer, or the active cell's raw input.
    pub fn formula_text(&self) -> &str {
        match &self.editor {
            Some(e) => e.buffer.text(),
            None => self.sheet.input(self.active).unwrap_or_default(),
        }
    }

    /// Why the edit could not be committed, if it could not.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn mode_label(&self) -> &'static str {
        match &self.editor {
            None => "Ready",
            Some(e) if e.point.is_some() => "Point",
            Some(e) if e.kind == EditKind::Enter => "Enter",
            Some(_) => "Edit",
        }
    }

    /// The range a formula reference is being pointed at, if any.
    pub fn point_range(&self) -> Option<CellRange> {
        self.editor.as_ref()?.point.map(|p| p.range())
    }

    /// Tells the state how many whole rows and columns are visible.
    pub fn set_capacity(&mut self, rows: u32, cols: u32) {
        self.capacity = (rows.max(1), cols.max(1));
        self.origin = self.clamp_origin(self.origin);
    }

    // ---- Selection -------------------------------------------------------

    /// Selects `cell`, or extends the selection to it.
    pub fn select(&mut self, cell: CellRef, extend: bool) {
        if !self.commit() {
            return;
        }
        self.extent = cell;
        if !extend {
            self.active = cell;
            self.anchor = cell;
        }
        self.tab_origin = None;
        self.scroll_into_view(cell);
    }

    /// Mouse press on a cell. While typing a formula where a reference fits,
    /// this inserts (or with Shift, extends) a reference instead of selecting.
    pub fn click(&mut self, cell: CellRef, extend: bool) {
        if let Some(editor) = &mut self.editor
            && (editor.point.is_some() || editor.wants_reference())
        {
            let anchor = match editor.point {
                Some(p) if extend => p.anchor,
                _ => cell,
            };
            editor.point_at(anchor, cell);
            return;
        }
        self.select(cell, extend);
    }

    /// Mouse drag: extend the selection, or the pointed-at reference, to
    /// `cell`. Returns whether anything changed.
    pub fn drag_to(&mut self, cell: CellRef) -> bool {
        if let Some(editor) = &mut self.editor {
            return match editor.point {
                Some(p) if p.extent != cell => {
                    editor.point_at(p.anchor, cell);
                    self.scroll_into_view(cell);
                    true
                }
                _ => false,
            };
        }
        if self.extent == cell {
            return false;
        }
        self.extent = cell;
        self.scroll_into_view(cell);
        true
    }

    pub fn select_all(&mut self) {
        if self.editor.is_some() {
            return;
        }
        self.anchor = CellRef::new(0, 0);
        self.extent = CellRef::new(MAX_ROWS - 1, MAX_COLS - 1);
    }

    // ---- Keyboard navigation --------------------------------------------

    /// Arrow keys. While typing a formula they point at a reference; in
    /// Edit mode left/right move the caret; otherwise they commit and move.
    pub fn arrow(&mut self, dir: Direction, extend: bool) {
        let (dr, dc) = dir.delta();
        if let Some(editor) = &mut self.editor {
            if editor.kind == EditKind::Enter
                && (editor.point.is_some() || editor.wants_reference())
            {
                let p = editor.point.unwrap_or(Point {
                    start: 0,
                    end: 0,
                    anchor: self.active,
                    extent: self.active,
                });
                let extent = p.extent.offset(dr, dc);
                let anchor = if extend { p.anchor } else { extent };
                editor.point_at(anchor, extent);
                self.scroll_into_view(extent);
                return;
            }
            if editor.kind == EditKind::Edit {
                match dir {
                    Direction::Left if !extend => editor.buffer.move_left(),
                    Direction::Right if !extend => editor.buffer.move_right(),
                    _ => {}
                }
                editor.point = None;
                return;
            }
        }
        let from = if extend { self.extent } else { self.active };
        self.select(from.offset(dr, dc), extend);
    }

    /// Cmd/Ctrl + arrow: jump to the edge of the current data region.
    pub fn jump(&mut self, dir: Direction, extend: bool) {
        if self.is_editing_in_place() || !self.commit() {
            return;
        }
        let from = if extend { self.extent } else { self.active };
        let to = self.sheet.jump(from, dir);
        self.select(to, extend);
    }

    /// Page Up / Page Down: move the view and the selection by one screen.
    pub fn page(&mut self, down: bool, extend: bool) {
        if self.is_editing_in_place() {
            return;
        }
        let rows = i64::from(self.capacity.0) * if down { 1 } else { -1 };
        self.origin = self.clamp_origin(self.origin.offset(rows, 0));
        let from = if extend { self.extent } else { self.active };
        self.select(from.offset(rows, 0), extend);
    }

    /// Home: caret to start while editing, otherwise column A of this row.
    pub fn home(&mut self, extend: bool) {
        match &mut self.editor {
            Some(e) if e.kind == EditKind::Edit => {
                e.buffer.move_home();
                e.point = None;
            }
            _ => {
                let from = if extend { self.extent } else { self.active };
                self.select(CellRef::new(from.row, 0), extend);
            }
        }
    }

    /// End: caret to end while editing; otherwise does nothing (no End mode yet).
    pub fn end(&mut self) {
        if let Some(e) = &mut self.editor
            && e.kind == EditKind::Edit
        {
            e.buffer.move_end();
            e.point = None;
        }
    }

    /// Cmd/Ctrl + Home: go to A1.
    pub fn go_home(&mut self) {
        if !self.is_editing_in_place() {
            self.select(CellRef::new(0, 0), false);
        }
    }

    /// Enter / Shift+Enter: commit, then move down / up.
    pub fn confirm(&mut self, forward: bool) {
        if !self.commit() {
            return;
        }
        if !self.selection().is_single() {
            self.cycle_in_selection(forward, true);
        } else if let (true, Some(col)) = (forward, self.tab_origin) {
            self.select(CellRef::new(self.active.row, col).offset(1, 0), false);
        } else {
            self.select(self.active.offset(if forward { 1 } else { -1 }, 0), false);
        }
    }

    /// Tab / Shift+Tab: commit, then move right / left.
    pub fn tab(&mut self, forward: bool) {
        if !self.commit() {
            return;
        }
        if !self.selection().is_single() {
            self.cycle_in_selection(forward, false);
            return;
        }
        let origin = match (forward, self.tab_origin) {
            (true, None) => Some(self.active.col),
            (_, origin) => origin,
        };
        self.select(self.active.offset(0, if forward { 1 } else { -1 }), false);
        self.tab_origin = origin;
    }

    /// Moves the active cell within a multi-cell selection without changing it,
    /// wrapping at the edges like data entry in a selected block.
    fn cycle_in_selection(&mut self, forward: bool, down: bool) {
        let r = self.selection();
        let (rows, cols) = (u64::from(r.rows()), u64::from(r.cols()));
        let total = rows * cols;
        let (row, col) = (
            u64::from(self.active.row - r.start.row),
            u64::from(self.active.col - r.start.col),
        );
        // Linear index in column-major order for Enter, row-major for Tab.
        let ix = if down {
            col * rows + row
        } else {
            row * cols + col
        };
        let ix = if forward {
            (ix + 1) % total
        } else {
            (ix + total - 1) % total
        };
        let (row, col) = if down {
            (ix % rows, ix / rows)
        } else {
            (ix / cols, ix % cols)
        };
        // Both fit in u32: they are offsets inside a sheet-sized range.
        self.active = CellRef::new(r.start.row + row as u32, r.start.col + col as u32);
        self.scroll_into_view(self.active);
    }

    // ---- Editing ---------------------------------------------------------

    /// Printable input: insert into the edit, or start one replacing the cell.
    pub fn type_text(&mut self, text: &str) {
        match &mut self.editor {
            Some(e) => {
                e.buffer.insert(text);
                e.point = None;
            }
            None => {
                self.editor = Some(Editor::new(text, EditKind::Enter));
                self.scroll_into_view(self.active);
            }
        }
    }

    /// F2: edit the active cell in place, or toggle Enter/Edit while editing.
    pub fn toggle_edit(&mut self) {
        match &mut self.editor {
            Some(e) => {
                e.kind = match e.kind {
                    EditKind::Enter => EditKind::Edit,
                    EditKind::Edit => EditKind::Enter,
                };
                e.point = None;
            }
            None => self.begin_edit(),
        }
    }

    /// Double-click or formula bar click: edit the cell's existing content.
    pub fn begin_edit(&mut self) {
        match &mut self.editor {
            Some(e) => {
                e.kind = EditKind::Edit;
                e.point = None;
            }
            None => {
                let text = self.sheet.input(self.active).unwrap_or_default();
                self.editor = Some(Editor::new(text, EditKind::Edit));
                self.scroll_into_view(self.active);
            }
        }
    }

    /// Writes the edit buffer to the active cell. Returns `false`, keeping the
    /// editor open in Edit mode, when the formula has a syntax error.
    pub fn commit(&mut self) -> bool {
        let Some(editor) = &mut self.editor else {
            return true;
        };
        match self.sheet.set_input(self.active, editor.buffer.text()) {
            Ok(()) => {
                self.editor = None;
                self.error = None;
                true
            }
            Err(e) => {
                editor.kind = EditKind::Edit;
                editor.point = None;
                self.error = Some(e.to_string());
                false
            }
        }
    }

    /// Escape: drop the edit, leaving the cell unchanged.
    pub fn cancel(&mut self) {
        self.editor = None;
        self.error = None;
    }

    /// Backspace: delete before the caret, or clear the active cell and start
    /// typing into it.
    pub fn backspace(&mut self) {
        match &mut self.editor {
            Some(e) => {
                e.buffer.backspace();
                e.point = None;
            }
            None => {
                // Clearing never involves a formula, so it cannot fail.
                let _ = self.sheet.set_input(self.active, "");
                self.type_text("");
            }
        }
    }

    /// Forward delete: delete after the caret, or clear the whole selection.
    pub fn delete(&mut self) {
        match &mut self.editor {
            Some(e) => {
                e.buffer.delete();
                e.point = None;
            }
            None => self.sheet.clear_range(self.selection()),
        }
    }

    fn is_editing_in_place(&self) -> bool {
        self.editor
            .as_ref()
            .is_some_and(|e| e.kind == EditKind::Edit)
    }

    // ---- Viewport --------------------------------------------------------

    /// Scrolls the view by whole rows and columns.
    pub fn scroll_by(&mut self, rows: i64, cols: i64) {
        self.origin = self.clamp_origin(self.origin.offset(rows, cols));
    }

    fn scroll_into_view(&mut self, cell: CellRef) {
        let (rows, cols) = self.capacity;
        let fit = |origin: u32, at: u32, span: u32| {
            if at < origin {
                at
            } else if at >= origin + span {
                at + 1 - span
            } else {
                origin
            }
        };
        let origin = CellRef::new(
            fit(self.origin.row, cell.row, rows),
            fit(self.origin.col, cell.col, cols),
        );
        self.origin = self.clamp_origin(origin);
    }

    fn clamp_origin(&self, origin: CellRef) -> CellRef {
        let (rows, cols) = self.capacity;
        CellRef::new(
            origin.row.min(MAX_ROWS.saturating_sub(rows)),
            origin.col.min(MAX_COLS.saturating_sub(cols)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::CellValue;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn state() -> GridState {
        let mut s = GridState::new(Sheet::new());
        s.set_capacity(10, 5);
        s
    }

    #[test]
    fn typing_then_enter_commits_and_moves_down() {
        let mut s = state();
        s.type_text("4");
        s.type_text("2");
        assert_eq!(s.mode_label(), "Enter");
        s.confirm(true);
        assert_eq!(s.sheet.get(at("A1")), Some(&CellValue::Number(42.0)));
        assert_eq!(s.active(), at("A2"));
        assert_eq!(s.mode_label(), "Ready");
    }

    #[test]
    fn typing_replaces_existing_content() {
        let mut s = state();
        s.sheet.set_input(at("A1"), "old").unwrap();
        s.type_text("n");
        s.confirm(true);
        assert_eq!(s.sheet.input(at("A1")), Some("n"));
    }

    #[test]
    fn escape_cancels_edit() {
        let mut s = state();
        s.sheet.set_input(at("A1"), "keep").unwrap();
        s.type_text("x");
        s.cancel();
        assert_eq!(s.sheet.input(at("A1")), Some("keep"));
        assert_eq!(s.active(), at("A1"));
    }

    #[test]
    fn arrows_commit_in_enter_mode_but_move_caret_in_edit_mode() {
        let mut s = state();
        s.type_text("a");
        s.arrow(Direction::Right, false);
        assert_eq!(s.sheet.input(at("A1")), Some("a"));
        assert_eq!(s.active(), at("B1"));

        s.select(at("A1"), false);
        s.toggle_edit(); // F2 keeps content, caret at end
        s.arrow(Direction::Left, false);
        s.type_text("b");
        assert_eq!(s.formula_text(), "ba");
        s.arrow(Direction::Down, false); // ignored in Edit mode
        assert_eq!(s.active(), at("A1"));
        s.confirm(true);
        assert_eq!(s.sheet.input(at("A1")), Some("ba"));
    }

    #[test]
    fn enter_after_tabs_returns_to_starting_column() {
        let mut s = state();
        s.select(at("B2"), false);
        s.type_text("1");
        s.tab(true);
        s.type_text("2");
        s.tab(true);
        assert_eq!(s.active(), at("D2"));
        s.confirm(true);
        assert_eq!(s.active(), at("B3"));
        // An arrow key breaks the Tab run.
        s.tab(true);
        s.arrow(Direction::Right, false);
        s.confirm(true);
        assert_eq!(s.active(), at("D4"));
    }

    #[test]
    fn shift_arrows_extend_while_active_cell_stays() {
        let mut s = state();
        s.select(at("B2"), false);
        s.arrow(Direction::Right, true);
        s.arrow(Direction::Down, true);
        assert_eq!(s.active(), at("B2"));
        assert_eq!(s.selection().to_string(), "B2:C3");
        s.arrow(Direction::Up, false);
        assert_eq!(s.selection().to_string(), "B1");
    }

    #[test]
    fn enter_cycles_within_selection() {
        let mut s = state();
        s.select(at("A1"), false);
        s.select(at("B2"), true);
        let mut seen = Vec::new();
        for _ in 0..5 {
            seen.push(s.active().to_string());
            s.confirm(true);
        }
        assert_eq!(seen, ["A1", "A2", "B1", "B2", "A1"]);
        assert_eq!(s.selection().to_string(), "A1:B2");
        // The fifth Enter wrapped back to A2; Shift+Tab steps back row-wise.
        assert_eq!(s.active(), at("A2"));
        s.tab(false);
        assert_eq!(s.active(), at("B1"));
    }

    #[test]
    fn delete_clears_selection_and_backspace_starts_edit() {
        let mut s = state();
        for r in ["A1", "A2", "B1"] {
            s.sheet.set_input(at(r), "x").unwrap();
        }
        s.select(at("A2"), true); // A1:A2
        s.delete();
        assert_eq!(s.sheet.len(), 1);

        s.select(at("B1"), false);
        s.backspace();
        assert!(s.sheet.is_empty());
        assert_eq!(s.mode_label(), "Enter");
    }

    #[test]
    fn viewport_follows_active_cell() {
        let mut s = state(); // 10 rows x 5 cols visible
        s.select(at("A15"), false);
        assert_eq!(s.origin(), at("A6"));
        s.select(at("H15"), false);
        assert_eq!(s.origin(), at("D6"));
        s.select(at("A1"), false);
        assert_eq!(s.origin(), at("A1"));
        s.page(true, false);
        assert_eq!((s.origin(), s.active()), (at("A11"), at("A11")));
        s.scroll_by(-100, 0);
        assert_eq!(s.origin(), at("A1"));
        s.scroll_by(i64::from(MAX_ROWS), 0);
        assert_eq!(s.origin().row, MAX_ROWS - 10);
    }

    #[test]
    fn formulas_recalculate_as_cells_change() {
        let mut s = state();
        for input in ["2", "3", "=A1*A2"] {
            s.type_text(input);
            s.confirm(true);
        }
        assert_eq!(s.sheet.get(at("A3")), Some(&CellValue::Number(6.0)));
        s.select(at("A1"), false);
        s.type_text("10");
        s.confirm(true);
        assert_eq!(s.sheet.get(at("A3")), Some(&CellValue::Number(30.0)));
        // The formula bar shows the formula, not its result.
        s.select(at("A3"), false);
        assert_eq!(s.formula_text(), "=A1*A2");
    }

    #[test]
    fn syntax_error_keeps_editor_open() {
        let mut s = state();
        s.type_text("=SUM(1,");
        s.confirm(true);
        assert_eq!(s.active(), at("A1"));
        assert_eq!(s.mode_label(), "Edit");
        assert!(s.error().is_some());
        s.select(at("C3"), false); // clicking away is refused too
        assert_eq!(s.active(), at("A1"));
        s.type_text("2)");
        s.confirm(true);
        assert_eq!(s.sheet.get(at("A1")), Some(&CellValue::Number(3.0)));
        assert_eq!((s.active(), s.error()), (at("A2"), None));
    }

    #[test]
    fn arrows_point_at_references_while_typing_a_formula() {
        let mut s = state();
        s.select(at("C3"), false);
        s.type_text("=");
        s.arrow(Direction::Up, false);
        assert_eq!((s.formula_text(), s.mode_label()), ("=C2", "Point"));
        s.arrow(Direction::Left, false); // moves the reference, not the cell
        assert_eq!(s.formula_text(), "=B2");
        s.arrow(Direction::Down, true); // Shift extends it to a range
        assert_eq!(s.formula_text(), "=B2:B3");
        assert_eq!(
            s.point_range().map(|r| r.to_string()).as_deref(),
            Some("B2:B3")
        );
        s.type_text("*2"); // typing leaves Point mode
        assert_eq!(s.mode_label(), "Enter");
        // "=B2:B3*2" then "+": a new reference starts from the active cell.
        s.type_text("+");
        s.arrow(Direction::Right, false);
        assert_eq!(s.formula_text(), "=B2:B3*2+D3");
        s.type_text(" ");
        // After a finished reference nothing fits, so the arrow commits and moves.
        s.arrow(Direction::Down, false);
        assert_eq!(s.active(), at("C4"));
        assert_eq!(s.sheet.input(at("C3")), Some("=B2:B3*2+D3 "));
    }

    #[test]
    fn clicking_cells_inserts_references_into_formulas() {
        let mut s = state();
        s.type_text("=SUM(");
        s.click(at("B2"), false);
        assert!(s.drag_to(at("B5")));
        s.type_text(")+");
        s.click(at("D1"), false);
        s.click(at("E1"), false); // replaces the reference still being pointed at
        assert_eq!(s.formula_text(), "=SUM(B2:B5)+E1");
        assert_eq!(s.active(), at("A1"));
        // Outside a formula a click just selects.
        s.confirm(true);
        s.type_text("text");
        s.click(at("D4"), false);
        assert_eq!(s.active(), at("D4"));
        assert_eq!(s.sheet.input(at("A2")), Some("text"));
    }

    #[test]
    fn edit_mode_arrows_move_the_caret_even_in_formulas() {
        let mut s = state();
        s.type_text("=1+");
        s.toggle_edit();
        s.arrow(Direction::Left, false);
        assert_eq!(s.mode_label(), "Edit");
        assert_eq!(s.formula_text(), "=1+");
    }

    #[test]
    fn jump_uses_data_edges() {
        let mut s = state();
        for r in ["A1", "A2", "A3"] {
            s.sheet.set_input(at(r), "x").unwrap();
        }
        s.jump(Direction::Down, true);
        assert_eq!(s.selection().to_string(), "A1:A3");
        s.jump(Direction::Down, false); // from the active cell, A1
        assert_eq!(s.selection().to_string(), "A3");
        s.jump(Direction::Down, false);
        assert_eq!(s.active(), CellRef::new(MAX_ROWS - 1, 0));
    }
}
