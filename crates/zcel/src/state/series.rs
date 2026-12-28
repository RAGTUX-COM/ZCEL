//! Fill > Series: the choices of the Series dialog written over the
//! selection ([`zcel_core::series`]), each row or column a series of its
//! own, as one undoable step. The AutoFill type is the fill handle's
//! fill, from the cells the selection starts with into the rest of it.

use zcel_core::fill::number_input;
use zcel_core::series::{SeriesChoices, SeriesKind, SeriesOpening, series_opening, series_values};
use zcel_core::{CellRange, CellRef, CellValue, MAX_COLS, MAX_ROWS, MergeError};

use super::GridState;
use super::fill::{Fill, FillHow};

/// What the Series dialog asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SeriesRequest {
    /// Series in Rows, rather than Columns.
    pub rows: bool,
    /// The type, or `None` for AutoFill.
    pub kind: Option<SeriesKind>,
    pub step: f64,
    pub stop: Option<f64>,
    pub trend: bool,
}

impl GridState {
    /// How the Series dialog opens for the selection.
    pub fn series_opening(&self) -> SeriesOpening {
        series_opening(&self.book, self.sheet, self.selection())
    }

    /// Fill > Series over the selection.
    pub fn fill_series(&mut self, request: SeriesRequest) {
        if !self.commit() {
            return;
        }
        let sel = self.selection();
        let vertical = !request.rows;
        let undo_len = self.undo.len();
        match request.kind {
            None => self.auto_fill_selection(sel, vertical),
            Some(kind) => {
                let choices = SeriesChoices {
                    kind,
                    step: request.step,
                    stop: request.stop,
                    trend: request.trend,
                };
                let lanes = if vertical {
                    sel.start.col..=sel.end.col
                } else {
                    sel.start.row..=sel.end.row
                };
                let refusals = self.refusal_count();
                for lane in lanes {
                    self.fill_series_lane(sel, vertical, lane, &choices);
                    if self.refusal_count() != refusals {
                        break;
                    }
                }
            }
        }
        self.merge_changes_since(undo_len);
    }

    /// [`GridState::fill_series`], saying why when merged cells keep it
    /// from filling.
    pub fn try_fill_series(&mut self, request: SeriesRequest) -> Result<(), MergeError> {
        if let Some(result) = self.repeated(move |s| s.try_fill_series(request)) {
            return result;
        }
        if let Some(result) = self.try_areas(|s| s.try_fill_series(request)) {
            return result;
        }
        self.check_fill(self.selection())?;
        self.fill_series(request);
        Ok(())
    }

    /// [`GridState::fill_up`], saying why when merged cells keep it from
    /// filling.
    pub fn try_fill_up(&mut self) -> Result<(), MergeError> {
        if let Some(result) = self.repeated(Self::try_fill_up) {
            return result;
        }
        if self.spreads() {
            return self.try_fill_areas(Self::fill_up);
        }
        let s = self.selection();
        let below = CellRef::new((s.end.row + 1).min(MAX_ROWS - 1), s.end.col);
        self.check_fill(CellRange::new(s.start, below))?;
        self.fill_up();
        Ok(())
    }

    /// [`GridState::fill_left`], saying why when merged cells keep it
    /// from filling.
    pub fn try_fill_left(&mut self) -> Result<(), MergeError> {
        if let Some(result) = self.repeated(Self::try_fill_left) {
            return result;
        }
        if self.spreads() {
            return self.try_fill_areas(Self::fill_left);
        }
        let s = self.selection();
        let right = CellRef::new(s.end.row, (s.end.col + 1).min(MAX_COLS - 1));
        self.check_fill(CellRange::new(s.start, right))?;
        self.fill_left();
        Ok(())
    }

    /// How many rows and columns the cells `text` names are, or `None`
    /// when it names no cells: Custom Lists > Import asks which of them
    /// are the lists when they are several of both.
    pub fn named_size(&self, text: &str) -> Option<(u32, u32)> {
        let (_, range) = self.reference_target(text.trim()).1?;
        Some((range.rows(), range.cols()))
    }

    /// The lists in the cells `text` names, a list to each column, or
    /// with `by_row` to each row, and whether a cell was passed over:
    /// as Excel's Import takes them, only text that was typed counts, not
    /// numbers and not what formulas give.
    pub fn lists_in_cells(&self, text: &str, by_row: bool) -> Option<(Vec<Vec<String>>, bool)> {
        let (sheet, range) = self.reference_target(text.trim()).1?;
        let (mut lists, mut ignored) = (Vec::new(), false);
        let Some(range) = self
            .book
            .used_range(sheet)
            .and_then(|used| used.intersection(&range))
        else {
            return Some((lists, ignored));
        };
        let mut take = |list: &mut Vec<String>, at: CellRef| match self.book.get(sheet, at) {
            None => {}
            Some(CellValue::Text(t)) if !self.book.is_formula(sheet, at) => {
                list.push(t.trim().to_owned());
            }
            Some(_) => ignored = true,
        };
        if by_row {
            for row in range.start.row..=range.end.row {
                let mut list = Vec::new();
                for col in range.start.col..=range.end.col {
                    take(&mut list, CellRef::new(row, col));
                }
                lists.push(list);
            }
        } else {
            for col in range.start.col..=range.end.col {
                let mut list = Vec::new();
                for row in range.start.row..=range.end.row {
                    take(&mut list, CellRef::new(row, col));
                }
                lists.push(list);
            }
        }
        for list in &mut lists {
            list.retain(|e| !e.is_empty());
        }
        lists.retain(|list| !list.is_empty());
        Some((lists, ignored))
    }

    /// The fill handle's fill inside the selection: the lines it starts
    /// with, as far as they hold anything, continued over the rest.
    fn auto_fill_selection(&mut self, sel: CellRange, vertical: bool) {
        let (first, last) = if vertical {
            (sel.start.row, sel.end.row)
        } else {
            (sel.start.col, sel.end.col)
        };
        let line = |at: u32| {
            if vertical {
                CellRange::new(
                    CellRef::new(at, sel.start.col),
                    CellRef::new(at, sel.end.col),
                )
            } else {
                CellRange::new(
                    CellRef::new(sel.start.row, at),
                    CellRef::new(sel.end.row, at),
                )
            }
        };
        let used = self.book.used_range(self.sheet);
        let holds = |at: u32| {
            used.and_then(|u| u.intersection(&line(at)))
                .is_some_and(|r| !self.book.inputs_in(self.sheet, r).is_empty())
        };
        let mut lead = first;
        while lead <= last && holds(lead) {
            lead += 1;
        }
        if lead == first || lead > last {
            return;
        }
        let source = CellRange::new(line(first).start, line(lead - 1).end);
        let dest = CellRange::new(line(lead).start, line(last).end);
        self.fill_with(
            Fill {
                source,
                dest,
                vertical,
                how: FillHow::AUTO,
            },
            None,
        );
    }

    fn fill_series_lane(
        &mut self,
        sel: CellRange,
        vertical: bool,
        lane: u32,
        choices: &SeriesChoices,
    ) {
        let sheet = self.sheet;
        let cell = |i: u32| {
            if vertical {
                CellRef::new(sel.start.row + i, lane)
            } else {
                CellRef::new(lane, sel.start.col + i)
            }
        };
        let (len, room) = if vertical {
            (sel.rows(), MAX_ROWS - sel.start.row)
        } else {
            (sel.cols(), MAX_COLS - sel.start.col)
        };
        // Past the last cell in use nothing is a number.
        let known = self.book.used_range(sheet).map_or(0, |u| {
            let end = if vertical { u.end.row } else { u.end.col };
            let start = if vertical {
                sel.start.row
            } else {
                sel.start.col
            };
            (end + 1).saturating_sub(start)
        });
        let now: Vec<Option<f64>> = (0..len)
            .map(|i| {
                if i >= known {
                    return None;
                }
                match self.book.get(sheet, cell(i)) {
                    Some(CellValue::Number(n)) => Some(*n),
                    _ => None,
                }
            })
            .collect();
        let system = self.book.date_system();
        let Some(values) = series_values(&now, choices, room as usize, system) else {
            return;
        };
        if choices.trend && !matches!(choices.kind, SeriesKind::Date(_)) {
            // The fitted values replace the series, its first cell too.
            let edits = values
                .iter()
                .enumerate()
                .map(|(i, v)| (sheet, cell(i as u32), number_input(*v)))
                .collect();
            self.apply(edits);
            return;
        }
        if values.len() < 2 {
            return;
        }
        let dest = CellRange::new(cell(1), cell(values.len() as u32 - 1));
        self.fill_with(
            Fill {
                source: CellRange::single(cell(0)),
                dest,
                vertical,
                how: FillHow::AUTO,
            },
            Some(&values),
        );
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::Book;
    use zcel_core::series::DateUnit;

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn state(cells: &[(&str, &str)], selection: &str) -> GridState {
        let mut s = GridState::new(Book::new());
        for (cell, input) in cells {
            s.set_cell(at(cell), input).unwrap();
        }
        let (a, b) = selection.split_once(':').unwrap_or((selection, selection));
        s.select(at(a), false);
        s.select(at(b), true);
        s
    }

    fn request(kind: SeriesKind, step: f64) -> SeriesRequest {
        SeriesRequest {
            rows: false,
            kind: Some(kind),
            step,
            stop: None,
            trend: false,
        }
    }

    fn column(s: &GridState, cells: &[&str]) -> Vec<String> {
        cells
            .iter()
            .map(|c| s.input(at(c)).unwrap_or_default().into_owned())
            .collect()
    }

    #[test]
    fn a_linear_series_fills_each_column_and_undoes_at_once() {
        let mut s = state(&[("A1", "1"), ("B1", "10"), ("B3", "old")], "A1:B4");
        s.fill_series(request(SeriesKind::Linear, 2.));
        assert_eq!(column(&s, &["A2", "A3", "A4"]), ["3", "5", "7"]);
        assert_eq!(column(&s, &["B2", "B3", "B4"]), ["12", "14", "16"]);
        s.undo();
        assert_eq!(column(&s, &["A2", "B2", "B3"]), ["", "", "old"]);
    }

    #[test]
    fn a_stop_value_ends_the_series_and_grows_a_single_cell() {
        let mut s = state(&[("A1", "1"), ("A9", "kept")], "A1:A10");
        s.fill_series(SeriesRequest {
            stop: Some(8.),
            ..request(SeriesKind::Linear, 2.)
        });
        assert_eq!(column(&s, &["A4", "A5", "A9"]), ["7", "", "kept"]);
        let mut s = state(&[("B2", "3")], "B2");
        s.fill_series(SeriesRequest {
            rows: true,
            stop: Some(48.),
            ..request(SeriesKind::Growth, 2.)
        });
        assert_eq!(column(&s, &["C2", "F2", "G2"]), ["6", "48", ""]);
    }

    #[test]
    fn dates_step_by_month_and_keep_their_look() {
        let mut s = state(&[("A1", "2024-01-31")], "A1:A3");
        let opening = s.series_opening();
        assert_eq!(opening.kind, SeriesKind::Date(DateUnit::Day));
        assert!(!opening.rows);
        s.fill_series(request(SeriesKind::Date(DateUnit::Month), 1.));
        assert_eq!(column(&s, &["A2", "A3"]), ["2/29/2024", "3/31/2024"]);
    }

    #[test]
    fn a_trend_replaces_the_cells_with_the_fitted_line() {
        let mut s = state(&[("A1", "1"), ("A3", "7"), ("A2", "x")], "A1:A5");
        s.fill_series(SeriesRequest {
            trend: true,
            ..request(SeriesKind::Linear, 1.)
        });
        assert_eq!(
            column(&s, &["A1", "A2", "A4", "A5"]),
            ["1", "4", "10", "13"]
        );
    }

    #[test]
    fn autofill_continues_the_cells_the_selection_starts_with() {
        let mut s = state(&[("A1", "1"), ("A2", "3")], "A1:A5");
        s.fill_series(SeriesRequest {
            kind: None,
            ..request(SeriesKind::Linear, 1.)
        });
        assert_eq!(column(&s, &["A3", "A4", "A5"]), ["5", "7", "9"]);
    }

    #[test]
    fn the_dialog_opens_with_the_selections_step() {
        let s = state(&[("A1", "1"), ("B1", "4")], "A1:E1");
        let opening = s.series_opening();
        assert!(opening.rows);
        assert_eq!((opening.kind, opening.step), (SeriesKind::Linear, 3.));
        let s = state(&[("A1", "2024-01-31"), ("A2", "2024-03-31")], "A1:A6");
        let opening = s.series_opening();
        assert_eq!(
            (opening.kind, opening.step),
            (SeriesKind::Date(DateUnit::Month), 2.)
        );
    }

    #[test]
    fn lists_are_read_from_typed_text_by_column_or_row() {
        // Excel 365, Custom Lists > Import of A1:B4 (by columns).
        let cells = [
            ("A1", "p"),
            ("B1", "q"),
            ("A2", "r"),
            ("A3", "5"),
            ("A4", "=A1&1"),
            ("B3", "s"),
        ];
        let s = state(&cells, "A1");
        assert_eq!(s.named_size("A1:B4"), Some((4, 2)));
        assert_eq!(s.named_size("$A$1:$A$4"), Some((4, 1)));
        assert_eq!(s.named_size("nowhere"), None);
        let list = |entries: &[&str]| entries.iter().map(|e| (*e).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            s.lists_in_cells("A1:B4", false),
            Some((vec![list(&["p", "r"]), list(&["q", "s"])], true))
        );
        assert_eq!(
            s.lists_in_cells("A1:B2", true),
            Some((vec![list(&["p", "q"]), list(&["r"])], false))
        );
    }

    #[test]
    fn fill_up_and_left_copy_the_last_line() {
        let mut s = state(&[("A3", "=B3*2"), ("C1", "x")], "A1:A3");
        s.fill_up();
        assert_eq!(column(&s, &["A1", "A2"]), ["=B1*2", "=B2*2"]);
        s.select(at("A1"), false);
        s.select(at("C1"), true);
        s.fill_left();
        assert_eq!(column(&s, &["A1", "B1"]), ["x", "x"]);
        // One row alone takes the row below.
        let mut s = state(&[("A2", "below")], "A1");
        s.fill_up();
        assert_eq!(column(&s, &["A1"]), ["below"]);
    }
}
