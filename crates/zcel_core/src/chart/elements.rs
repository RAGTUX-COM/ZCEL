//! The elements of a chart that Add Chart Element shows and hides: axes,
//! titles, gridlines, the legend, the data table, and the lines and bars
//! a line chart draws between its series.

use super::{AxisPart, Chart, DataTable, LegendPos, PlotKind, Source, UpDownBars};

/// An element as the menu names it: one shown or not, or one of the
/// choices of an element that has several.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartElement {
    /// Shown or not, each on its own.
    Axis(AxisPart),
    AxisTitle(AxisPart),
    Gridlines(AxisPart),
    /// The chart's title above it, or none.
    Title(bool),
    Legend(Option<LegendPos>),
    DataTable(Option<DataTable>),
    /// No drop or high-low lines, or one of them.
    Lines(PlotLine),
    UpDownBars(bool),
}

/// The choices of Add Chart Element > Lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlotLine {
    None,
    /// From the highest point of a category down to the axis.
    Drop,
    /// From the highest point of a category to the lowest.
    HighLow,
}

impl ChartElement {
    /// Whether picking it shows or hides it, rather than choosing it among
    /// others.
    pub fn is_toggle(self) -> bool {
        matches!(
            self,
            Self::Axis(_) | Self::AxisTitle(_) | Self::Gridlines(_)
        )
    }
}

/// What Excel names a title that says nothing yet.
const CHART_TITLE: &str = "Chart Title";
const AXIS_TITLE: &str = "Axis Title";

/// The style Excel makes lines with markers in, whose new up/down bars
/// have a gap of their own, in bars' widths.
const MARKED_LINES: (u32, f32) = (332, 2.19);

impl Chart {
    /// Whether the chart's kind can have the element.
    pub fn takes_element(&self, element: ChartElement) -> bool {
        // A radar's and a surface's axes are not edited here.
        let square = self.has_axes()
            && !self
                .plots
                .iter()
                .any(|p| matches!(p.kind, PlotKind::Radar { .. } | PlotKind::Surface { .. }));
        let between = || {
            self.plots.iter().any(|p| {
                matches!(p.kind, PlotKind::Line { .. } | PlotKind::Stock) && p.series.len() > 1
            })
        };
        match element {
            ChartElement::Title(_) | ChartElement::Legend(_) => true,
            ChartElement::Axis(part)
            | ChartElement::AxisTitle(part)
            | ChartElement::Gridlines(part) => {
                square && (part != AxisPart::SecondaryValue || self.has_secondary_axis())
            }
            ChartElement::DataTable(_) => {
                square && !self.plots.iter().any(|p| p.kind.has_x_values())
            }
            ChartElement::Lines(PlotLine::HighLow) | ChartElement::UpDownBars(_) => between(),
            ChartElement::Lines(_) => self.plots.iter().any(|p| {
                matches!(
                    p.kind,
                    PlotKind::Line { .. } | PlotKind::Area { .. } | PlotKind::Stock
                )
            }),
        }
    }

    /// Whether the chart shows the element, or has made that choice.
    pub fn shows_element(&self, element: ChartElement) -> bool {
        let titled =
            || self.title.is_some() || (!self.auto_title_deleted && self.all_series().count() == 1);
        let drop = || self.plots.iter().any(|p| p.lines.drop);
        let high_low = || self.plots.iter().any(|p| p.lines.high_low);
        match element {
            ChartElement::Axis(part) => !self.axis(part).deleted,
            ChartElement::AxisTitle(part) => self.axis(part).title.is_some(),
            ChartElement::Gridlines(part) => self.axis(part).gridlines,
            ChartElement::Title(shown) => titled() == shown,
            ChartElement::Legend(pos) => self.legend == pos,
            ChartElement::DataTable(table) => self.data_table == table,
            ChartElement::Lines(PlotLine::None) => !drop() && !high_low(),
            ChartElement::Lines(PlotLine::Drop) => drop(),
            ChartElement::Lines(PlotLine::HighLow) => high_low(),
            ChartElement::UpDownBars(shown) => {
                self.plots.iter().any(|p| p.lines.up_down.is_some()) == shown
            }
        }
    }

    /// Picks the element: shows or hides one that is a toggle, makes the
    /// choice of another. Says whether that changed the chart.
    pub fn pick_element(&mut self, element: ChartElement) -> bool {
        if !self.takes_element(element) {
            return false;
        }
        if !element.is_toggle() && self.shows_element(element) {
            return false;
        }
        match element {
            ChartElement::Axis(part) => {
                let axis = self.axis_mut(part);
                axis.deleted = !axis.deleted;
            }
            ChartElement::AxisTitle(part) => {
                let axis = self.axis_mut(part);
                axis.title = match axis.title {
                    Some(_) => None,
                    None => Some(Source::text(AXIS_TITLE)),
                };
            }
            ChartElement::Gridlines(part) => {
                let axis = self.axis_mut(part);
                axis.gridlines = !axis.gridlines;
            }
            ChartElement::Title(false) => {
                self.title = None;
                self.auto_title_deleted = true;
            }
            ChartElement::Title(true) => {
                self.auto_title_deleted = false;
                // The only series' name is the title by itself.
                if self.all_series().count() != 1 {
                    self.title = Some(Source::text(CHART_TITLE));
                }
            }
            ChartElement::Legend(pos) => self.legend = pos,
            ChartElement::DataTable(table) => self.data_table = table,
            ChartElement::Lines(line) => {
                for plot in &mut self.plots {
                    let lined = matches!(plot.kind, PlotKind::Line { .. } | PlotKind::Stock);
                    let area = matches!(plot.kind, PlotKind::Area { .. });
                    plot.lines.drop = line == PlotLine::Drop && (lined || area);
                    plot.lines.high_low =
                        line == PlotLine::HighLow && lined && plot.series.len() > 1;
                }
            }
            ChartElement::UpDownBars(shown) => {
                let mut bars = UpDownBars::default();
                if self.style == Some(MARKED_LINES.0) {
                    bars.gap = MARKED_LINES.1;
                }
                for plot in &mut self.plots {
                    let lined = matches!(plot.kind, PlotKind::Line { .. } | PlotKind::Stock);
                    plot.lines.up_down =
                        (shown && lined && plot.series.len() > 1).then(|| bars.clone());
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{ChartType, Mark, layout};
    use crate::{Book, CellRange, CellRef};

    fn chart(kind: ChartType) -> Chart {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (r, row) in ["M N S", "Jan 1 2", "Feb 3 4"].iter().enumerate() {
            for (c, text) in row.split(' ').enumerate() {
                book.set_input(sheet, CellRef::new(r as u32, c as u32), text)
                    .unwrap();
            }
        }
        let all = CellRange::new(CellRef::new(0, 0), CellRef::new(2, 2));
        book.chart_from_range(sheet, all, kind).unwrap()
    }

    #[test]
    fn elements_are_shown_hidden_and_chosen() {
        let mut c = chart(ChartType::Line);
        for toggle in [
            ChartElement::Axis(AxisPart::Category),
            ChartElement::AxisTitle(AxisPart::Value),
            ChartElement::Gridlines(AxisPart::Category),
        ] {
            let shown = c.shows_element(toggle);
            assert!(c.pick_element(toggle));
            assert_eq!(c.shows_element(toggle), !shown, "{toggle:?}");
        }
        assert_eq!(c.value_axis.title.as_ref().unwrap().input(), "Axis Title");
        for choice in [
            ChartElement::Title(true),
            ChartElement::Legend(Some(LegendPos::Left)),
            ChartElement::DataTable(Some(DataTable { keys: true })),
            ChartElement::Lines(PlotLine::Drop),
            ChartElement::Lines(PlotLine::HighLow),
            ChartElement::UpDownBars(true),
            ChartElement::Lines(PlotLine::None),
            ChartElement::UpDownBars(false),
            ChartElement::Title(false),
        ] {
            assert!(!c.shows_element(choice), "{choice:?}");
            assert!(c.pick_element(choice));
            assert!(c.shows_element(choice), "{choice:?}");
            assert!(!c.pick_element(choice), "already so");
        }
        assert!(c.auto_title_deleted);
    }

    #[test]
    fn a_kind_takes_the_elements_excel_gives_it() {
        let lines = ChartElement::Lines(PlotLine::HighLow);
        let table = ChartElement::DataTable(None);
        let axis = ChartElement::Axis(AxisPart::Value);
        let takes = |kind: ChartType| {
            let c = chart(kind);
            [lines, table, axis].map(|e| c.takes_element(e))
        };
        assert_eq!(takes(ChartType::Line), [true, true, true]);
        assert_eq!(takes(ChartType::Column), [false, true, true]);
        assert_eq!(takes(ChartType::Scatter), [false, false, true]);
        assert_eq!(takes(ChartType::Pie), [false, false, false]);
        assert_eq!(takes(ChartType::Radar), [false, false, false]);
        assert!(chart(ChartType::Area).takes_element(ChartElement::Lines(PlotLine::Drop)));
        assert!(!chart(ChartType::Pie).pick_element(axis));
    }

    #[test]
    fn a_data_table_and_upright_gridlines_are_drawn() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (r, row) in ["M N S", "Jan 1.1 1.2", "Feb 1.3 1.7"].iter().enumerate() {
            for (c, text) in row.split(' ').enumerate() {
                book.set_input(sheet, CellRef::new(r as u32, c as u32), text)
                    .unwrap();
            }
        }
        let all = CellRange::new(CellRef::new(0, 0), CellRef::new(2, 2));
        let mut chart = book
            .chart_from_range(sheet, all, ChartType::Column)
            .unwrap();
        let draw = |chart: &Chart| {
            let measure = |t: &str, size: f32, _: bool| t.chars().count() as f32 * size / 2.;
            layout(
                chart,
                &book.chart_data(sheet, chart),
                (480., 300.),
                &measure,
            )
        };
        let upright = |marks: &[Mark]| {
            let on = |m: &&Mark| {
                matches!(m, Mark::Line { points, .. }
                    if points.len() == 2 && points[0].0 == points[1].0 && points[0].1 != points[1].1)
            };
            marks.iter().filter(on).count()
        };
        let plain = upright(&draw(&chart));
        // A line at each edge of the two categories' bands.
        chart.pick_element(ChartElement::Gridlines(AxisPart::Category));
        assert_eq!(upright(&draw(&chart)), plain + 3);
        chart.pick_element(ChartElement::Gridlines(AxisPart::Category));
        chart.pick_element(ChartElement::DataTable(Some(DataTable { keys: false })));
        let marks = draw(&chart);
        let at = |wanted: &str| {
            let found = marks.iter().find_map(|m| match m {
                Mark::Text { x, y, text, .. } if text == wanted => Some((*x, *y)),
                _ => None,
            });
            found.unwrap_or_else(|| panic!("no {wanted}"))
        };
        // The values stand under their categories, a row to each series.
        assert_eq!(at("1.1").0, at("Jan").0);
        assert_eq!(at("1.7").0, at("Feb").0);
        assert_eq!(at("1.1").1, at("1.3").1);
        assert!(at("Jan").1 < at("1.1").1 && at("1.1").1 < at("1.2").1);
    }
}
