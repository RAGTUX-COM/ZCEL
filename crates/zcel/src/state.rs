//! Grid interaction state: selection, editing modes and the scroll viewport.
//!
//! Deliberately free of GPUI so the keyboard and mouse behaviour can be unit
//! tested. The view in `workbook.rs` only translates events into calls here.

use std::collections::BTreeMap;

use zcel_core::formula::{self, shift_references};
use zcel_core::{
    CellRange, CellRef, CellValue, Direction, MAX_COLS, MAX_ROWS, NumberFormat, Sheet, TextBuffer,
    delimited,
};

/// Width of a column nobody has resized, in pixels.
pub const DEFAULT_COL_WIDTH: f32 = 96.;
/// Columns cannot be narrower than this.
pub const MIN_COL_WIDTH: f32 = 8.;

/// Pastes that would write more cells than this paste once instead of tiling.
const MAX_TILED_EDITS: u64 = 1_000_000;

/// One undoable step.
#[derive(Debug, Clone)]
struct Change {
    /// Inputs that reverse the step.
    edits: Vec<(CellRef, String)>,
    /// Format layers to restore, for steps that changed formats.
    formats: Option<Vec<(CellRange, NumberFormat)>>,
    /// `(anchor, extent, active)` before the step, restored by undo and redo.
    selection: (CellRef, CellRef, CellRef),
}

/// Copied or cut cells, kept so pastes can carry formulas, not just text.
#[derive(Debug, Clone)]
struct Clip {
    source: CellRange,
    /// Occupied cells and their raw inputs, at their source positions.
    cells: Vec<(CellRef, String)>,
    /// Paste inputs as-is: true for cuts (which move) and external text.
    verbatim: bool,
    cut: bool,
    /// The text put on the system clipboard, to recognise our own copy.
    text: String,
}

impl Clip {
    /// Cells from tab-separated clipboard text written by another app.
    fn from_text(text: &str) -> Self {
        let rows = delimited::parse(text, '\t');
        let width = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let cells = rows
            .iter()
            .enumerate()
            .flat_map(|(r, row)| {
                row.iter()
                    .enumerate()
                    .filter(|(_, v)| !v.is_empty())
                    .map(move |(c, v)| {
                        // Row/column counts come from clipboard text, far below u32::MAX.
                        (CellRef::new(r as u32, c as u32), v.clone())
                    })
            })
            .collect();
        let end = CellRef::new(rows.len().max(1) as u32 - 1, width as u32 - 1);
        Self {
            source: CellRange::new(CellRef::new(0, 0), end),
            cells,
            verbatim: true,
            cut: false,
            text: text.to_owned(),
        }
    }
}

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
    undo: Vec<Change>,
    redo: Vec<Change>,
    clip: Option<Clip>,
    /// Bumped by every change to the sheet, so views can tell when the
    /// document differs from what was last saved.
    revision: u64,
    /// Top-left visible cell.
    origin: CellRef,
    /// Rows that fit fully in the viewport.
    visible_rows: u32,
    /// Width of the cell area, in pixels.
    viewport_width: f32,
    /// Columns whose width differs from [`DEFAULT_COL_WIDTH`].
    col_widths: BTreeMap<u32, f32>,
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
            undo: Vec::new(),
            redo: Vec::new(),
            clip: None,
            revision: 0,
            origin: a1,
            visible_rows: 1,
            viewport_width: DEFAULT_COL_WIDTH,
            col_widths: BTreeMap::new(),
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

    /// Tells the state how many whole rows fit and how wide the cell area is.
    pub fn set_viewport(&mut self, rows: u32, width: f32) {
        self.visible_rows = rows.max(1);
        self.viewport_width = width.max(MIN_COL_WIDTH);
        self.origin = self.clamp_origin(self.origin);
    }

    // ---- Columns ---------------------------------------------------------

    pub fn col_width(&self, col: u32) -> f32 {
        self.col_widths
            .get(&col)
            .copied()
            .unwrap_or(DEFAULT_COL_WIDTH)
    }

    pub fn set_col_width(&mut self, col: u32, width: f32) {
        let width = width.max(MIN_COL_WIDTH).round();
        if width == DEFAULT_COL_WIDTH {
            self.col_widths.remove(&col);
        } else {
            self.col_widths.insert(col, width);
        }
        self.origin = self.clamp_origin(self.origin);
    }

    /// Left edge of `col` relative to the first visible column, in pixels
    /// (negative for columns scrolled off to the left).
    pub fn col_offset(&self, col: u32) -> f32 {
        let (lo, hi, sign) = if col >= self.origin.col {
            (self.origin.col, col, 1.)
        } else {
            (col, self.origin.col, -1.)
        };
        let custom: f32 = self
            .col_widths
            .range(lo..hi)
            .map(|(_, w)| w - DEFAULT_COL_WIDTH)
            .sum();
        sign * ((hi - lo) as f32 * DEFAULT_COL_WIDTH + custom)
    }

    /// Columns from the first visible one that fit fully (at least one).
    pub fn visible_cols(&self) -> u32 {
        let mut width = 0.;
        let mut count = 0;
        for col in self.origin.col..MAX_COLS {
            width += self.col_width(col);
            if width > self.viewport_width {
                break;
            }
            count += 1;
        }
        count.max(1)
    }

    /// The leftmost first-visible column that still shows `col` fully.
    fn leftmost_origin_showing(&self, col: u32) -> u32 {
        let mut start = col;
        let mut width = self.col_width(col);
        while start > 0 && width + self.col_width(start - 1) <= self.viewport_width {
            start -= 1;
            width += self.col_width(start);
        }
        start
    }

    /// Clicking a column header: select whole columns.
    pub fn select_columns(&mut self, col: u32, extend: bool) {
        if !self.commit() {
            return;
        }
        if extend {
            self.anchor.row = 0;
        } else {
            self.anchor = CellRef::new(0, col);
            self.active = CellRef::new(self.origin.row, col);
        }
        self.extent = CellRef::new(MAX_ROWS - 1, col);
        self.tab_origin = None;
        self.reveal(None, Some(col));
    }

    /// Clicking a row header: select whole rows.
    pub fn select_rows(&mut self, row: u32, extend: bool) {
        if !self.commit() {
            return;
        }
        if extend {
            self.anchor.col = 0;
        } else {
            self.anchor = CellRef::new(row, 0);
            self.active = CellRef::new(row, self.origin.col);
        }
        self.extent = CellRef::new(row, MAX_COLS - 1);
        self.tab_origin = None;
        self.reveal(Some(row), None);
    }

    /// Whether whole columns (`true`, `false`) or whole rows (`false`, `true`)
    /// are selected, for naming the selection.
    pub fn whole_lines(&self) -> (bool, bool) {
        let r = self.selection();
        (
            r.start.row == 0 && r.end.row == MAX_ROWS - 1,
            r.start.col == 0 && r.end.col == MAX_COLS - 1,
        )
    }

    // ---- Selection -------------------------------------------------------

    /// Selects `cell`, or extends the selection to it.
    pub fn select(&mut self, cell: CellRef, extend: bool) {
        if !self.commit() {
            return;
        }
        let previous = self.extent;
        self.extent = cell;
        if !extend {
            self.active = cell;
            self.anchor = cell;
        }
        self.tab_origin = None;
        self.reveal_moved(cell, previous);
    }

    /// Scrolls to `cell` along the axes on which it differs from `previous`,
    /// so extending a whole-column selection sideways does not jump to its
    /// last row.
    fn reveal_moved(&mut self, cell: CellRef, previous: CellRef) {
        self.reveal(
            (cell.row != previous.row).then_some(cell.row),
            (cell.col != previous.col).then_some(cell.col),
        );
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
        let previous = self.extent;
        self.extent = cell;
        self.reveal_moved(cell, previous);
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
        let rows = i64::from(self.visible_rows) * if down { 1 } else { -1 };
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
        let text = editor.buffer.text().to_owned();
        if let Some(src) = text.strip_prefix('=')
            && let Err(e) = formula::parse(src)
        {
            editor.kind = EditKind::Edit;
            editor.point = None;
            self.error = Some(e.to_string());
            return false;
        }
        self.editor = None;
        self.error = None;
        if self.sheet.input(self.active).unwrap_or_default() != text {
            // Like other spreadsheets, editing a cell ends the copy marquee.
            self.clip = None;
            self.apply(vec![(self.active, text)]);
        }
        true
    }

    /// Escape: drop the edit, leaving the cell unchanged, or else clear the
    /// copy marquee.
    pub fn cancel(&mut self) {
        if self.editor.is_none() {
            self.clip = None;
        }
        self.editor = None;
        self.error = None;
    }

    // ---- History ---------------------------------------------------------

    /// Applies `edits` as one undoable step.
    fn apply(&mut self, edits: Vec<(CellRef, String)>) {
        if edits.is_empty() {
            return;
        }
        let selection = (self.anchor, self.extent, self.active);
        let inverse = self.sheet.apply(&edits);
        self.revision += 1;
        self.undo.push(Change {
            edits: inverse,
            formats: None,
            selection,
        });
        self.redo.clear();
    }

    /// Applies a number format to the selection, as one undoable step.
    pub fn set_number_format(&mut self, format: NumberFormat) {
        if !self.commit() {
            return;
        }
        let previous = self.sheet.format_layers().to_vec();
        self.sheet.set_format(self.selection(), format);
        self.revision += 1;
        self.undo.push(Change {
            edits: Vec::new(),
            formats: Some(previous),
            selection: (self.anchor, self.extent, self.active),
        });
        self.redo.clear();
    }

    /// Shows one more (or fewer) decimal place in the selection, starting
    /// from the active cell's format. A General number starts from the
    /// decimals it currently shows.
    pub fn change_decimals(&mut self, delta: i32) {
        let format = match self.sheet.format_at(self.active) {
            Some(format) => format.with_decimals(delta),
            None => {
                let shown = match self.sheet.get(self.active) {
                    Some(CellValue::Number(n)) => zcel_core::format_general(*n),
                    _ => String::new(),
                };
                let decimals = shown.split_once('.').map_or(0, |(_, f)| f.len()) as i32;
                let decimals = (decimals + delta).max(0) as usize;
                Some(NumberFormat::new(if decimals == 0 {
                    "0".to_owned()
                } else {
                    format!("0.{}", "0".repeat(decimals))
                }))
            }
        };
        if let Some(format) = format {
            self.set_number_format(format);
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    #[cfg(test)]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    #[cfg(test)]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Reverts the last change, or abandons the edit in progress.
    pub fn undo(&mut self) {
        if self.editor.is_some() {
            self.cancel();
            return;
        }
        if let Some(change) = self.undo.pop() {
            let change = self.revert(change);
            self.redo.push(change);
        }
    }

    pub fn redo(&mut self) {
        if self.editor.is_some() {
            return;
        }
        if let Some(change) = self.redo.pop() {
            let change = self.revert(change);
            self.undo.push(change);
        }
    }

    /// Applies a change's edits and returns the change that reverses it.
    fn revert(&mut self, change: Change) -> Change {
        let edits = self.sheet.apply(&change.edits);
        let formats = change.formats.map(|layers| {
            let current = self.sheet.format_layers().to_vec();
            self.sheet.set_format_layers(layers);
            current
        });
        self.revision += 1;
        let (anchor, extent, active) = change.selection;
        (self.anchor, self.extent, self.active) = (anchor, extent, active);
        self.tab_origin = None;
        self.clip = None;
        self.scroll_into_view(active);
        Change {
            edits,
            formats,
            selection: change.selection,
        }
    }

    // ---- Clipboard -------------------------------------------------------

    /// The range marked by the last copy or cut, until it is pasted (cut),
    /// edited or cleared with Escape.
    pub fn clip_range(&self) -> Option<CellRange> {
        self.clip.as_ref().map(|c| c.source)
    }

    /// Copies (or cuts) the selection. Returns the tab-separated displayed
    /// values for the system clipboard, or `None` while editing.
    pub fn copy(&mut self, cut: bool) -> Option<String> {
        if self.editor.is_some() {
            return None;
        }
        let source = self.selection();
        let cells: Vec<(CellRef, String)> = self
            .sheet
            .inputs_in(source)
            .into_iter()
            .map(|(at, input)| (at, input.to_owned()))
            .collect();
        // Text covers the selection up to its last occupied row and column,
        // so copying whole columns does not produce a million empty lines.
        let last_row = cells
            .iter()
            .map(|(at, _)| at.row)
            .max()
            .unwrap_or(source.start.row);
        let last_col = cells
            .iter()
            .map(|(at, _)| at.col)
            .max()
            .unwrap_or(source.start.col);
        let sheet = &self.sheet;
        let text = delimited::write(
            (source.start.row..=last_row).map(|row| {
                (source.start.col..=last_col).map(move |col| {
                    sheet
                        .get(CellRef::new(row, col))
                        .map(ToString::to_string)
                        .unwrap_or_default()
                })
            }),
            '\t',
            "\n",
        );
        self.clip = Some(Clip {
            source,
            cells,
            verbatim: cut,
            cut,
            text: text.clone(),
        });
        Some(text)
    }

    /// Pastes at the selection. Our own copies keep formulas, shifting their
    /// relative references; other text is pasted as typed input. A selection
    /// that is a whole multiple of the copied block is filled by tiling it.
    /// While editing, the first line of `clipboard` is inserted at the caret.
    pub fn paste(&mut self, clipboard: Option<&str>) {
        if let Some(editor) = &mut self.editor {
            if let Some(line) = clipboard.and_then(|t| t.lines().next()) {
                editor.buffer.insert(line);
                editor.point = None;
            }
            return;
        }
        let clip = match (&self.clip, clipboard) {
            (Some(clip), Some(text)) if clip.text == text => clip.clone(),
            (Some(clip), None) => clip.clone(),
            (_, Some(text)) => Clip::from_text(text),
            (None, None) => return,
        };

        let (rows, cols) = (clip.source.rows(), clip.source.cols());
        let target = self.selection();
        let tiles = (
            u64::from(target.rows() / rows),
            u64::from(target.cols() / cols),
        );
        let fits = target.rows().is_multiple_of(rows) && target.cols().is_multiple_of(cols);
        let small = tiles.0 * tiles.1 * (clip.cells.len() as u64).max(1) <= MAX_TILED_EDITS;
        let (tile_rows, tile_cols) = if fits && small && !clip.cut {
            (tiles.0 as u32, tiles.1 as u32)
        } else {
            (1, 1)
        };

        let start = target.start;
        let dest = CellRange::new(
            start,
            start.offset(
                i64::from(rows * tile_rows) - 1,
                i64::from(cols * tile_cols) - 1,
            ),
        );
        // Order matters: later edits to the same cell win.
        let mut edits: Vec<(CellRef, String)> = Vec::new();
        if clip.cut {
            edits.extend(clip.cells.iter().map(|(at, _)| (*at, String::new())));
        }
        edits.extend(
            self.sheet
                .inputs_in(dest)
                .into_iter()
                .map(|(at, _)| (at, String::new())),
        );
        for tile_row in 0..tile_rows {
            for tile_col in 0..tile_cols {
                let origin = (
                    i64::from(start.row) + i64::from(tile_row * rows),
                    i64::from(start.col) + i64::from(tile_col * cols),
                );
                for (from, input) in &clip.cells {
                    let row = origin.0 + i64::from(from.row - clip.source.start.row);
                    let col = origin.1 + i64::from(from.col - clip.source.start.col);
                    let (Ok(row), Ok(col)) = (u32::try_from(row), u32::try_from(col)) else {
                        continue;
                    };
                    if row >= MAX_ROWS || col >= MAX_COLS {
                        continue;
                    }
                    let to = CellRef::new(row, col);
                    let input = match input.strip_prefix('=') {
                        Some(src) if !clip.verbatim => {
                            let (dr, dc) = (
                                i64::from(to.row) - i64::from(from.row),
                                i64::from(to.col) - i64::from(from.col),
                            );
                            format!("={}", shift_references(src, dr, dc))
                        }
                        _ => input.clone(),
                    };
                    edits.push((to, input));
                }
            }
        }
        self.apply(edits);
        self.anchor = dest.start;
        self.active = dest.start;
        self.extent = dest.end;
        self.tab_origin = None;
        if clip.cut {
            self.clip = None;
        }
        self.scroll_into_view(dest.start);
    }

    /// Backspace: delete before the caret, or clear the active cell and start
    /// typing into it.
    pub fn backspace(&mut self) {
        match &mut self.editor {
            Some(e) => {
                e.buffer.backspace();
                e.point = None;
            }
            // Clears on commit, so Escape still restores the cell.
            None => self.type_text(""),
        }
    }

    /// Forward delete: delete after the caret, or clear the whole selection.
    pub fn delete(&mut self) {
        match &mut self.editor {
            Some(e) => {
                e.buffer.delete();
                e.point = None;
            }
            None => {
                let edits = self
                    .sheet
                    .inputs_in(self.selection())
                    .into_iter()
                    .map(|(at, _)| (at, String::new()))
                    .collect();
                self.apply(edits);
            }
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
        self.reveal(Some(cell.row), Some(cell.col));
    }

    /// Scrolls the least amount that shows `row` and `col` (either optional).
    fn reveal(&mut self, row: Option<u32>, col: Option<u32>) {
        let mut origin = self.origin;
        if let Some(row) = row {
            if row < origin.row {
                origin.row = row;
            } else if row >= origin.row + self.visible_rows {
                origin.row = row + 1 - self.visible_rows;
            }
        }
        if let Some(col) = col {
            if col < origin.col {
                origin.col = col;
            } else if self.col_offset(col + 1) > self.viewport_width {
                origin.col = self.leftmost_origin_showing(col);
            }
        }
        self.origin = self.clamp_origin(origin);
    }

    fn clamp_origin(&self, origin: CellRef) -> CellRef {
        CellRef::new(
            origin.row.min(MAX_ROWS.saturating_sub(self.visible_rows)),
            origin.col.min(self.leftmost_origin_showing(MAX_COLS - 1)),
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
        s.set_viewport(10, 5. * DEFAULT_COL_WIDTH);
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
        assert_eq!(s.mode_label(), "Enter");
        s.cancel(); // Escape keeps the content
        assert_eq!(s.sheet.input(at("B1")), Some("x"));
        s.backspace();
        s.confirm(true);
        assert!(s.sheet.is_empty());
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
    fn undo_and_redo_restore_cells_and_selection() {
        let mut s = state();
        s.type_text("1");
        s.confirm(true); // A1 = 1, now at A2
        s.type_text("=A1*2");
        s.confirm(true); // A2 = 2
        s.select(at("A1"), false);
        s.select(at("A2"), true);
        s.delete();
        assert!(s.sheet.is_empty());

        s.undo();
        assert_eq!(s.sheet.input(at("A2")), Some("=A1*2"));
        assert_eq!(s.selection().to_string(), "A1:A2");
        s.undo();
        assert_eq!(s.sheet.input(at("A2")), None);
        assert_eq!(s.active(), at("A2"));
        s.redo();
        assert_eq!(s.sheet.get(at("A2")), Some(&CellValue::Number(2.0)));
        // A new change discards the redo history.
        s.select(at("C1"), false);
        s.type_text("x");
        s.confirm(true);
        assert!(!s.can_redo());
        // Undo while typing just abandons the edit.
        s.type_text("y");
        s.undo();
        assert_eq!(s.sheet.input(at("C2")), None);
        assert!(s.can_undo());
    }

    #[test]
    fn unchanged_commit_is_not_recorded() {
        let mut s = state();
        s.sheet.set_input(at("A1"), "5").unwrap();
        s.toggle_edit();
        s.confirm(true);
        assert!(!s.can_undo());
    }

    #[test]
    fn copy_paste_shifts_relative_references() {
        let mut s = state();
        for (cell, input) in [("A1", "1"), ("A2", "2"), ("B1", "=A1*$A$1"), ("B2", "")] {
            s.sheet.set_input(at(cell), input).unwrap();
        }
        s.select(at("A1"), false);
        s.select(at("B2"), true);
        assert_eq!(s.copy(false).as_deref(), Some("1\t1\n2\t"));
        assert_eq!(
            s.clip_range().map(|r| r.to_string()).as_deref(),
            Some("A1:B2")
        );

        s.select(at("D5"), false);
        s.paste(Some("1\t1\n2\t"));
        assert_eq!(s.sheet.input(at("E5")), Some("=D5*$A$1"));
        assert_eq!(s.sheet.input(at("D6")), Some("2"));
        assert_eq!(s.selection().to_string(), "D5:E6");
        // Copy marquee survives a paste, so it can be pasted again.
        assert!(s.clip_range().is_some());

        // Pasting into a 4x2 selection tiles the 2x2 block twice.
        s.select(at("G1"), false);
        s.select(at("H4"), true);
        s.paste(None);
        assert_eq!(s.sheet.input(at("H3")), Some("=G3*$A$1"));
        s.undo();
        assert_eq!(s.sheet.input(at("H3")), None);
    }

    #[test]
    fn cut_paste_moves_cells_verbatim_once() {
        let mut s = state();
        s.sheet.set_input(at("A1"), "3").unwrap();
        s.sheet.set_input(at("B1"), "=A1+1").unwrap();
        s.select(at("B1"), false);
        s.copy(true);
        s.select(at("B3"), false);
        s.paste(None);
        assert_eq!(s.sheet.input(at("B1")), None);
        assert_eq!(s.sheet.input(at("B3")), Some("=A1+1"));
        assert_eq!(s.clip_range(), None);
        s.undo();
        assert_eq!(s.sheet.input(at("B1")), Some("=A1+1"));
        assert_eq!(s.sheet.input(at("B3")), None);
    }

    #[test]
    fn pastes_external_text_and_overwrites_blanks() {
        let mut s = state();
        s.sheet.set_input(at("B2"), "old").unwrap();
        s.select(at("A2"), false);
        s.paste(Some("name\tqty\n\"a, b\"\t\n=1+1\t3\n"));
        assert_eq!(s.sheet.input(at("B2")), Some("qty"));
        assert_eq!(s.sheet.input(at("A3")), Some("a, b"));
        assert_eq!(s.sheet.input(at("B3")), None, "blank in the paste clears");
        assert_eq!(s.sheet.get(at("A4")), Some(&CellValue::Number(2.0)));
        assert_eq!(s.selection().to_string(), "A2:B4");
    }

    #[test]
    fn paste_while_editing_inserts_text() {
        let mut s = state();
        s.type_text("=");
        s.paste(Some("SUM(A1:A3)\nignored"));
        assert_eq!(s.formula_text(), "=SUM(A1:A3)");
    }

    #[test]
    fn column_widths_drive_horizontal_scrolling() {
        let mut s = state(); // 10 rows x 480px: five default columns
        assert_eq!(s.visible_cols(), 5);
        s.set_col_width(1, 300.);
        assert_eq!(s.visible_cols(), 2); // A + wide B; C would overflow
        assert_eq!(s.col_offset(3), 96. + 300. + 96.);
        s.select(at("D1"), false);
        // Showing D fully: B + C + D is 492px, too wide for 480, so start at C.
        assert_eq!(s.origin(), at("C1"));
        assert_eq!(s.col_offset(0), -(96. + 300.));
        s.select(at("E1"), false); // C..E is 288px: already visible
        assert_eq!(s.origin(), at("C1"));
        s.select(at("A1"), false);
        assert_eq!(s.origin(), at("A1"));
        // Widths snap to whole pixels, have a minimum, and reset to default.
        s.set_col_width(1, 2.4);
        assert_eq!(s.col_width(1), MIN_COL_WIDTH);
        s.set_col_width(1, DEFAULT_COL_WIDTH);
        assert!(s.col_widths.is_empty());
        // The last columns stay reachable but the view cannot pass them.
        s.scroll_by(0, i64::from(MAX_COLS));
        assert_eq!(s.origin().col, MAX_COLS - 5);
    }

    #[test]
    fn header_clicks_select_whole_columns_and_rows() {
        let mut s = state();
        s.scroll_by(20, 0);
        s.select_columns(2, false);
        assert_eq!(s.selection().to_string(), "C1:C1048576");
        assert_eq!(s.active(), at("C21"), "active cell stays on screen");
        assert_eq!(s.whole_lines(), (true, false));
        s.select_columns(4, true);
        assert_eq!(s.selection().to_string(), "C1:E1048576");
        assert_eq!(
            s.origin().row,
            20,
            "extending sideways does not scroll down"
        );
        s.arrow(Direction::Right, true);
        assert_eq!(s.origin().row, 20);

        s.select_rows(29, false);
        assert_eq!(s.selection().to_string(), "A30:XFD30");
        assert_eq!(s.whole_lines(), (false, true));
        s.select_rows(27, true);
        assert_eq!(s.selection().to_string(), "A28:XFD30");
    }

    #[test]
    fn number_formats_are_undoable_and_decimals_adjust() {
        let mut s = state();
        s.sheet.set_input(at("A1"), "1.5").unwrap();
        s.sheet.set_input(at("A2"), "2").unwrap();
        s.select(at("A2"), true);
        s.set_number_format(NumberFormat::new("$#,##0.00"));
        assert_eq!(s.sheet.display(at("A2")).as_deref(), Some("$2.00"));
        s.change_decimals(-1);
        assert_eq!(s.sheet.display(at("A1")).as_deref(), Some("$1.5"));
        s.undo();
        s.undo();
        assert_eq!(s.sheet.display(at("A1")).as_deref(), Some("1.5"));
        s.redo();
        assert_eq!(s.sheet.display(at("A1")).as_deref(), Some("$1.50"));

        // From General, decimals start at what the number shows.
        s.select(at("C1"), false);
        s.type_text("3.25");
        s.confirm(false);
        s.change_decimals(1);
        assert_eq!(s.sheet.display(at("C1")).as_deref(), Some("3.250"));
        s.change_decimals(-3);
        assert_eq!(s.sheet.display(at("C1")).as_deref(), Some("3"));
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
