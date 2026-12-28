//! What commands leave alone while a sheet is filtered: Excel clears,
//! formats, fills and deletes only the rows of a selection that show, so
//! that a filtered list can be emptied or deleted without the rest of it.
//! Any row hidden counts, by the filter or by hand, in the list or beside
//! it; without a filter rows hidden by hand are taken along
//! (`tools/oracle/windows/filtered-edits.ps1`).

use zcel_core::{Axis, CellRange, CellRef, SheetId};

use super::GridState;

/// What Excel says when cells would move past filtered rows.
pub const FILTERED_CELLS: &str = "Can\u{2019}t move cells in a filtered range or table.";

impl GridState {
    /// Whether a filter of `sheet`, one of its tables' or an advanced
    /// filter hides rows by what is in them.
    fn is_filtered(&self, sheet: SheetId) -> bool {
        (self.book.filters_on(sheet).iter()).any(|(_, f)| !f.columns.is_empty())
            || self.book.advanced_filter(sheet).is_some_and(|f| f.active)
    }

    /// The parts of the areas selected that show, on a filtered sheet with
    /// rows hidden among them. `None` when the command takes the areas as
    /// they are: also when none of their rows shows, and for each area of
    /// a command that is running over several.
    pub(super) fn shown_areas(&self) -> Option<Vec<CellRange>> {
        if self.areas.spreading() || !self.is_filtered(self.sheet) {
            return None;
        }
        let areas = self.areas();
        let hides = |a: &CellRange| {
            let rows = a.start.row..a.end.row + 1;
            self.book.hidden_lines_in(self.sheet, Axis::Rows, rows) > 0
        };
        if !areas.iter().any(hides) {
            return None;
        }
        let runs: Vec<(u32, u32)> = self.book.hidden_runs(self.sheet, Axis::Rows).collect();
        let mut shown = Vec::new();
        for area in areas {
            let mut part = |first: u32, last: u32| {
                shown.push(CellRange::new(
                    CellRef::new(first, area.start.col),
                    CellRef::new(last, area.end.col),
                ));
            };
            let mut next = area.start.row;
            let from = runs.partition_point(|run| run.1 < area.start.row);
            for (first, last) in &runs[from..] {
                if *first > area.end.row {
                    break;
                }
                if *first > next {
                    part(next, first - 1);
                }
                next = last + 1;
            }
            if next <= area.end.row {
                part(next, area.end.row);
            }
        }
        (!shown.is_empty()).then_some(shown)
    }

    /// The areas a command takes: those selected, or on a filtered sheet
    /// what shows of them.
    pub(super) fn areas_taken(&self) -> Vec<CellRange> {
        self.shown_areas().unwrap_or_else(|| self.areas())
    }

    /// [`GridState::over_areas`] for what shows of the selection on a
    /// filtered sheet. Returns `false`, having done nothing, when the
    /// command takes the selection as it is.
    pub(super) fn over_shown(&mut self, mut command: impl FnMut(&mut Self)) -> bool {
        let Some(shown) = self.shown_areas() else {
            return false;
        };
        self.over_these(shown, |s| {
            command(s);
            true
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::FontToggle;
    use zcel_core::{Book, ColumnFilter, FilterScope};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(s: &str) -> CellRange {
        let (start, end) = s.split_once(':').unwrap();
        CellRange::new(at(start), at(end))
    }

    fn typed(s: &GridState, at: CellRef) -> String {
        s.input(at).unwrap_or_default().into_owned()
    }

    /// The list of `filtered-edits.ps1`, a, b, a, b, a, c with 1 to 6.
    fn list() -> GridState {
        let mut s = GridState::new(Book::new());
        s.set_viewport(20. * crate::state::DEFAULT_ROW_H, 500.);
        for (i, row) in ["k|v", "a|1", "b|2", "a|3", "b|4", "a|5", "c|6"]
            .iter()
            .enumerate()
        {
            for (col, text) in row.split('|').enumerate() {
                s.set_cell(CellRef::new(i as u32, col as u32), text)
                    .unwrap();
            }
        }
        s
    }

    /// The list with the rows of `a` left showing.
    fn filtered() -> GridState {
        let mut s = list();
        s.select(at("A1"), false);
        s.toggle_filter().unwrap();
        s.set_column_filter(0, Some(only_a()));
        s
    }

    fn only_a() -> ColumnFilter {
        ColumnFilter {
            values: ["a".to_owned()].into(),
            ..Default::default()
        }
    }

    /// What columns A to C hold, rows between bars.
    fn cells(s: &GridState) -> String {
        let row = |r: u32| {
            (0..3)
                .map(|c| typed(s, CellRef::new(r, c)))
                .collect::<Vec<_>>()
                .join(",")
        };
        let rows: Vec<String> = (1..8).map(row).collect();
        rows.join("|")
            .trim_end_matches(['|', ','])
            .replace(",|", "|")
    }

    fn selecting(s: &mut GridState, area: &str) {
        let area = range(area);
        s.select_areas(vec![area], area.start);
    }

    #[test]
    fn deleting_the_rows_of_a_filtered_list_leaves_the_hidden_ones() {
        let mut s = filtered();
        let before = cells(&s);
        s.select(at("A2"), false);
        s.select(at("A6"), true);
        s.select_whole(Axis::Rows);
        let undo = s.undo_len();
        s.delete_lines(Axis::Rows).unwrap();
        assert_eq!(cells(&s), "b,2|b,4|c,6");
        assert_eq!(s.undo_len(), undo + 1);
        s.undo();
        assert_eq!(cells(&s), before);
        s.redo();
        assert_eq!(cells(&s), "b,2|b,4|c,6");
    }

    #[test]
    fn delete_clears_and_ctrl_enter_fills_what_shows() {
        let mut s = filtered();
        selecting(&mut s, "B2:B6");
        s.delete();
        assert_eq!(cells(&s), "a,|b,2|a,|b,4|a,|c,6");
        s.undo();
        s.clear_all();
        assert_eq!(cells(&s), "a,|b,2|a,|b,4|a,|c,6");
        s.undo();
        // Whole columns too, the heading among them.
        selecting(&mut s, "B1:B1048576");
        s.delete();
        assert_eq!(cells(&s), "a,|b,2|a,|b,4|a,|c,6");
        assert_eq!(typed(&s, at("B1")), "");
        s.undo();
        selecting(&mut s, "C2:C6");
        s.type_text("=B2*2");
        s.confirm_all();
        assert_eq!(cells(&s), "a,1,=B2*2|b,2|a,3,=B4*2|b,4|a,5,=B6*2|c,6");
        s.undo();
        assert_eq!(cells(&s), "a,1|b,2|a,3|b,4|a,5|c,6");
    }

    #[test]
    fn fill_down_goes_past_hidden_rows() {
        let mut s = filtered();
        s.set_cell(at("C2"), "=B2*2").unwrap();
        selecting(&mut s, "C2:C6");
        s.fill_down();
        assert_eq!(cells(&s), "a,1,=B2*2|b,2|a,3,=B4*2|b,4|a,5,=B6*2|c,6");
    }

    #[test]
    fn formats_go_on_what_shows() {
        let mut s = filtered();
        selecting(&mut s, "B2:B7");
        s.toggle_font(FontToggle::Bold);
        let bold: Vec<bool> = (1..7)
            .map(|r| s.style_at(CellRef::new(r, 1)).bold)
            .collect();
        assert_eq!(bold, [true, false, true, false, true, false]);
        s.undo();
        assert!(!s.style_at(at("B2")).bold);
    }

    #[test]
    fn rows_hidden_by_hand_count_only_on_a_filtered_sheet() {
        let mut s = list();
        s.book.set_line_hidden(s.sheet, Axis::Rows, 2, true);
        selecting(&mut s, "B2:B6");
        s.delete();
        assert_eq!(cells(&s), "a,|b,|a,|b,|a,|c,6");
        // Below the list and hidden by hand, but the sheet is filtered.
        let mut s = filtered();
        for row in ["B10", "B11", "B12"] {
            s.set_cell(at(row), "x").unwrap();
        }
        s.book.set_line_hidden(s.sheet, Axis::Rows, 10, true);
        selecting(&mut s, "B10:B12");
        s.delete();
        let left: Vec<String> = ["B10", "B11", "B12"].map(|c| typed(&s, at(c))).into();
        assert_eq!(left, ["", "x", ""]);
    }

    #[test]
    fn a_selection_with_nothing_showing_is_taken_whole() {
        let mut s = filtered();
        selecting(&mut s, "B3:B3");
        s.delete();
        assert_eq!(cells(&s), "a,1|b,|a,3|b,4|a,5|c,6");
    }

    #[test]
    fn a_tables_filter_keeps_its_hidden_rows_and_cells_do_not_move() {
        let mut s = list();
        s.insert_table(range("A1:B7"), true).unwrap();
        let scope = FilterScope::Table("Table1".to_owned());
        s.set_column_filter_in(&scope, 0, Some(only_a()));
        selecting(&mut s, "A2:B6");
        assert_eq!(s.shift_cells(false, Axis::Rows), Err(FILTERED_CELLS));
        assert_eq!(cells(&s), "a,1|b,2|a,3|b,4|a,5|c,6");
        s.select_whole(Axis::Rows);
        s.delete_lines(Axis::Rows).unwrap();
        assert_eq!(cells(&s), "b,2|b,4|c,6");
    }
}
