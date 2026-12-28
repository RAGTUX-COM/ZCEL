//! Columns widening for what is entered in them, by the rules read off
//! Excel 365 (typed into it, 2026-12-14): a number or date that does not
//! fit widens its column, and text, TRUE and errors do not. A General
//! number does so only when it would not fit with fewer decimals either.
//! A width set by hand stays; one that was fitted, or the default, gives
//! way, and only ever grows. Cells that are merged, shrink to fit or are
//! turned widen nothing. It happens on protected sheets too, and when a
//! cell is entered again unchanged; undoing the entry takes it back.

use std::collections::BTreeMap;

use zcel_core::{
    CellRef, CellStyle, CellValue, ColWidth, DateSystem, NumberFormat, Rotation, SheetId,
};

use super::{CELL_CHROME, Change, GridState, SizeStep};

/// The most cells of one entry (Ctrl+Enter over a selection) that are
/// measured.
const MAX_MEASURED: usize = 10_000;

/// A cell entered, its column still to be looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Entered {
    sheet: SheetId,
    at: CellRef,
    /// The undo step that made the entry, by its place; none when it left
    /// the cell as it was.
    step: Option<usize>,
}

impl GridState {
    /// Has the column of a cell just entered looked at.
    pub(super) fn entered(&mut self, at: CellRef, changed: bool) {
        self.entered.push(Entered {
            sheet: self.sheet,
            at,
            step: changed.then(|| self.undo.len().saturating_sub(1)),
        });
    }

    /// [`GridState::entered`] for the cells one entry went into.
    pub(super) fn all_entered(&mut self, cells: &[CellRef]) {
        for at in cells.iter().take(MAX_MEASURED) {
            self.entered(*at, true);
        }
    }

    /// Widens the columns of the cells entered on this sheet since the
    /// last call that are too narrow for them. `measure` gives the width
    /// in pixels a number needs in a format and style when the room it
    /// has will not do. Returns whether any column was widened.
    pub fn widen_for_entries(
        &mut self,
        mut measure: impl FnMut(f64, Option<&NumberFormat>, DateSystem, &CellStyle, f32) -> Option<f32>,
    ) -> bool {
        if self.entered.is_empty() || self.show_formulas() {
            return false;
        }
        let sheet = self.sheet;
        // Those on other sheets wait until they are shown.
        let (here, rest): (Vec<Entered>, Vec<Entered>) = std::mem::take(&mut self.entered)
            .into_iter()
            .partition(|e| e.sheet == sheet);
        self.entered = rest;
        let system = self.book.date_system();
        let mut widened = false;
        let diagrams = self.diagram_sizes(sheet);
        // The columns each step widened, as they were.
        let mut steps: BTreeMap<Option<usize>, Vec<(u32, Option<ColWidth>)>> = BTreeMap::new();
        for Entered { at, step, .. } in here {
            let Some(CellValue::Number(n)) = self.book.get(sheet, at) else {
                continue;
            };
            let before = self.col_width_setting(at.col);
            let format = self.format_at(at);
            let style = self.style_at(at);
            if before.is_some_and(|w| w.custom && !w.fitted)
                || format.is_some_and(NumberFormat::is_text)
                || style.shrink
                || style.rotation != Rotation::None
                || self.merge_at(at).is_some()
            {
                continue;
            }
            let room = self.col_width(at.col) - CELL_CHROME;
            let Some(needed) = measure(*n, format, system, &style, room) else {
                continue;
            };
            let chars = self.pixels_to_chars(needed.ceil() + CELL_CHROME + 1.);
            self.book
                .put_col_width(sheet, at.col, Some(ColWidth::fitted(chars)));
            widened = true;
            let cols = steps.entry(step).or_default();
            if !cols.iter().any(|(col, _)| *col == at.col) {
                cols.push((at.col, before));
            }
        }
        if !widened {
            return false;
        }
        self.resizes += 1;
        self.revision += 1;
        let is_last = steps.keys().flatten().last() == self.undo.len().checked_sub(1).as_ref();
        for (step, before) in steps {
            let size = SizeStep::Cols(before);
            match step {
                Some(step) => {
                    if let Some(change) = self.undo.get_mut(step) {
                        change.size = Some(match change.size.take() {
                            Some(other) => SizeStep::Steps(vec![other, size]),
                            None => size,
                        });
                    }
                }
                // Entered again unchanged: a step of its own, which a
                // protected sheet would refuse.
                None if self.book.active_protection(sheet).is_none() => {
                    self.push_change(Change {
                        size: Some(size),
                        ..Change::at(self.view())
                    });
                }
                None => {}
            }
        }
        // The diagrams over them are laid out anew with the entry, which is
        // the last step but for one taken in the very same moment.
        if is_last {
            self.note_diagrams(sheet, diagrams);
            self.lay_out_after_steps();
        }
        self.origin = self.clamp_origin(self.origin);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{Book, CellRange, SheetProtection, StylePatch};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// Ten pixels a character.
    fn measure(
        n: f64,
        format: Option<&NumberFormat>,
        system: DateSystem,
        _: &CellStyle,
        room: f32,
    ) -> Option<f32> {
        let text = format.map_or_else(|| zcel_core::format_general(n), |f| f.format_in(n, system));
        Some(text.len() as f32 * 10.).filter(|w| *w > room)
    }

    /// Types `text` in `cell`; the column's width if that widened it.
    fn enter(s: &mut GridState, cell: &str, text: &str) -> Option<f32> {
        s.select(at(cell), false);
        s.begin_edit();
        s.type_text(text);
        assert!(s.commit(), "{text}");
        s.widen_for_entries(measure)
            .then(|| s.col_width(at(cell).col))
    }

    #[test]
    fn a_number_that_does_not_fit_widens_its_column_once_and_undo_takes_it_back() {
        let mut s = GridState::new(Book::new());
        let default = s.default_col_width();
        assert_eq!(
            enter(&mut s, "A1", "a text much longer than the column"),
            None
        );
        assert!(enter(&mut s, "A2", "12/14/2026 13:45").is_some());
        let wide = s.col_width(0);
        assert!((wide - (160. + CELL_CHROME + 1.)).abs() <= 1., "{wide}");
        assert!(s.col_width_setting(0).unwrap().fitted);
        assert_eq!(enter(&mut s, "A3", "12/14/2026"), None, "never narrower");
        assert!(enter(&mut s, "A4", "1,234,567,890,123,456").is_some());
        s.undo();
        assert_eq!(s.col_width(0), wide);
        s.undo();
        s.undo();
        assert_eq!(s.col_width(0), default);
        assert_eq!(s.col_width_setting(0), None);
        s.redo();
        assert_eq!(s.col_width(0), wide);
    }

    #[test]
    fn a_width_set_by_hand_stays_and_a_fitted_one_gives_way() {
        let mut s = GridState::new(Book::new());
        s.set_col_width(0, 60.);
        assert_eq!(enter(&mut s, "A1", "12/14/2026 13:45"), None);
        s.fit_col_width(1, 60.);
        assert!(enter(&mut s, "B1", "12/14/2026 13:45").is_some());
        // Set by hand to the default is no width of its own, as in Excel.
        let default = s.default_col_width();
        s.set_col_width(2, 60.);
        s.set_col_width(2, default);
        assert!(enter(&mut s, "C1", "12/14/2026 13:45").is_some());
    }

    #[test]
    fn cells_drawn_their_own_way_widen_nothing() {
        let mut s = GridState::new(Book::new());
        let sheet = s.sheet();
        let looks = [
            StylePatch {
                shrink: Some(true),
                ..StylePatch::default()
            },
            StylePatch {
                rotation: Some(Rotation::Degrees(45)),
                ..StylePatch::default()
            },
        ];
        for (col, look) in looks.into_iter().enumerate() {
            let cell = CellRef::new(0, col as u32);
            s.book.set_style(sheet, CellRange::single(cell), look);
            assert_eq!(enter(&mut s, &cell.to_string(), "12/14/2026 13:45"), None);
        }
        s.book
            .merge(sheet, CellRange::new(at("D1"), at("E1")))
            .unwrap();
        assert_eq!(enter(&mut s, "D1", "12/14/2026 13:45"), None);
        s.book
            .set_format(sheet, CellRange::single(at("F1")), NumberFormat::new("@"));
        assert_eq!(enter(&mut s, "F1", "1234567890123456"), None);
    }

    #[test]
    fn entering_again_and_protected_sheets_widen_too() {
        let mut s = GridState::new(Book::new());
        let sheet = s.sheet();
        let long = "12/14/2026 13:45";
        s.book.set_input(sheet, at("A1"), long).unwrap();
        s.select(at("A1"), false);
        s.begin_edit();
        assert!(s.commit());
        assert!(s.widen_for_entries(measure));
        s.undo();
        assert_eq!(s.col_width_setting(0), None);
        assert!(s.value(at("A1")).is_some(), "only the width is undone");

        let open = StylePatch {
            unlocked: Some(true),
            ..StylePatch::default()
        };
        s.book.set_style(sheet, CellRange::single(at("B1")), open);
        s.book
            .set_sheet_protection(sheet, Some(SheetProtection::default()));
        assert!(enter(&mut s, "B1", long).is_some());
    }

    /// A diagram over the column is laid out in its new size, in the step
    /// of the entry.
    #[test]
    fn a_diagram_over_a_column_widened_is_laid_out_anew() {
        let mut s = GridState::new(Book::new());
        s.insert_diagram(zcel_io::diagrams::OwnLayout::Bars, "Plan\nBuild")
            .unwrap();
        let id = s.selected_diagram().unwrap().0;
        let kind = |s: &GridState| s.book.drawing(s.sheet(), id).unwrap().kind.clone();
        let col = s.selected_drawing().unwrap().anchor.from().unwrap().col + 1;
        let (was, steps) = (kind(&s), s.undo.len());
        s.select_drawing(None);
        s.select(CellRef::new(40, col), false);
        s.type_text("12/14/2026 13:45");
        s.confirm(true);
        assert!(s.widen_for_entries(measure));
        assert_eq!(s.undo.len(), steps + 1);
        let new = kind(&s);
        assert_ne!(new, was);
        s.undo();
        assert_eq!(kind(&s), was);
        s.redo();
        assert_eq!(kind(&s), new);
    }

    #[test]
    fn one_entry_in_several_cells_widens_each_column_in_one_step() {
        let mut s = GridState::new(Book::new());
        s.select(at("A1"), false);
        s.select(at("C2"), true);
        s.type_text("12/14/2026 13:45");
        s.confirm_all();
        assert!(s.widen_for_entries(measure));
        assert!((0..3).all(|col| s.col_width_setting(col).is_some()));
        s.undo();
        assert!((0..3).all(|col| s.col_width_setting(col).is_none()));
    }
}
