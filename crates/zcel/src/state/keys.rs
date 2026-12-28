//! What Excel's keys ask of the grid that no other command does: End mode,
//! the current region under Ctrl+A, copying from the cell above, the
//! corners of the selection, and going to the cells a formula reads or is
//! read by. The keys themselves are in `workbook/excel_keys.rs`.

use zcel_core::formula::{FunctionInfo, function_info};
use zcel_core::{CellRange, CellRef, Direction, SheetId, SpecialCells, TextBuffer};

use super::clipboard::value_as_input;
use super::{EditKind, Editor, GridState, TraceDirection};

/// The most areas the keys of precedents and dependents select, and the
/// most cells they follow.
const MOST_AREAS: usize = 5000;

/// What the keys leave behind for the next key.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct KeyModes {
    /// End mode, and what the grid was when End was pressed: anything done
    /// since has ended it.
    end: Option<(u64, SheetId, CellRef, CellRef)>,
    /// Ctrl+6: the drawings are not shown.
    objects_hidden: bool,
}

impl GridState {
    // ---- End mode ----------------------------------------------------------

    fn end_held(&self) -> (u64, SheetId, CellRef, CellRef) {
        (self.revision, self.sheet, self.active, self.extent)
    }

    /// Whether End was pressed and the next arrow jumps, which the status
    /// bar says.
    pub fn end_mode(&self) -> bool {
        self.editor.is_none()
            && self.drawing.is_none()
            && self.key_modes.end == Some(self.end_held())
    }

    /// End on the grid: turns End mode on, or off again.
    pub(super) fn toggle_end_mode(&mut self) {
        self.key_modes.end = match self.end_mode() {
            true => None,
            false => Some(self.end_held()),
        };
    }

    /// Ends End mode; whether it was on.
    pub(super) fn leave_end_mode(&mut self) -> bool {
        let on = self.end_mode();
        self.key_modes.end = None;
        on
    }

    /// Enter in End mode: the last cell of the row that holds anything.
    pub(super) fn end_of_row(&mut self) {
        let last = self
            .book
            .used_range(self.sheet)
            .map_or(self.active.col, |used| used.end.col);
        let row = CellRange::new(
            CellRef::new(self.active.row, 0),
            CellRef::new(self.active.row, last),
        );
        let col = self.values_in(row).map(|(at, _)| at.col).max();
        self.select(CellRef::new(self.active.row, col.unwrap_or(0)), false);
    }

    // ---- Selecting ---------------------------------------------------------

    /// Ctrl+A on the grid: the block of data around the active cell, and
    /// pressed again every cell. In a table its data comes first and the
    /// whole table second. Where the active cell stands alone it is every
    /// cell at once; with a drawing selected, every drawing. The active
    /// cell stays.
    pub fn select_region_or_all(&mut self) {
        if self.editor.is_some() {
            self.edit_text(TextBuffer::select_all);
            return;
        }
        if self.drawing.is_some() {
            let all: Vec<_> = self
                .drawings()
                .filter(|d| !d.hidden && self.may_select_drawing(d.id))
                .map(|d| d.id)
                .collect();
            self.select_drawings(&all);
            return;
        }
        let now = self.selection();
        let table = self.book.table_at(self.sheet, self.active);
        let steps: Vec<CellRange> = match table {
            Some(table) => {
                let data = table.data_range();
                let data = data.filter(|d| d.contains(self.active));
                data.into_iter().chain([table.range]).collect()
            }
            None => {
                let around = self.book.special_cells(
                    self.sheet,
                    CellRange::single(self.active),
                    self.active,
                    SpecialCells::CurrentRegion,
                );
                around.into_iter().filter(|r| !r.is_single()).collect()
            }
        };
        let holds = |r: &CellRange| now.contains(r.start) && now.contains(r.end);
        let next = steps.into_iter().find(|r| !holds(r));
        let Some(next) = next.filter(|_| self.select_limit().is_none()) else {
            self.select_all();
            return;
        };
        let active = self.active;
        self.drop_areas();
        self.select_areas(vec![next], active);
    }

    /// Shift+Backspace: the active cell alone stays selected.
    pub fn select_active_only(&mut self) {
        if self.editor.is_none() {
            let active = self.active;
            self.select_alone(active);
        }
    }

    /// Ctrl+.: the active cell goes to the next corner of the selection,
    /// clockwise.
    pub fn next_corner(&mut self) {
        if self.editor.is_some() {
            return;
        }
        let r = self.selection();
        let corners = [
            r.start,
            CellRef::new(r.start.row, r.end.col),
            r.end,
            CellRef::new(r.end.row, r.start.col),
        ]
        .map(|c| self.merge_anchor(c));
        let mut round = Vec::new();
        for corner in corners {
            if !round.contains(&corner) {
                round.push(corner);
            }
        }
        let next = match round.iter().position(|c| *c == self.active) {
            Some(i) => (i + 1) % round.len(),
            None => 0,
        };
        self.active = round[next];
        self.tab_origin = None;
        self.scroll_into_view(self.active);
    }

    /// Alt+Page Down and Page Up: moves the view and the selection by one
    /// screen to the right or the left.
    pub fn page_across(&mut self, right: bool) {
        if self.is_editing_in_place() || self.select_limit().is_some() {
            return;
        }
        let cols = i64::from(self.visible_cols().max(1)) * if right { 1 } else { -1 };
        self.origin = self.clamp_origin(self.step(self.origin, 0, cols));
        let extend = self.extends(false);
        let from = if extend { self.extent } else { self.active };
        self.select(self.step(from, 0, cols), extend);
    }

    /// Ctrl+[ and Ctrl+]: selects the cells the selected formulas read
    /// directly, or the formulas that read the selected cells; with `all`
    /// (Ctrl+Shift+{ and }) those behind them too. Ctrl+[ goes to another
    /// sheet when nothing on this one is read.
    pub fn select_related(
        &mut self,
        direction: TraceDirection,
        all: bool,
    ) -> Result<(), &'static str> {
        const NONE: &str = "No cells were found.";
        if !self.commit() {
            return Ok(());
        }
        let here = self.sheet;
        let mut from: Vec<CellRef> = Vec::new();
        for area in self.areas() {
            let cells: Vec<CellRef> = match direction {
                TraceDirection::Precedents => self.book.formulas_shown_in(here, area),
                TraceDirection::Dependents if area.is_single() => vec![area.start],
                TraceDirection::Dependents => self.values_in(area).map(|(at, _)| at).collect(),
            };
            from.extend(cells);
            if from.len() > MOST_AREAS {
                return Err("Too many cells are selected to follow their formulas.");
            }
        }
        // A protected sheet keeps what a hidden formula reads to itself.
        if direction == TraceDirection::Precedents {
            from.retain(|at| !self.formula_hidden(*at));
        }
        let mut found: Vec<(SheetId, CellRange)> = Vec::new();
        for at in from {
            let of = match (direction, all) {
                (TraceDirection::Precedents, false) => self.book.direct_precedents(here, at),
                (TraceDirection::Dependents, false) => self.book.direct_dependents(here, at),
                (TraceDirection::Precedents, true) => self.book.precedent_levels(here, at).concat(),
                (TraceDirection::Dependents, true) => self.book.dependent_levels(here, at).concat(),
            };
            found.extend(of);
            if found.len() > MOST_AREAS {
                break;
            }
        }
        let on = match found.iter().any(|(sheet, _)| *sheet == here) {
            true => here,
            false => match found.first() {
                Some((sheet, _)) if direction == TraceDirection::Precedents && !all => *sheet,
                _ => return Err(NONE),
            },
        };
        let mut areas: Vec<CellRange> = Vec::new();
        for (sheet, range) in found {
            // One inside another is selected once.
            let known = |a: &CellRange| a.contains(range.start) && a.contains(range.end);
            if sheet == on && !areas.iter().any(known) {
                areas.retain(|a| !(range.contains(a.start) && range.contains(a.end)));
                areas.push(range);
            }
        }
        areas.sort_by_key(|a| (a.start, a.end));
        let Some(first) = areas.first().map(|a| a.start) else {
            return Err(NONE);
        };
        self.go_to_areas(on, areas, first)
    }

    /// Selects `areas` of `sheet`, `active` the active cell, and shows it.
    pub(super) fn go_to_areas(
        &mut self,
        sheet: SheetId,
        areas: Vec<CellRange>,
        active: CellRef,
    ) -> Result<(), &'static str> {
        if self.book.sheet_visibility(sheet) != zcel_core::SheetVisibility::Visible {
            return Err("Reference isn't valid.");
        }
        self.switch_sheet(sheet);
        self.drop_areas();
        let active = self.merge_anchor(active);
        self.select_areas(areas, active);
        self.scroll_into_view(self.active);
        Ok(())
    }

    // ---- Entering ----------------------------------------------------------

    /// Ctrl+' and Ctrl+Shift+": what the cell above the active one holds,
    /// its formula as it stands (its references do not move) or its value,
    /// put into the entry at the caret, which begins if there is none.
    pub fn copy_from_above(&mut self, value: bool) {
        let (sheet, at) = match &self.editor {
            Some(editor) => editor.home,
            None => (self.sheet, self.active),
        };
        let Some(above) = at.row.checked_sub(1) else {
            return;
        };
        let above = CellRef::new(above, at.col);
        let above = match self.book.merge_at(sheet, above) {
            Some(merged) => merged.start,
            None => above,
        };
        let Some(input) = self.book.input(sheet, above) else {
            return;
        };
        // An earlier value would stay when the cell has its new one. Which
        // formulas have theirs is not known before all are done.
        if value && input.starts_with('=') && self.book.has_calculation_left() {
            self.refuse("The cell above is still being calculated.");
            return;
        }
        let text = match self.book.get(sheet, above) {
            // A formula's value is written as it would be typed.
            Some(shown) if value && input.starts_with('=') => value_as_input(shown),
            _ => self.shown_input(&input, self.entry_cell()).into_owned(),
        };
        if let Some(e) = &mut self.editor {
            e.buffer.insert(&text);
            e.point = None;
            return;
        }
        if self.refuse_entry(super::protection::AfterUnlock::Type(text.clone())) {
            return;
        }
        let home = (self.sheet, self.active);
        let buffer = TextBuffer::typed_over(self.held_buffer(), &text);
        self.editor = Some(Editor::with_buffer(buffer, EditKind::Edit, home));
        self.scroll_into_view(self.active);
    }

    /// The function whose name ends at the entry's caret, or just before a
    /// `(` there, and whether the parenthesis is there.
    fn name_at_caret(&self) -> Option<(&'static FunctionInfo, bool)> {
        let e = self.editor.as_ref().filter(|e| e.is_formula())?;
        if e.buffer.selection().is_some() {
            return None;
        }
        let typed = e.buffer.text().get(1..e.buffer.cursor())?;
        // Not in a text or a sheet's name.
        if typed.matches('"').count() % 2 == 1 || typed.matches('\'').count() % 2 == 1 {
            return None;
        }
        let (typed, open) = match typed.strip_suffix('(') {
            Some(name) => (name, true),
            None => (typed, false),
        };
        let start = typed
            .rfind(|c: char| !(c.is_alphanumeric() || c == '.' || c == '_'))
            .map_or(0, |i| {
                i + typed[i..].chars().next().map_or(1, char::len_utf8)
            });
        let name = typed[start..].to_uppercase();
        let known = self.formula_locale.invariant_function_name(&name);
        Some((function_info(known.unwrap_or(&name))?, open))
    }

    /// Whether the caret is right of a function's name.
    pub fn call_at_caret(&self) -> bool {
        self.name_at_caret().is_some()
    }

    /// The same for Ctrl+A to open its Function Arguments; the parentheses are written if they are
    /// not there, and the caret goes between them.
    pub fn enter_call_at_caret(&mut self) -> bool {
        let Some((_, open)) = self.name_at_caret() else {
            return false;
        };
        if !open && let Some(e) = &mut self.editor {
            if e.buffer.text()[e.buffer.cursor()..].starts_with('(') {
                e.buffer.move_right();
            } else {
                e.buffer.insert("()");
                e.buffer.move_left();
            }
            e.point = None;
        }
        true
    }

    /// Ctrl+Shift+A in a formula: right of a function's name its
    /// arguments' names in parentheses, the names selected so that typing
    /// takes their place.
    pub fn insert_argument_names(&mut self) {
        let Some((info, open)) = self.name_at_caret() else {
            return;
        };
        let names: Vec<&str> = info
            .arg_list()
            .iter()
            .map(|a| a.trim_matches(['[', ']']))
            .map(|a| if a == "\u{2026}" { "..." } else { a })
            .collect();
        let names = names.join(&self.formula_locale.list_separator().to_string());
        if let Some(e) = &mut self.editor {
            if !open {
                e.buffer.insert("(");
            }
            let start = e.buffer.cursor();
            e.buffer.insert(&format!("{names})"));
            e.buffer.move_to(start, false);
            e.buffer.move_to(start + names.len(), true);
            e.point = None;
        }
    }

    // ---- Objects -----------------------------------------------------------

    /// Whether Ctrl+6 has hidden the drawings.
    pub fn objects_hidden(&self) -> bool {
        self.key_modes.objects_hidden
    }

    /// Whether `drawing` is to be seen. The chart of a chart sheet always
    /// is.
    pub fn drawing_shown(&self, drawing: &zcel_core::Drawing) -> bool {
        !drawing.hidden && (!self.objects_hidden() || self.on_chart_sheet())
    }

    /// Ctrl+6: hides the drawings of every sheet from this window, or
    /// shows them again. The book is not changed.
    pub fn toggle_objects(&mut self) {
        self.key_modes.objects_hidden ^= true;
        if !self.on_chart_sheet() {
            self.drawing = None;
        }
    }

    /// The direction a key of End mode jumps in.
    pub(super) fn jump_from_end(&mut self, dir: Direction, extend: bool) -> bool {
        if !self.leave_end_mode() {
            return false;
        }
        self.jump(dir, extend);
        true
    }
}
