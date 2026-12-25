//! The part of the selected chart that is selected: the chart area, a
//! title, an axis, the legend, a series, one of its points. A click picks
//! it, the arrow keys walk from one to the next, Esc steps out of it and
//! Delete takes it out of the chart, one undoable step.
//!
//! Which parts a chart has, and in what order the Chart Elements box
//! lists them, is asked of the layout with a rough measure of its text;
//! the window, which measures text as it is drawn, says where they are.

use std::sync::Arc;

use zcel_core::DrawingId;
use zcel_core::chart::{self, Chart, Part, Parts, Step};

use super::{Direction, GridState};

/// A chart's parts with what they were laid out for: the book's
/// revision, the chart and its size.
pub(super) type PartsFor = ((u64, DrawingId, u32, u32), Arc<Parts>);

impl GridState {
    /// The chart whose parts can be selected: the one drawing selected,
    /// alone.
    fn chart_alone(&self) -> Option<(DrawingId, Arc<Chart>)> {
        let chart = self.selected_chart()?;
        (self.selected_drawings().len() == 1).then_some(chart)
    }

    /// The part of the selected chart that is selected; `None` when the
    /// chart is selected as a whole, or no chart is.
    pub fn chart_part(&self) -> Option<Part> {
        let (id, _) = self.chart_alone()?;
        self.chart_part.filter(|(of, _)| *of == id).map(|(_, p)| p)
    }

    /// Selects `part` of the selected chart, or with `None` the chart as
    /// a whole.
    pub fn select_chart_part(&mut self, part: Option<Part>) {
        self.chart_part = match (self.chart_alone(), part) {
            (Some((id, _)), Some(part)) => Some((id, part)),
            _ => None,
        };
    }

    /// A click on the selected chart where its layout has `hit`: a group
    /// first (a series, the legend, a series' labels), its member there
    /// once the group is selected.
    pub fn click_chart_part(&mut self, hit: Option<Part>) {
        let part = hit.map(|hit| Parts::clicked(self.chart_part(), hit));
        self.select_chart_part(part);
    }

    /// The parts of the selected chart as the Chart Elements box lists
    /// them. Its text is measured roughly, which tells which parts there
    /// are, not where to the pixel.
    pub fn chart_parts(&self) -> Option<Arc<Parts>> {
        let (id, chart) = self.chart_alone()?;
        let drawing = self.book.drawing(self.sheet, id)?;
        let rect = self.anchor_rect(&drawing.anchor);
        let key = (self.revision, id, rect.w as u32, rect.h as u32);
        if let Some((cached, parts)) = &*self.chart_parts.borrow()
            && *cached == key
        {
            return Some(parts.clone());
        }
        let data = self.book.chart_data(self.sheet, &chart);
        let measure = |text: &str, size: f32, _: bool| text.chars().count() as f32 * size * 0.5;
        let size = (rect.w, rect.h);
        let parts = Arc::new(chart::parts::parts(&chart, &data, size, &measure));
        *self.chart_parts.borrow_mut() = Some((key, parts.clone()));
        Some(parts)
    }

    /// The names the Chart Elements box lists for the selected chart, and
    /// which of them is selected: the chart area for the chart as a
    /// whole, a group for one of its members.
    pub fn chart_part_names(&self) -> (Vec<String>, Option<usize>) {
        let Some(parts) = self.chart_parts() else {
            return (Vec::new(), None);
        };
        let selected = self.chart_part().unwrap_or(Part::ChartArea);
        let listed = selected.group().unwrap_or(selected);
        let at = parts.listed().iter().position(|(p, _)| *p == listed);
        let names = parts.listed().iter().map(|(_, n)| n.clone()).collect();
        (names, at)
    }

    /// The name of the selected part, as the Chart Elements box shows it:
    /// that of a point or a legend entry too, which it does not list.
    pub fn chart_part_name(&self) -> Option<String> {
        let (_, chart) = self.chart_alone()?;
        let data = self.book.chart_data(self.sheet, &chart);
        let part = self.chart_part().unwrap_or(Part::ChartArea);
        Some(part.name(&chart, &data))
    }

    /// Selects the `n`th part the Chart Elements box lists.
    pub fn pick_chart_part(&mut self, n: usize) {
        if let Some(parts) = self.chart_parts()
            && let Some((part, _)) = parts.listed().get(n)
        {
            self.select_chart_part(Some(*part));
        }
    }

    /// An arrow key while a chart is selected: Up and Down go from part
    /// to part, Left and Right through the points of a series, the
    /// entries of the legend and the labels. Says whether a chart took
    /// the key.
    pub(super) fn walk_chart_part(&mut self, dir: Direction) -> bool {
        let Some(parts) = self.chart_parts() else {
            return false;
        };
        let step = match dir {
            Direction::Up => Step::Up,
            Direction::Down => Step::Down,
            Direction::Left => Step::Left,
            Direction::Right => Step::Right,
        };
        let from = self.chart_part().unwrap_or(Part::ChartArea);
        self.select_chart_part(Some(parts.walked(from, step)));
        true
    }

    /// Esc: out of the part selected, to the series from a point, to the
    /// plot area from a series, to the chart area from there, and then
    /// (`false`) out of the chart.
    pub fn leave_chart_part(&mut self) -> bool {
        if self.editor.is_some() {
            return false;
        }
        match self.chart_part().and_then(Part::outer) {
            Some(outer) => {
                self.select_chart_part(Some(outer));
                true
            }
            None => false,
        }
    }

    /// Esc: steps out of the part of a chart that is selected, or ends
    /// what is going on ([`Self::cancel`]).
    pub fn escape(&mut self) {
        if !self.leave_chart_part() {
            self.cancel();
        }
    }

    /// Delete on a part of the selected chart: takes it out of the chart,
    /// one undoable step, and leaves the chart selected as a whole. Says
    /// whether a part took the key; a point, a legend entry and the plot
    /// area take it and stay.
    pub fn delete_chart_part(&mut self) -> bool {
        let (Some(part), Some((id, chart))) = (self.chart_part(), self.chart_alone()) else {
            return false;
        };
        // The chart area is the chart, which Delete deletes.
        if part == Part::ChartArea {
            return false;
        }
        let mut chart = (*chart).clone();
        if chart.delete_part(part) {
            self.edit_chart(id, chart);
            self.chart_part = None;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::chart::ChartType;
    use zcel_core::{Book, CellRef, DrawingKind};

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

    fn chart(s: &GridState) -> Chart {
        match &s.book.drawings(s.sheet()).next().unwrap().kind {
            DrawingKind::Chart(chart) => (**chart).clone(),
            _ => panic!("a chart"),
        }
    }

    #[test]
    fn a_click_selects_a_series_and_then_its_point() {
        let mut s = charted();
        assert_eq!(s.chart_part(), None);
        assert_eq!(s.chart_part_name().as_deref(), Some("Chart Area"));
        let bar = Part::Point {
            series: 1,
            point: 2,
        };
        s.click_chart_part(Some(bar));
        assert_eq!(s.chart_part(), Some(Part::Series(1)));
        assert_eq!(s.chart_part_name().as_deref(), Some("Series \"S\""));
        s.click_chart_part(Some(bar));
        assert_eq!(s.chart_part(), Some(bar));
        assert_eq!(
            s.chart_part_name().as_deref(),
            Some("Series \"S\" Point \"Mar\"")
        );
        // The box lists the series of the point.
        let (names, at) = s.chart_part_names();
        assert_eq!(at.map(|n| names[n].as_str()), Some("Series \"S\""));
        // Another drawing selected, or none, and no part is.
        s.select_drawing(None);
        assert_eq!(s.chart_part(), None);
        assert_eq!(s.chart_part_names(), (Vec::new(), None));
    }

    #[test]
    fn the_box_lists_the_parts_and_picks_one() {
        let mut s = charted();
        let (names, at) = s.chart_part_names();
        assert_eq!(
            names,
            [
                "Chart Area",
                "Chart Title",
                "Horizontal (Category) Axis",
                "Legend",
                "Plot Area",
                "Vertical (Value) Axis",
                "Vertical (Value) Axis Major Gridlines",
                "Series \"N\"",
                "Series \"S\"",
            ]
        );
        assert_eq!(at, Some(0));
        s.pick_chart_part(3);
        assert_eq!(s.chart_part(), Some(Part::Legend));
        assert_eq!(s.chart_part_names().1, Some(3));
    }

    #[test]
    fn the_arrows_walk_the_parts_and_esc_steps_out() {
        let mut s = charted();
        let before = s.selected_drawing().unwrap().anchor;
        s.arrow(Direction::Down, false);
        assert_eq!(s.chart_part(), Some(Part::Title));
        s.arrow(Direction::Up, false);
        s.arrow(Direction::Up, false);
        assert_eq!(s.chart_part(), Some(Part::Series(1)));
        s.arrow(Direction::Right, false);
        let first = Part::Point {
            series: 1,
            point: 0,
        };
        assert_eq!(s.chart_part(), Some(first));
        // The chart stays where it is.
        assert_eq!(s.selected_drawing().unwrap().anchor, before);
        s.escape();
        assert_eq!(s.chart_part(), Some(Part::Series(1)));
        s.escape();
        assert_eq!(s.chart_part(), Some(Part::PlotArea));
        s.escape();
        assert_eq!(s.chart_part(), Some(Part::ChartArea));
        s.escape();
        assert!(s.selected_drawing().is_none());
    }

    #[test]
    fn delete_takes_the_part_and_is_one_step() {
        let mut s = charted();
        s.select_chart_part(Some(Part::Legend));
        assert!(chart(&s).legend.is_some());
        s.clear_contents();
        assert!(chart(&s).legend.is_none());
        assert_eq!(s.chart_part(), None);
        assert!(s.selected_chart().is_some(), "the chart is still there");
        s.undo();
        assert!(chart(&s).legend.is_some());
        // A series goes as one step too.
        let id = s.book.drawings(s.sheet()).next().map(|d| d.id);
        s.select_drawing(id);
        s.select_chart_part(Some(Part::Series(0)));
        s.clear_contents();
        assert_eq!(chart(&s).all_series().count(), 1);
        s.undo();
        assert_eq!(chart(&s).all_series().count(), 2);
        // A point cannot be deleted, and the chart is not deleted for it.
        let id = s.book.drawings(s.sheet()).next().map(|d| d.id);
        s.select_drawing(id);
        let point = Part::Point {
            series: 0,
            point: 0,
        };
        s.select_chart_part(Some(point));
        s.clear_contents();
        assert_eq!(s.book.drawings(s.sheet()).count(), 1);
        assert_eq!(s.chart_part(), Some(point));
        // The chart as a whole is deleted.
        s.select_chart_part(None);
        s.clear_contents();
        assert_eq!(s.book.drawings(s.sheet()).count(), 0);
    }
}
