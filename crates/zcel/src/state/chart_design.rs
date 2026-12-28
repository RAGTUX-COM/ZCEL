//! What Chart Design does to the selected chart: its elements shown and
//! hidden, its rows and columns switched, and the chart moved to another
//! sheet. Each is one undoable step.

use std::sync::Arc;

use zcel_core::chart::{Chart, ChartElement, ChartPart, TrendChoice};
use zcel_core::{Anchor, DrawingKind, Follows, Marker, SheetError, SheetId};

use super::drawings::{CHART_SIZE, DrawingStep, Rect};
use super::{Change, GridState, SheetStep};

/// Where Move Chart puts a chart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChartPlace {
    /// On a chart sheet of its own with this name.
    NewSheet(String),
    /// On this worksheet.
    ObjectIn(SheetId),
}

const SELECT_CHART: &str = "Select a chart first";

impl GridState {
    /// Picks `element` for the selected chart (Add Chart Element).
    pub fn pick_chart_element(&mut self, element: ChartElement) -> Result<(), &'static str> {
        self.change_chart(|c| c.pick_element(element))
    }

    /// Shows `part` of the selected chart, or takes it away (the Chart
    /// Elements button).
    pub fn toggle_chart_part(&mut self, part: ChartPart) -> Result<(), &'static str> {
        self.change_chart(|c| c.toggle_part(part))
    }

    /// Adds a trendline to series `n` of the selected chart.
    pub fn add_chart_trendline(
        &mut self,
        n: usize,
        choice: TrendChoice,
    ) -> Result<(), &'static str> {
        self.change_chart(|c| c.add_trendline(n, choice))
    }

    /// Arranges the selected chart as layout `n` of its kind (Quick
    /// Layout).
    pub fn lay_out_chart(&mut self, n: usize) -> Result<(), &'static str> {
        self.change_chart(|c| c.apply_layout(n))
    }

    /// Gives the selected chart style `id` of its kind's gallery (Chart
    /// Styles), which clears colours set by hand, as Excel's does.
    pub fn set_chart_style(&mut self, id: u32) -> Result<(), &'static str> {
        let (drawing, chart) = self.selected_chart().ok_or(SELECT_CHART)?;
        let styled = zcel_io::chart_in_style(&chart, id, &self.book, self.sheet)
            .ok_or("This kind of chart has no such style")?;
        if styled != *chart {
            self.edit_chart(drawing, styled);
        }
        Ok(())
    }

    /// The selected chart with `change` made, one undoable step, if it
    /// says it changed anything.
    fn change_chart(
        &mut self,
        change: impl FnOnce(&mut Chart) -> bool,
    ) -> Result<(), &'static str> {
        let (id, chart) = self.selected_chart().ok_or(SELECT_CHART)?;
        let mut chart = (*chart).clone();
        if change(&mut chart) {
            self.edit_chart(id, chart);
        }
        Ok(())
    }

    /// Makes the selected chart's categories its series, and the other way
    /// round (Switch Row/Column).
    pub fn switch_chart(&mut self) -> Result<(), &'static str> {
        let (id, chart) = self.selected_chart().ok_or(SELECT_CHART)?;
        if let Some(index) = self.chart_pivot() {
            let switched = self.switch_pivot(index);
            return switched.map_err(|_| "The PivotTable's rows and columns cannot be switched");
        }
        let turned = self.book.chart_switched(self.sheet, &chart)?;
        let turned = zcel_io::chart_in_its_style(&turned, &self.book, self.sheet);
        self.edit_chart(id, turned);
        Ok(())
    }

    /// Moves the selected chart to `place` and shows it there (Move
    /// Chart). A chart sheet given another name is renamed, and one whose
    /// chart goes to a worksheet goes with it.
    pub fn move_chart(&mut self, place: ChartPlace) -> Result<(), String> {
        let (id, chart) = self.selected_chart().ok_or(SELECT_CHART)?;
        let chart: Chart = (*chart).clone();
        match place {
            ChartPlace::NewSheet(name) if self.on_chart_sheet() => {
                self.rename_sheet(&name).map_err(|e| e.to_string())
            }
            ChartPlace::ObjectIn(sheet) if sheet == self.sheet => Ok(()),
            _ if self.refuse_structure() => Ok(()),
            ChartPlace::NewSheet(name) => {
                let view = self.view();
                let before = DrawingStep::capture(self);
                let sheet = self
                    .book
                    .add_chart_sheet(&name, self.sheet, chart)
                    .map_err(|e: SheetError| e.to_string())?;
                if let Some(made) = self.book.sheet_chart(sheet).map(|d| d.id) {
                    self.book.carry_drawing((self.sheet, id), (sheet, made));
                }
                self.book.remove_drawing(self.sheet, id);
                self.revision += 1;
                self.push_change(Change {
                    drawings: Some(before),
                    sheet: Some(SheetStep::Added(sheet)),
                    ..Change::at(view)
                });
                self.switch_sheet(sheet);
                Ok(())
            }
            ChartPlace::ObjectIn(to) => {
                if self.book.is_chart_sheet(to) || !self.book.contains_sheet(to) {
                    return Err("Charts go on worksheets".to_owned());
                }
                // The step goes by the protection of the sheet the chart
                // is on now, not by that of the one it comes to.
                if self.refuse_objects_on(to) {
                    return Ok(());
                }
                let (from, view) = (self.sheet, self.view());
                let whole = self.on_chart_sheet();
                let anchor = self.selected_drawing().map(|d| d.anchor);
                let before = DrawingStep::capture(self);
                self.switch_sheet(to);
                let anchor = match anchor {
                    Some(anchor) if !whole => anchor,
                    // From a chart sheet, in the middle of what shows.
                    _ => self.middle_anchor(),
                };
                let made =
                    self.book
                        .add_drawing(to, anchor, DrawingKind::Chart(Arc::new(chart)), None);
                if let Some(made) = made {
                    self.book.carry_drawing((from, id), (to, made));
                }
                let sheet = if whole {
                    let gone = self.book.take_sheet(from).map_err(|e| e.to_string())?;
                    Some(SheetStep::Removed(Box::new(gone)))
                } else {
                    self.book.remove_drawing(from, id);
                    None
                };
                self.revision += 1;
                self.push_change(Change {
                    drawings: Some(before),
                    sheet,
                    ..Change::at(view)
                });
                self.select_drawing(made);
                Ok(())
            }
        }
    }

    /// The place of a new chart in the middle of the cells shown.
    pub(super) fn middle_anchor(&self) -> Anchor {
        let (w, h) = (CHART_SIZE.0 * self.zoom(), CHART_SIZE.1 * self.zoom());
        let (view_w, view_h) = (self.viewport_width(), self.viewport_height());
        let like = Anchor::TwoCell {
            from: Marker::default(),
            to: Marker::default(),
            follows: Follows::MoveAndSize,
            size: None,
        };
        let (scroll_x, scroll_y) = self.scrolled();
        self.anchor_at(
            &like,
            Rect {
                x: scroll_x + ((view_w - w) / 2.).max(0.),
                y: scroll_y + ((view_h - h) / 2.).max(0.),
                w,
                h,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::chart::{ChartType, LegendPos};
    use zcel_core::{Book, CellRef};

    /// Three months of two regions, charted, the chart selected.
    fn charted() -> GridState {
        let mut s = GridState::new(Book::new());
        s.set_viewport(800., 600.);
        for (r, row) in ["M N S", "Jan 1 2", "Feb 3 4", "Mar 5 6"]
            .iter()
            .enumerate()
        {
            for (c, text) in row.split(' ').enumerate() {
                s.set_cell(CellRef::new(r as u32, c as u32), text).unwrap();
            }
        }
        s.insert_chart(ChartType::Column).unwrap();
        s
    }

    /// The chart of the sheet shown, which undo may leave unselected.
    fn chart(s: &GridState) -> Chart {
        match &s.book.drawings(s.sheet()).next().unwrap().kind {
            DrawingKind::Chart(chart) => (**chart).clone(),
            _ => panic!("a chart"),
        }
    }

    fn series(s: &GridState) -> usize {
        chart(s).all_series().count()
    }

    #[test]
    fn an_element_is_picked_and_rows_and_columns_are_switched() {
        let mut s = charted();
        let legend = ChartElement::Legend(Some(LegendPos::Left));
        s.pick_chart_element(legend).unwrap();
        assert!(chart(&s).shows_element(legend));
        s.switch_chart().unwrap();
        assert_eq!(series(&s), 3);
        s.undo();
        assert_eq!(series(&s), 2);
        s.undo();
        assert!(!chart(&s).shows_element(legend));
        s.select_drawing(None);
        assert_eq!(s.switch_chart(), Err(SELECT_CHART));
    }

    #[test]
    fn a_layout_a_part_and_a_trendline_are_a_step_each() {
        let mut s = charted();
        let start = chart(&s);
        s.lay_out_chart(8).unwrap();
        assert!(chart(&s).category_axis.title.is_some() && chart(&s).legend.is_none());
        s.toggle_chart_part(ChartPart::Legend).unwrap();
        assert_eq!(chart(&s).legend, Some(LegendPos::Right));
        s.add_chart_trendline(1, TrendChoice::Linear).unwrap();
        let trends = |c: &Chart| c.all_series().map(|s| s.trendlines().len()).sum::<usize>();
        assert_eq!(trends(&chart(&s)), 1);
        for _ in 0..3 {
            s.undo();
        }
        assert_eq!(chart(&s), start);
    }

    #[test]
    fn a_chart_moves_to_a_sheet_of_its_own_and_back() {
        let mut s = charted();
        let home = s.sheet();
        s.move_chart(ChartPlace::NewSheet("Sales".into())).unwrap();
        assert!(s.on_chart_sheet());
        assert_eq!((s.book.sheet_count(), series(&s)), (2, 2));
        assert_eq!(s.book.drawings(home).count(), 0);
        for _ in 0..2 {
            s.undo();
            assert_eq!((s.sheet(), s.book.sheet_count()), (home, 1));
            assert_eq!(s.book.drawings(home).count(), 1);
            s.redo();
            assert!(s.on_chart_sheet());
            assert_eq!((s.book.drawings(home).count(), series(&s)), (0, 2));
        }
        // A sheet's name cannot be taken twice; its own chart renames it.
        assert!(s.move_chart(ChartPlace::NewSheet("Sheet1".into())).is_err());
        s.move_chart(ChartPlace::NewSheet("Moved".into())).unwrap();
        assert_eq!(s.book.sheet_name(s.sheet()), "Moved");
        // Back on the worksheet, the chart sheet is gone.
        s.move_chart(ChartPlace::ObjectIn(home)).unwrap();
        assert_eq!((s.sheet(), s.book.sheet_count()), (home, 1));
        assert_eq!((s.book.drawings(home).count(), series(&s)), (1, 2));
        for _ in 0..2 {
            s.undo();
            assert!(s.on_chart_sheet() && s.selected_chart().is_some());
            assert_eq!(s.book.sheet_name(s.sheet()), "Moved");
            assert_eq!(s.book.drawings(home).count(), 0);
            s.redo();
            assert_eq!(
                (s.book.sheet_count(), s.book.drawings(home).count()),
                (1, 1)
            );
        }
    }

    #[test]
    fn a_chart_moves_to_another_worksheet() {
        let mut s = charted();
        let home = s.sheet();
        s.add_sheet();
        let other = s.sheet();
        s.switch_sheet(home);
        // A second chart, whose name is not a new one's.
        s.select_drawing(None);
        s.insert_chart(ChartType::Pie).unwrap();
        let (id, name) = {
            let drawing = s.book.drawings(home).last().unwrap();
            (drawing.id, drawing.name.clone())
        };
        assert_eq!(name, "Chart 2");
        s.select_drawing(Some(id));
        s.move_chart(ChartPlace::ObjectIn(other)).unwrap();
        assert_eq!((s.sheet(), series(&s)), (other, 2));
        assert_eq!(s.selected_drawing().unwrap().name, name);
        assert_eq!(s.book.drawings(home).count(), 1);
        s.undo();
        assert_eq!(s.book.drawings(home).count(), 2);
        assert_eq!(s.book.drawings(other).count(), 0);
    }
}
