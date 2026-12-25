//! PivotCharts: made of a PivotTable or of a list, and what their field
//! buttons and the PivotChart Analyze tab do. Each is one undoable step.

use std::sync::Arc;

use zcel_core::chart::{ButtonSet, Chart, ChartChoice, ChartForm, SeriesForm};
use zcel_core::{DrawingId, DrawingKind};

use super::drawings::DrawingStep;
use super::{GridState, SheetStep};

/// What Excel says of a kind of chart that cannot be a PivotChart.
const NOT_OF_A_PIVOT: &str = "You can't create this chart type with data inside a \
     PivotTable. Please select a different chart type, or copy the data outside the PivotTable.";

impl GridState {
    /// The PivotTable the selected chart is of, by index.
    pub fn chart_pivot(&self) -> Option<usize> {
        if self.is_grouped() {
            return None;
        }
        self.book.pivot_of_chart(&self.selected_chart()?.1)
    }

    /// The PivotTable commands are for: the selected PivotChart's, or
    /// else the one at the active cell.
    pub fn pivot_in_hand(&self) -> Option<usize> {
        self.chart_pivot().or_else(|| self.active_pivot())
    }

    /// Whether `chart` can be the selected chart: every one can but, of a
    /// PivotTable, the kinds Excel refuses.
    pub fn chart_kind_refusal(&self, chart: &Chart) -> Option<&'static str> {
        let refused = self.chart_pivot().is_some()
            && !chart.plots.iter().all(|p| Chart::pivot_takes(&p.kind));
        refused.then_some(NOT_OF_A_PIVOT)
    }

    /// A chart of pivot table `index` of the kind `choice`, drawn as Excel
    /// first draws one, or why there is none.
    pub fn pivot_chart_of(
        &self,
        index: usize,
        choice: impl Into<ChartChoice>,
    ) -> Result<Chart, &'static str> {
        const UNKNOWN: &str = "Refresh the PivotTable to chart it";
        let choice = choice.into();
        let mut chart = match choice {
            ChartChoice::Form(form) => self.book.pivot_chart(index, form).ok_or(UNKNOWN)?,
            ChartChoice::Combo(_) => {
                let columns = self.book.pivot_chart(index, ChartForm::ClusteredColumn);
                let mut chart = columns.ok_or(UNKNOWN)?;
                if chart.all_series().count() < 2 {
                    return Err("A combination needs two series or more");
                }
                chart.set_choice(choice);
                chart
            }
        };
        if !chart.plots.iter().all(|p| Chart::pivot_takes(&p.kind)) {
            return Err(NOT_OF_A_PIVOT);
        }
        chart.style = chart.first_style();
        Ok(zcel_io::chart_in_its_style(&chart, &self.book, self.sheet))
    }

    /// Puts a PivotChart of pivot table `index` in the middle of the
    /// cells shown and selects it. One undoable step.
    pub fn insert_pivot_chart(
        &mut self,
        index: usize,
        choice: impl Into<ChartChoice>,
    ) -> Result<(), &'static str> {
        if !self.commit() {
            return Err("Finish the entry first");
        }
        let chart = self.pivot_chart_of(index, choice)?;
        self.place_pivot_chart(chart, self.undo.len());
        Ok(())
    }

    /// [`Self::insert_pivot_chart`] of a combination, each series in the
    /// form and on the axis `forms` gives it.
    pub(super) fn insert_pivot_combo(
        &mut self,
        index: usize,
        forms: &[SeriesForm],
    ) -> Result<(), &'static str> {
        let mut chart = self.pivot_chart_of(index, ChartForm::ClusteredColumn)?;
        chart.set_series_forms(forms);
        chart.style = chart.first_style();
        let chart = zcel_io::chart_in_its_style(&chart, &self.book, self.sheet);
        self.place_pivot_chart(chart, self.undo.len());
        Ok(())
    }

    /// Puts a PivotChart of pivot table `index` on a chart sheet of its
    /// own (F11 in a PivotTable), as one undoable step.
    pub(super) fn insert_pivot_chart_sheet(&mut self, index: usize) -> Result<(), &'static str> {
        let undo_len = self.undo.len();
        let chart = self.pivot_chart_of(index, ChartForm::ClusteredColumn)?;
        let (view, tables) = (self.view(), self.book.pivot_snapshot());
        let name = self.book.next_chart_sheet_name();
        let Ok(sheet) = self.book.add_chart_sheet(&name, self.sheet, chart) else {
            return Err("The chart sheet could not be made");
        };
        if let Some(id) = self.book.sheet_chart(sheet).map(|d| d.id) {
            self.book.settle_pivot_chart(sheet, id);
        }
        let step = self.pivot_step_from(tables);
        self.record_sheet(SheetStep::Added(sheet), view);
        if self.undo.len() > undo_len
            && let Some(change) = self.undo.last_mut()
        {
            change.pivots = step;
        }
        self.switch_sheet(sheet);
        Ok(())
    }

    /// Puts a PivotChart on the sheet as part of the step pushed since the
    /// undo stack was `undo_len` long, or as one of its own.
    fn place_pivot_chart(&mut self, chart: Chart, undo_len: usize) {
        let (before, tables) = (DrawingStep::capture(self), self.book.pivot_snapshot());
        let anchor = self.middle_anchor();
        let kind = DrawingKind::Chart(Arc::new(chart));
        let Some(id) = self.book.add_drawing(self.sheet, anchor, kind, None) else {
            return;
        };
        self.book.settle_pivot_chart(self.sheet, id);
        self.drawing = Some(id);
        // The table keeps how the chart's series look.
        let step = self.pivot_step_from(tables);
        let refusals = self.refusal_count();
        let steps = self.undo.len();
        self.record_drawings_since(before, undo_len);
        if self.refusal_count() == refusals
            && steps == undo_len
            && let Some(change) = self.undo.last_mut()
        {
            change.pivots = step;
        }
    }

    /// Insert > PivotChart on a list: makes a PivotTable of it as
    /// [`Self::create_pivot_table`] does, with no fields yet, and a chart
    /// of that beside it, in one undoable step.
    pub fn create_pivot_chart(&mut self, source: &str, place: Option<&str>) -> Result<(), String> {
        let undo_len = self.undo.len();
        self.create_pivot_table(source, place)?;
        if self.undo.len() == undo_len {
            return Ok(());
        }
        if let Some(index) = self.active_pivot() {
            let chart = self.pivot_chart_of(index, ChartForm::ClusteredColumn)?;
            self.place_pivot_chart(chart, undo_len);
        }
        Ok(())
    }

    /// Picks `set` in the Field Buttons menu for the selected PivotChart.
    pub fn toggle_field_buttons(&mut self, set: ButtonSet) -> Result<(), &'static str> {
        let (id, chart) = self.selected_chart().ok_or("Select a PivotChart first")?;
        let mut chart = (*chart).clone();
        let link = chart.pivot.as_mut().ok_or("Select a PivotChart first")?;
        link.buttons.toggle(set);
        self.edit_chart(id, chart);
        Ok(())
    }

    /// The + and - on a PivotChart: shows the next field of its axis under
    /// the items it shows, or hides the innermost it shows.
    pub fn expand_pivot_axis(&mut self, index: usize, expand: bool) -> Result<(), String> {
        // Excel changes no PivotTable while sheets are grouped.
        if self.is_grouped() {
            return Ok(());
        }
        let pivot = self.book.pivot_tables().get(index);
        let pivot = pivot.ok_or("There is no such PivotTable")?;
        let rows = &pivot.rows;
        let folded = |f: &usize| {
            let f = &pivot.fields[*f];
            !f.items.is_empty() && f.items.iter().all(|i| f.collapsed.contains(i))
        };
        let outer = &rows[..rows.len().saturating_sub(1)];
        let field = if expand {
            let some = |f: &&usize| !pivot.fields[**f].collapsed.is_empty();
            outer.iter().find(some)
        } else {
            let shown = outer.iter().position(folded).unwrap_or(outer.len());
            shown.checked_sub(1).map(|level| &outer[level])
        };
        let Some(&field) = field else {
            return Ok(());
        };
        self.arrange_pivot(index, |p| {
            let f = &mut p.fields[field];
            f.collapsed = if expand { Vec::new() } else { f.items.clone() };
        })
    }

    /// Switch Row/Column of a PivotChart: the table's row and column
    /// fields change places, and with them the chart's axis and legend.
    pub(super) fn switch_pivot(&mut self, index: usize) -> Result<(), String> {
        self.arrange_pivot(index, |p| {
            std::mem::swap(&mut p.rows, &mut p.cols);
            p.data_on_rows = !p.data_on_rows;
        })
    }

    /// The chart drawing `id` of the sheet shown, when it is a PivotChart,
    /// with its table.
    pub fn pivot_chart_at(&self, id: DrawingId) -> Option<(usize, Arc<Chart>)> {
        match &self.book.drawing(self.sheet, id)?.kind {
            DrawingKind::Chart(chart) => Some((self.book.pivot_of_chart(chart)?, chart.clone())),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::chart::ChartType;
    use zcel_core::{Book, CellRef};

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// A table of amounts by region on a sheet of its own, its first cell
    /// active.
    fn tabled() -> GridState {
        let mut s = GridState::new(Book::new());
        s.set_viewport(800., 600.);
        for (r, row) in [
            "Region Quarter Amount",
            "North Q1 1",
            "South Q1 2",
            "North Q2 3",
            "South Q2 4",
        ]
        .iter()
        .enumerate()
        {
            for (c, text) in row.split(' ').enumerate() {
                s.set_cell(CellRef::new(r as u32, c as u32), text).unwrap();
            }
        }
        s.insert_pivot_table().unwrap();
        s
    }

    fn drawn(s: &GridState) -> Vec<(String, Vec<Option<f64>>)> {
        let drawing = s.book.drawings(s.sheet()).next().unwrap();
        let DrawingKind::Chart(chart) = &drawing.kind else {
            panic!("a chart")
        };
        let data = s.book.chart_data(s.sheet(), chart);
        let series = data.plots.into_iter().flatten();
        series.map(|s| (s.name, s.values)).collect()
    }

    fn charts(s: &GridState) -> usize {
        s.book.drawings(s.sheet()).count()
    }

    #[test]
    fn a_chart_of_a_cell_in_a_pivot_table_is_a_pivot_chart() {
        let mut s = tabled();
        let tables = s.book.pivot_tables().to_vec();
        s.insert_chart(ChartType::Column).unwrap();
        assert_eq!(s.chart_pivot(), Some(0));
        assert_eq!(drawn(&s), [("Total".into(), vec![Some(4.), Some(6.)])]);
        s.undo();
        assert_eq!((charts(&s), s.book.pivot_tables()), (0, &tables[..]));
        s.redo();
        assert_eq!(drawn(&s).len(), 1);
        // A kind Excel has none of leaves things as they were.
        s.select_drawing(None);
        s.select_alone(at("A4"));
        let refused = s.insert_chart(ChartForm::Bubble);
        assert_eq!((refused, charts(&s)), (Err(NOT_OF_A_PIVOT), 1));
    }

    #[test]
    fn a_filter_and_a_switch_are_a_step_each_for_the_table_and_its_chart() {
        let mut s = tabled();
        s.insert_chart(ChartType::Column).unwrap();
        s.hide_pivot_items(0, 0, vec!["South".into()]).unwrap();
        assert_eq!(drawn(&s), [("Total".into(), vec![Some(4.)])]);
        s.undo();
        assert_eq!(drawn(&s), [("Total".into(), vec![Some(4.), Some(6.)])]);
        let id = s.book.drawings(s.sheet()).next().unwrap().id;
        s.select_drawing(Some(id));
        s.switch_chart().unwrap();
        let turned = [
            ("North".to_owned(), vec![Some(4.)]),
            ("South".to_owned(), vec![Some(6.)]),
        ];
        assert_eq!(drawn(&s), turned);
        s.undo();
        assert_eq!(drawn(&s).len(), 1);
    }

    #[test]
    fn a_chart_of_a_list_makes_its_table_in_the_same_step() {
        let mut s = tabled();
        let list = s.book.first_sheet();
        let sheets = s.book.sheet_count();
        let source = "Sheet1!$A$1:$C$5";
        s.create_pivot_chart(source, None).unwrap();
        assert_ne!(s.sheet(), list);
        assert_eq!(s.chart_pivot(), Some(1));
        assert!(drawn(&s).is_empty());
        // Fields put on the table are drawn at once.
        s.arrange_pivot(1, |p| {
            p.rows = vec![1];
            p.data = vec![zcel_core::DataField {
                field: 2,
                name: "Sum of Amount".into(),
                function: zcel_core::Aggregate::Sum,
                ..Default::default()
            }];
        })
        .unwrap();
        assert_eq!(drawn(&s), [("Total".into(), vec![Some(3.), Some(7.)])]);
        s.undo();
        assert!(drawn(&s).is_empty());
        s.undo();
        assert_eq!(s.book.sheet_count(), sheets);
        assert_eq!(s.book.pivot_tables().len(), 1);
        s.redo();
        s.redo();
        assert_eq!(drawn(&s), [("Total".into(), vec![Some(3.), Some(7.)])]);
    }

    #[test]
    fn plus_and_minus_take_the_axis_a_field_at_a_time() {
        let mut s = tabled();
        s.insert_chart(ChartType::Column).unwrap();
        s.arrange_pivot(0, |p| p.rows = vec![0, 1]).unwrap();
        assert_eq!(drawn(&s)[0].1.len(), 4);
        s.expand_pivot_axis(0, false).unwrap();
        assert_eq!(drawn(&s)[0].1, [Some(4.), Some(6.)]);
        // There is nothing further in to hide.
        let steps = s.undo.len();
        s.expand_pivot_axis(0, false).unwrap();
        assert_eq!(s.undo.len(), steps);
        s.expand_pivot_axis(0, true).unwrap();
        assert_eq!(drawn(&s)[0].1.len(), 4);
    }

    /// The + and - drawn on a chart are there while sheets are grouped,
    /// when Excel lets no PivotTable be changed.
    #[test]
    fn plus_and_minus_leave_the_table_alone_while_sheets_are_grouped() {
        let mut s = tabled();
        s.insert_chart(ChartType::Column).unwrap();
        s.arrange_pivot(0, |p| p.rows = vec![0, 1]).unwrap();
        s.group_all_sheets();
        let (tables, steps) = (s.book.pivot_tables().to_vec(), s.undo.len());
        s.expand_pivot_axis(0, false).unwrap();
        assert_eq!((s.book.pivot_tables(), s.undo.len()), (&tables[..], steps));
    }

    #[test]
    fn the_field_buttons_menu_is_a_step() {
        let mut s = tabled();
        s.insert_chart(ChartType::Column).unwrap();
        let shown = |s: &GridState| s.selected_chart().unwrap().1.pivot.clone().unwrap().buttons;
        s.toggle_field_buttons(ButtonSet::All).unwrap();
        assert!(!shown(&s).shown);
        s.undo();
        let id = s.book.drawings(s.sheet()).next().unwrap().id;
        s.select_drawing(Some(id));
        assert!(shown(&s).shown);
    }
}
