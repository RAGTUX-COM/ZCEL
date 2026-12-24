//! Chart sheets in the grid: a sheet that is one chart has no cells, so
//! nothing that enters, formats or arranges cells happens on one, and its
//! chart is what is selected as long as the sheet is shown.

use zcel_core::DrawingId;
use zcel_core::chart::ChartType;

use super::drawings::DrawingStep;
use super::{Change, FormatStep, GridState, SheetStep};

/// Why something for cells did not happen on a chart sheet.
pub const NO_CELLS: &str = "A chart sheet has no cells. Go to a worksheet to do this.";

impl GridState {
    /// Whether the sheet shown is a chart sheet.
    pub fn on_chart_sheet(&self) -> bool {
        self.book.is_chart_sheet(self.sheet)
    }

    /// The drawing that is the chart of the chart sheet shown, if one is.
    pub(super) fn chart_of_sheet(&self) -> Option<DrawingId> {
        self.book.sheet_chart(self.sheet).map(|d| d.id)
    }

    /// Why `change`, just made, cannot be made on a chart sheet, if it
    /// cannot: it may change the chart, the sheet itself and what is not
    /// on it, and nothing else.
    pub(super) fn chart_sheet_refusal(&self, change: &Change) -> Option<&'static str> {
        if change
            .edits
            .iter()
            .any(|(sheet, _, _)| self.book.is_chart_sheet(*sheet))
        {
            return Some(NO_CELLS);
        }
        let sheet = change.view.sheet;
        // Making or copying a chart sheet from another sheet is not a
        // change on one, and neither is anything done to its tab.
        if change.sheet.is_some() || !self.book.is_chart_sheet(sheet) {
            return None;
        }
        let formats = change
            .formats
            .as_ref()
            .is_some_and(|step| !matches!(step, FormatStep::Names(_)));
        // The chart is the sheet: nothing is added, taken away or moved.
        let drawings = change
            .drawings
            .as_ref()
            .is_some_and(|before| before.places_changed(self, sheet));
        (formats
            || drawings
            || change.lines.is_some()
            || change.data.is_some()
            || change.validation.is_some()
            || change.links.is_some()
            || change.notes.is_some()
            || change.sparklines.is_some()
            || change.batch.is_some()
            || change.table_made.is_some()
            || change.outline.is_some()
            || change.size.is_some())
        .then_some(NO_CELLS)
    }

    /// Makes a column chart of the selection on a chart sheet of its own,
    /// put before this sheet, and shows it (Excel's F11). One undoable
    /// step.
    pub fn insert_chart_sheet(&mut self) -> Result<(), &'static str> {
        if self.refuse_structure() {
            return Ok(());
        }
        if !self.commit() {
            return Err("Finish the entry first");
        }
        if let Some(index) = self.active_pivot() {
            return self.insert_pivot_chart_sheet(index);
        }
        self.one_area_to_chart()?;
        let chart = self
            .chart_of_scope(ChartType::Column)
            .ok_or("Select the numbers to chart, with their headings if they have them")?;
        let chart = zcel_io::chart_in_its_style(&chart, &self.book, self.sheet);
        let view = self.view();
        let name = self.book.next_chart_sheet_name();
        let Ok(sheet) = self.book.add_chart_sheet(&name, self.sheet, chart) else {
            return Err("The chart sheet could not be made");
        };
        self.record_sheet(SheetStep::Added(sheet), view);
        self.switch_sheet(sheet);
        Ok(())
    }
}

impl DrawingStep {
    /// Whether the drawings of `sheet` now are other ones than these, or
    /// in other places: what they show may differ.
    fn places_changed(&self, state: &GridState, sheet: zcel_core::SheetId) -> bool {
        let now = state.book.drawings(sheet).map(|d| (d.id, d.anchor));
        !self.0.drawings(sheet).map(|d| (d.id, d.anchor)).eq(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::chart::LegendPos;
    use zcel_core::{Anchor, Book, CellRef};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// Two months of sales with their chart sheet, which is shown.
    fn charted() -> GridState {
        let mut s = GridState::new(Book::new());
        s.set_viewport(400., 600.);
        for (cell, text) in [
            ("A1", "Month"),
            ("B1", "Sales"),
            ("A2", "Jan"),
            ("B2", "5"),
            ("A3", "Feb"),
            ("B3", "7"),
        ] {
            s.set_cell(at(cell), text).unwrap();
        }
        s.insert_chart_sheet().unwrap();
        s
    }

    #[test]
    fn a_chart_sheet_is_made_of_the_selection_and_undone() {
        let mut s = charted();
        assert!(s.on_chart_sheet());
        assert_eq!(s.book.sheet_name(s.sheet()), "Chart1");
        assert_eq!(s.book.sheet_index(s.sheet()), Some(0), "before its data");
        let (_, chart) = s.selected_chart().expect("the sheet's chart is selected");
        let values = chart.plots[0].series[0].values.as_ref().unwrap();
        assert_eq!(values.formula.as_deref(), Some("Sheet1!$B$2:$B$3"));
        assert_eq!((s.name_box_text(), &*s.formula_text()), (String::new(), ""));
        s.undo();
        assert_eq!(s.book.sheet_count(), 1);
        assert!(!s.on_chart_sheet() && s.selected_chart().is_none());
        s.redo();
        assert!(s.on_chart_sheet() && s.selected_chart().is_some());
        // The copy of one is one, and its tab can be renamed and coloured.
        s.duplicate_sheet().unwrap();
        assert!(s.on_chart_sheet() && s.selected_chart().is_some());
        s.rename_sheet("Sales").unwrap();
        s.set_tab_color(Some(zcel_core::Color::rgb(0xFF0000)));
        assert!(s.take_refusal().is_none());
        assert!(s.book.tab_color(s.sheet()).is_some());
    }

    /// The series Excel 365 gives a chart of these areas, by F11 and by
    /// Insert, combinations with it.
    #[test]
    fn several_areas_make_a_chart_sheet_and_a_combination() {
        for (areas, names, categories, values) in [
            (
                "A1:B5,D1:D5",
                ["$B$1", "$D$1"],
                "$A$2:$A$5",
                ["$B$2:$B$5", "$D$2:$D$5"],
            ),
            (
                "A1:A5,C1:D5",
                ["$C$1", "$D$1"],
                "$A$2:$A$5",
                ["$C$2:$C$5", "$D$2:$D$5"],
            ),
            (
                "A1:D2,A4:D4",
                ["$A$2", "$A$4"],
                "$B$1:$D$1",
                ["$B$2:$D$2", "$B$4:$D$4"],
            ),
        ] {
            let mut s = GridState::new(Book::new());
            s.set_viewport(400., 600.);
            let rows = [
                "M A B C",
                "Jan 1 2 3",
                "Feb 4 5 6",
                "Mar 7 8 9",
                "Apr 3 2 1",
            ];
            for (row, line) in rows.iter().enumerate() {
                for (col, text) in line.split(' ').enumerate() {
                    s.set_cell(CellRef::new(row as u32, col as u32), text)
                        .unwrap();
                }
            }
            crate::state::areas::tests::selecting(&mut s, areas);
            let expected: Vec<[Option<String>; 3]> = (0..2)
                .map(|n| [names[n], categories, values[n]].map(|r| Some(format!("Sheet1!{r}"))))
                .collect();
            let read = |chart: &zcel_core::chart::Chart| -> Vec<[Option<String>; 3]> {
                chart
                    .all_series()
                    .map(|s| {
                        [&s.name, &s.categories, &s.values].map(|f| f.as_ref()?.formula.clone())
                    })
                    .collect()
            };
            s.insert_chart(zcel_core::chart::Combo::ColumnLine).unwrap();
            let (_, chart) = s.selected_chart().unwrap();
            assert_eq!(read(&chart), expected, "{areas}");
            assert_eq!(chart.plots.len(), 2, "{areas}");
            s.undo();
            crate::state::areas::tests::selecting(&mut s, areas);
            s.insert_chart_sheet().unwrap();
            let (_, chart) = s.selected_chart().unwrap();
            assert_eq!(read(&chart), expected, "{areas}");
            assert_eq!(chart.plots.len(), 1, "{areas}");
        }
    }

    #[test]
    fn a_chart_sheets_chart_is_edited_and_stays_where_it_is() {
        let mut s = charted();
        let (id, chart) = s.selected_chart().unwrap();
        let mut edited = (*chart).clone();
        edited.legend = Some(LegendPos::Right);
        assert!(s.edit_chart(id, edited));
        assert!(s.take_refusal().is_none());
        assert_eq!(s.selected_chart().unwrap().1.legend, Some(LegendPos::Right));
        s.undo();
        assert_eq!(s.selected_chart().unwrap().1.legend, chart.legend);
        // Neither Delete, the arrow keys nor Escape take it away.
        s.delete();
        s.nudge_drawing(5., 5.);
        s.cancel();
        assert_eq!(s.selected_chart().unwrap().0, id);
        assert_eq!(
            s.selected_drawing().unwrap().anchor,
            Anchor::Absolute {
                pos: (0, 0),
                size: zcel_core::CHART_SHEET_SIZE,
            }
        );
    }

    #[test]
    fn nothing_for_cells_happens_on_a_chart_sheet() {
        let mut s = charted();
        let steps = s.undo.len();
        s.type_text("5");
        assert!(s.editor().is_none());
        assert_eq!(s.take_refusal().as_deref(), Some(NO_CELLS));
        s.begin_edit();
        assert!(s.editor().is_none() && s.take_refusal().is_some());
        s.set_style(zcel_core::StylePatch {
            bold: Some(true),
            ..Default::default()
        });
        assert!(s.take_refusal().is_some());
        assert!(!s.style_at(at("A1")).bold, "it was put back");
        assert_eq!(s.undo.len(), steps);
        // A formula on another sheet can be left open while this shows.
        s.cycle_sheet(1);
        s.type_text("=B2+");
        s.cycle_sheet(-1);
        s.arrow(super::super::Direction::Down, false);
        assert_eq!(&*s.formula_text(), "=B2+", "there is no cell to point at");
    }
}
