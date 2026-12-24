//! Checkbox cells in the grid: made over the selection, ticked and
//! unticked with Space and a click, and taken away with Delete, each one
//! undoable step. What each does to which cells is what Excel does
//! (`tools/oracle/windows/checkbox-keys.ps1`).

use zcel_core::{CellRange, CellRef, CellValue, SheetId, StylePatch};

use super::{FormatLayers, GridState};

/// Up to how many cells of a selection are looked at one by one. Of a
/// larger one, such as whole columns, it is those the sheet uses.
const MOST_CELLS: u64 = 100_000;

const TRUE: &str = "TRUE";
const FALSE: &str = "FALSE";

impl GridState {
    /// Whether the box in a checkbox cell is ticked: `None` for a cell
    /// that shows no box, and `Some(None)` for a box over an empty cell.
    pub fn checkbox(&self, at: CellRef) -> Option<Option<bool>> {
        let ticked = match self.value(at) {
            None => None,
            Some(CellValue::Bool(on)) => Some(*on),
            Some(_) => return None,
        };
        let shows = !self.show_formulas() && self.book.style_at(self.sheet, at).checkbox;
        shows.then_some(ticked)
    }

    /// The cells of `range` to look at one by one; of a merged cell, only
    /// its first.
    fn cells_to_visit(&self, range: CellRange) -> Vec<CellRef> {
        let cells: Vec<CellRef> = if u64::from(range.rows()) * u64::from(range.cols()) <= MOST_CELLS
        {
            (range.start.row..=range.end.row)
                .flat_map(|row| {
                    (range.start.col..=range.end.col).map(move |col| CellRef::new(row, col))
                })
                .collect()
        } else {
            let mut cells = self.book.styled_cells(self.sheet);
            cells.retain(|at| range.contains(*at));
            cells
        };
        cells
            .into_iter()
            .filter(|at| {
                self.book
                    .merge_at(self.sheet, *at)
                    .is_none_or(|m| m.start == *at)
            })
            .collect()
    }

    /// The checkbox cells selected, in all areas.
    fn selected_checkboxes(&self) -> Vec<CellRef> {
        if !self.book.has_checkboxes(self.sheet) {
            return Vec::new();
        }
        let mut cells: Vec<CellRef> = self
            .areas()
            .into_iter()
            .flat_map(|area| self.cells_to_visit(area))
            .filter(|at| self.book.style_at(self.sheet, *at).checkbox)
            .collect();
        cells.sort_unstable_by_key(|at| (at.row, at.col));
        cells.dedup();
        cells
    }

    /// Insert > Checkbox: the selected cells show boxes for TRUE and
    /// FALSE, and the empty ones among them hold FALSE.
    pub fn insert_checkboxes(&mut self) {
        if self.editor.is_some() && !self.commit() {
            return;
        }
        if self.over_group(Self::insert_checkboxes) || self.over_areas(Self::insert_checkboxes) {
            return;
        }
        let (sheet, range) = (self.sheet, self.selection());
        let filled = if u64::from(range.rows()) * u64::from(range.cols()) <= MOST_CELLS {
            Some(range)
        } else {
            self.book
                .used_range(sheet)
                .and_then(|used| used.intersection(&range))
        };
        let edits = filled
            .map(|range| self.cells_to_visit(range))
            .unwrap_or_default()
            .into_iter()
            .filter(|at| self.value(*at).is_none() && self.input(*at).is_none())
            .map(|at| (sheet, at, FALSE.to_owned()))
            .collect();
        let layers = FormatLayers::capture(&self.book, sheet);
        self.book.set_style(sheet, range, with_checkbox(true));
        self.apply_with(edits, Some(layers));
    }

    /// Space on a checkbox cell: ticks every box selected, or unticks
    /// them when the active one is ticked. Formulas keep their values.
    /// Says whether the active cell shows a box; Space is typed if not.
    pub fn toggle_checkboxes(&mut self) -> bool {
        if self.editor.is_some() {
            return false;
        }
        let Some(ticked) = self.checkbox(self.active) else {
            return false;
        };
        if self.is_formula(self.active) {
            return true;
        }
        let on = !ticked.unwrap_or(false);
        // The sheets grouped with this one are ticked alike.
        if !self.over_group(|s| s.tick(s.selected_checkboxes(), on)) {
            self.tick(self.selected_checkboxes(), on);
        }
        true
    }

    /// A click on the box of one cell.
    pub fn click_checkbox(&mut self, at: CellRef) {
        if let Some(ticked) = self.checkbox(at) {
            let on = !ticked.unwrap_or(false);
            if !self.over_group(|s| s.tick(vec![at], on)) {
                self.tick(vec![at], on);
            }
        }
    }

    fn is_formula(&self, at: CellRef) -> bool {
        self.input(at).is_some_and(|input| input.starts_with('='))
    }

    /// Ticks or unticks those of `cells` that show a box and hold no
    /// formula.
    fn tick(&mut self, cells: Vec<CellRef>, on: bool) {
        let sheet = self.sheet;
        let edits: Vec<(SheetId, CellRef, String)> = cells
            .into_iter()
            .filter(|at| {
                self.checkbox(*at).is_some_and(|now| now != Some(on)) && !self.is_formula(*at)
            })
            .map(|at| (sheet, at, if on { TRUE } else { FALSE }.to_owned()))
            .collect();
        self.apply(edits);
    }

    /// What Delete does to the checkbox cells selected: `Some(true)` when
    /// one of them holds anything but FALSE, for they all become FALSE
    /// then, and `Some(false)` when they are to go. `None` if there are
    /// none.
    pub(super) fn delete_unticks(&self) -> Option<bool> {
        let cells = self.selected_checkboxes();
        (!cells.is_empty()).then(|| {
            cells.iter().any(|at| {
                self.is_formula(*at)
                    || !matches!(self.value(*at), None | Some(CellValue::Bool(false)))
            })
        })
    }

    /// What a cell cleared by Delete holds then.
    pub(super) fn deleted_input(&self, at: CellRef, unticks: Option<bool>) -> String {
        if unticks == Some(true) && self.book.style_at(self.sheet, at).checkbox {
            FALSE.to_owned()
        } else {
            String::new()
        }
    }
}

/// The change that makes cells checkboxes, or plain again.
pub(super) fn with_checkbox(on: bool) -> StylePatch {
    StylePatch {
        checkbox: Some(on),
        ..StylePatch::default()
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::Book;

    use super::*;

    fn at(cell: &str) -> CellRef {
        cell.parse().unwrap()
    }

    fn state(cells: &[(&str, &str)]) -> GridState {
        let mut s = GridState::new(Book::new());
        for (cell, input) in cells {
            s.set_cell(at(cell), input).unwrap();
        }
        s
    }

    fn select(s: &mut GridState, from: &str, to: &str) {
        s.select(at(from), false);
        s.select(at(to), true);
    }

    /// What the cells hold: `-` for nothing, with a `*` for a checkbox.
    fn row(s: &GridState, cells: &str) -> String {
        let cells: Vec<String> = cells
            .split(' ')
            .map(|cell| {
                let input = s.input(at(cell)).map_or("-".to_owned(), |i| i.into_owned());
                let checkbox = s.book.style_at(s.sheet(), at(cell)).checkbox;
                format!("{input}{}", if checkbox { "*" } else { "" })
            })
            .collect();
        cells.join(" ")
    }

    #[test]
    fn insert_checkbox_fills_the_empty_cells_with_false() {
        let mut s = state(&[("B1", "TRUE"), ("C1", "word"), ("D1", "=1=1")]);
        select(&mut s, "A1", "D1");
        s.insert_checkboxes();
        assert_eq!(row(&s, "A1 B1 C1 D1"), "FALSE* TRUE* word* =1=1*");
        assert_eq!(s.checkbox(at("A1")), Some(Some(false)));
        assert_eq!(s.checkbox(at("C1")), None);
        assert_eq!(s.checkbox(at("D1")), Some(Some(true)));
        s.undo();
        assert_eq!(row(&s, "A1 B1 C1 D1"), "- TRUE word =1=1");
        s.redo();
        assert_eq!(row(&s, "A1 B1"), "FALSE* TRUE*");
    }

    #[test]
    fn space_sets_all_boxes_by_the_active_one() {
        let mut s = state(&[("A3", "TRUE"), ("B3", "FALSE"), ("D3", "=1=1")]);
        select(&mut s, "A3", "D3");
        s.insert_checkboxes();
        s.set_cell(at("E3"), "TRUE").unwrap();
        select(&mut s, "A3", "E3");
        assert!(s.toggle_checkboxes());
        assert_eq!(row(&s, "A3 B3 C3 D3 E3"), "FALSE* FALSE* FALSE* =1=1* TRUE");
        assert!(s.toggle_checkboxes());
        assert_eq!(row(&s, "A3 B3 C3 D3 E3"), "TRUE* TRUE* TRUE* =1=1* TRUE");
        s.undo();
        assert_eq!(row(&s, "A3 B3 C3"), "FALSE* FALSE* FALSE*");
        // On a formula it does nothing, and in a plain cell it is typed.
        select(&mut s, "D3", "D3");
        assert!(s.toggle_checkboxes());
        assert_eq!(row(&s, "D3"), "=1=1*");
        select(&mut s, "E3", "E3");
        assert!(!s.toggle_checkboxes());
    }

    #[test]
    fn delete_unticks_the_boxes_and_then_takes_them_away() {
        let mut s = state(&[("A1", "TRUE"), ("B1", "word"), ("C1", "=1=1")]);
        select(&mut s, "A1", "D1");
        s.insert_checkboxes();
        s.set_cell(at("D1"), "").unwrap();
        s.set_cell(at("E1"), "7").unwrap();
        select(&mut s, "A1", "E1");
        s.delete();
        assert_eq!(row(&s, "A1 B1 C1 D1 E1"), "FALSE* FALSE* FALSE* -* -");
        assert_eq!(s.checkbox(at("D1")), Some(None));
        s.delete();
        assert_eq!(row(&s, "A1 B1 C1 D1 E1"), "- - - - -");
        s.undo();
        assert_eq!(row(&s, "A1 B1 C1 D1 E1"), "FALSE* FALSE* FALSE* -* -");
        s.undo();
        assert_eq!(row(&s, "A1 B1 C1 D1 E1"), "TRUE* word* =1=1* -* 7");
        // Clear Contents leaves the boxes, empty.
        s.clear_contents();
        assert_eq!(row(&s, "A1 B1 C1 D1 E1"), "-* -* -* -* -");
        // An empty box is ticked by a click.
        s.click_checkbox(at("A1"));
        assert_eq!(row(&s, "A1"), "TRUE*");
    }

    #[test]
    fn a_whole_column_is_filled_as_far_as_the_sheet_is_used() {
        let mut s = state(&[("A1", "x"), ("B3", "x")]);
        s.select_columns(1, false);
        s.insert_checkboxes();
        assert_eq!(row(&s, "B1 B2 B3 B4"), "FALSE* FALSE* x* -*");
    }

    #[test]
    fn grouped_sheets_take_the_boxes_and_their_ticks_alike() {
        let mut s = state(&[]);
        let first = s.sheet();
        s.add_sheet();
        let second = s.sheet();
        s.group_all_sheets();
        let shown = |s: &GridState, sheet: SheetId| {
            let style = s.book.style_at(sheet, at("A1"));
            (style.checkbox, s.book.get(sheet, at("A1")).cloned())
        };
        s.insert_checkboxes();
        assert!(s.toggle_checkboxes());
        for sheet in [first, second] {
            assert_eq!(shown(&s, sheet), (true, Some(CellValue::Bool(true))));
        }
        s.delete();
        s.delete();
        for sheet in [first, second] {
            assert_eq!(shown(&s, sheet), (false, None));
        }
        s.undo();
        for sheet in [first, second] {
            assert_eq!(shown(&s, sheet), (true, Some(CellValue::Bool(false))));
        }
    }
}
