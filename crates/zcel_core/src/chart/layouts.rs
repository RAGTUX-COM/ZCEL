//! Quick Layout: the arrangements of a chart's elements Excel offers for
//! its kind. What each shows is what Excel 365 gave a chart of the kind
//! (`Chart.ApplyLayout`), and a layout picked takes away what it does not
//! show: error bars, trendlines, drop lines and the rest.

use super::{
    AxisOptions, Chart, ChartElement, DataLabels, DataTable, Grouping, LabelPos, LegendPos,
    PlotKind, PlotLine, Source, TickMark, TitlePlace, TrendChoice, UpDownBars,
};

/// One of Quick Layout's layouts. An axis is written as what it has: `T`
/// a title, `G` gridlines, `g` minor ones, `o` tick marks outside, and `-`
/// for an axis that is not shown.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Layout {
    title: bool,
    legend: Option<LegendPos>,
    category: &'static str,
    value: &'static str,
    labels: Labels,
    table: bool,
    /// A bar chart's gap and overlap, a hundredth of a bar's width each.
    bars: Option<(u16, i8)>,
    /// A doughnut's hole, where the layout sets it.
    hole: Option<f32>,
    line: PlotLine,
    /// A linear trendline, and whether it says its equation and R².
    trend: Option<bool>,
}

/// The data labels of a layout.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Labels {
    None,
    Values,
    /// The values at a place, where the kind has it.
    ValuesAt(LabelPos),
    /// The values inside the ends of the last series.
    Last,
    /// Values and x values, or names.
    Both(Option<LabelPos>),
    Names,
    Shares,
    NamesAndShares,
}

const BASE: Layout = Layout {
    title: true,
    legend: Some(LegendPos::Bottom),
    category: "",
    value: "G",
    labels: Labels::None,
    table: false,
    bars: None,
    hole: None,
    line: PlotLine::None,
    trend: None,
};

const RIGHT: Option<LegendPos> = Some(LegendPos::Right);
const TOP: Option<LegendPos> = Some(LegendPos::Top);

#[rustfmt::skip]
const COLUMN: [Layout; 11] = [
    Layout { legend: RIGHT, bars: Some((150, 0)), ..BASE },
    Layout { legend: TOP, value: "-", labels: Labels::Values, bars: Some((150, -25)), ..BASE },
    Layout { bars: Some((75, -25)), ..BASE },
    Layout { title: false, value: "", labels: Labels::Values, bars: Some((75, 0)), ..BASE },
    Layout { legend: None, value: "TG", table: true, bars: Some((150, 0)), ..BASE },
    Layout { legend: None, value: "TG", bars: Some((150, 0)), ..BASE },
    Layout { title: false, legend: RIGHT, category: "T", value: "TGgo", bars: Some((300, 0)), ..BASE },
    Layout { legend: None, category: "T", value: "To", bars: Some((0, 0)), ..BASE },
    Layout { legend: RIGHT, category: "T", value: "TGo", bars: Some((150, 0)), ..BASE },
    Layout { legend: RIGHT, labels: Labels::Last, bars: Some((75, 40)), ..BASE },
    Layout { title: false, legend: RIGHT, category: "o", value: "Go", bars: Some((150, 0)), ..BASE },
];

/// Bars have no layout without gaps, and no title in the one with a table.
const BAR: [Layout; 10] = [
    COLUMN[0],
    COLUMN[1],
    COLUMN[2],
    COLUMN[3],
    Layout {
        value: "G",
        ..COLUMN[4]
    },
    COLUMN[5],
    COLUMN[6],
    COLUMN[8],
    COLUMN[9],
    COLUMN[10],
];

#[rustfmt::skip]
const STACKED_COLUMN: [Layout; 10] = [
    Layout { legend: RIGHT, bars: Some((55, 100)), ..BASE },
    Layout { legend: TOP, value: "-", labels: Labels::Values, bars: Some((95, 100)), ..BASE },
    Layout { bars: Some((75, 100)), ..BASE },
    Layout { title: false, value: "", labels: Labels::Values, bars: Some((75, 100)), ..BASE },
    Layout { legend: None, value: "TG", table: true, bars: Some((95, 100)), ..BASE },
    Layout { legend: None, category: "T", value: "TG", bars: Some((55, 100)), ..BASE },
    Layout { title: false, legend: RIGHT, category: "T", value: "TGgo", bars: Some((75, 100)), ..BASE },
    Layout { legend: RIGHT, category: "T", value: "TGo", line: PlotLine::Series, bars: Some((300, 100)), ..BASE },
    Layout { legend: RIGHT, labels: Labels::Last, bars: Some((300, 0)), ..BASE },
    Layout { title: false, legend: RIGHT, category: "o", value: "Go", bars: Some((150, 100)), ..BASE },
];

const STACKED_BAR: [Layout; 10] = {
    let mut all = STACKED_COLUMN;
    all[4].value = "G";
    all
};

#[rustfmt::skip]
const LINE: [Layout; 12] = [
    Layout { legend: RIGHT, value: "TG", ..BASE },
    Layout { legend: TOP, value: "-", labels: Labels::Values, ..BASE },
    BASE,
    Layout { title: false, value: "", ..BASE },
    Layout { legend: None, value: "TG", table: true, ..BASE },
    Layout { legend: None, value: "TG", ..BASE },
    Layout { title: false, legend: RIGHT, category: "T", value: "TGo", line: PlotLine::Drop, ..BASE },
    Layout { value: "-", labels: Labels::ValuesAt(LabelPos::Center), ..BASE },
    Layout { legend: RIGHT, labels: Labels::Values, ..BASE },
    Layout { legend: RIGHT, category: "T", value: "TGo", line: PlotLine::HighLow, ..BASE },
    Layout { title: false, legend: None, category: "-", value: "-", ..BASE },
    Layout { title: false, legend: RIGHT, category: "o", value: "Go", ..BASE },
];

#[rustfmt::skip]
const AREA: [Layout; 8] = [
    Layout { legend: RIGHT, value: "TG", ..BASE },
    Layout { legend: TOP, ..BASE },
    BASE,
    Layout { title: false, value: "", labels: Labels::Values, ..BASE },
    Layout { legend: None, table: true, ..BASE },
    Layout { legend: RIGHT, category: "T", value: "TGg", ..BASE },
    Layout { legend: RIGHT, line: PlotLine::Drop, ..BASE },
    Layout { title: false, legend: RIGHT, category: "o", value: "Go", ..BASE },
];

#[rustfmt::skip]
const PIE: [Layout; 7] = [
    Layout { legend: None, labels: Labels::NamesAndShares, hole: Some(0.5), ..BASE },
    Layout { legend: TOP, labels: Labels::Shares, hole: Some(0.5), ..BASE },
    Layout { title: false, hole: Some(0.5), ..BASE },
    Layout { title: false, legend: None, labels: Labels::Both(None), hole: Some(0.5), ..BASE },
    Layout { legend: None, labels: Labels::Names, hole: Some(0.5), ..BASE },
    Layout { legend: RIGHT, labels: Labels::Shares, hole: Some(0.5), ..BASE },
    Layout { title: false, legend: RIGHT, ..BASE },
];

const BESIDE: Labels = Labels::Both(Some(LabelPos::Right));

/// Scatter and bubble charts: the x axis stands for the categories'.
#[rustfmt::skip]
const SCATTER: [Layout; 11] = [
    Layout { legend: RIGHT, category: "T", value: "TG", ..BASE },
    Layout { legend: TOP, value: "-", labels: Labels::Both(None), ..BASE },
    Layout { title: false, legend: RIGHT, category: "TGgo", value: "TGgo", trend: Some(false), ..BASE },
    Layout { title: false, value: "", ..BASE },
    Layout { legend: RIGHT, category: "To", value: "TGo", labels: BESIDE, ..BASE },
    Layout { legend: RIGHT, category: "T", value: "TG", ..BASE },
    Layout { legend: RIGHT, category: "Go", value: "Go", labels: BESIDE, ..BASE },
    Layout { category: "G", ..BASE },
    Layout { legend: RIGHT, category: "To", value: "TGgo", trend: Some(true), ..BASE },
    Layout { title: false, legend: RIGHT, category: "TGgo", value: "TGgo", ..BASE },
    Layout { title: false, legend: RIGHT, category: "o", value: "Go", ..BASE },
];

#[rustfmt::skip]
const RADAR: [Layout; 4] = [
    Layout { legend: RIGHT, ..BASE },
    Layout { legend: TOP, labels: Labels::Values, ..BASE },
    Layout { legend: TOP, value: "Gg", labels: Labels::Values, ..BASE },
    Layout { title: false, legend: RIGHT, value: "Go", ..BASE },
];

#[rustfmt::skip]
const STOCK: [Layout; 7] = [
    Layout { legend: None, ..BASE },
    Layout { title: false, legend: None, value: "", labels: Labels::ValuesAt(LabelPos::Right), ..BASE },
    Layout { legend: None, ..BASE },
    Layout { legend: None, table: true, ..BASE },
    Layout { title: false, legend: None, category: "T", value: "TGg", ..BASE },
    Layout { legend: None, category: "T", value: "TG", ..BASE },
    Layout { title: false, legend: RIGHT, category: "o", value: "Go", ..BASE },
];

#[rustfmt::skip]
const SURFACE: [Layout; 5] = [
    Layout { legend: RIGHT, category: "T", value: "TG", ..BASE },
    Layout { legend: TOP, value: "-", ..BASE },
    Layout { legend: TOP, ..BASE },
    Layout { legend: RIGHT, category: "G", ..BASE },
    Layout { title: false, legend: RIGHT, category: "o", value: "Go", ..BASE },
];

impl Chart {
    /// Excel's layouts for the chart's kind; a combination has those of
    /// columns.
    fn layouts(&self) -> &'static [Layout] {
        let Some(first) = self.plots.first() else {
            return &[];
        };
        if self.is_combo() {
            return &COLUMN;
        }
        if self.plots.iter().any(|p| p.kind == PlotKind::Stock) {
            return &STOCK;
        }
        match first.kind {
            PlotKind::Bar {
                horizontal,
                grouping,
                ..
            } => match (horizontal, grouping) {
                (false, Grouping::Standard) => &COLUMN,
                (true, Grouping::Standard) => &BAR,
                (false, _) => &STACKED_COLUMN,
                (true, _) => &STACKED_BAR,
            },
            PlotKind::Line { .. } => &LINE,
            PlotKind::Area { .. } => &AREA,
            PlotKind::Pie { .. } => &PIE,
            PlotKind::Scatter { .. } | PlotKind::Bubble { .. } => &SCATTER,
            PlotKind::Radar { .. } => &RADAR,
            PlotKind::Surface { .. } => &SURFACE,
            PlotKind::Stock => &STOCK,
            PlotKind::Extended(_) | PlotKind::Other(_) => &[],
        }
    }

    /// How many layouts Quick Layout has for the chart.
    pub fn layout_count(&self) -> usize {
        self.layouts().len()
    }

    /// What layout `n` (from 1) shows, to tell it from the others: all but
    /// the axes and their major gridlines, which most have.
    pub fn layout_shows(&self, n: usize) -> Vec<&'static str> {
        let Some(layout) = n.checked_sub(1).and_then(|n| self.layouts().get(n)) else {
            return Vec::new();
        };
        let axes = self.has_axes();
        let has = |c: char| axes && (layout.category.contains(c) || layout.value.contains(c));
        [
            (layout.title, "Chart Title"),
            (has('T'), "Axis Titles"),
            (layout.legend == RIGHT, "Legend (Right)"),
            (layout.legend == TOP, "Legend (Top)"),
            (layout.legend == Some(LegendPos::Bottom), "Legend (Bottom)"),
            (layout.labels != Labels::None, "Data Labels"),
            (layout.table, "Data Table"),
            (has('g'), "Minor Gridlines"),
            (layout.trend.is_some(), "Trendline"),
            (layout.line == PlotLine::Drop, "Drop Lines"),
            (layout.line == PlotLine::HighLow, "High-Low Lines"),
            (layout.line == PlotLine::Series, "Series Lines"),
        ]
        .into_iter()
        .filter_map(|(shown, name)| shown.then_some(name))
        .collect()
    }

    /// Arranges the chart as layout `n` (from 1) of its kind does; `false`
    /// if there is none.
    pub fn apply_layout(&mut self, n: usize) -> bool {
        let Some(&layout) = n.checked_sub(1).and_then(|n| self.layouts().get(n)) else {
            return false;
        };
        self.pick_element(ChartElement::Title(
            layout.title.then_some(TitlePlace::Above),
        ));
        self.legend = layout.legend;
        self.data_table = layout.table.then_some(DataTable { keys: true });
        if self.has_axes() {
            lay_axis(&mut self.category_axis, layout.category);
            lay_axis(&mut self.value_axis, layout.value);
            // The other value axis goes with the first, and stays else.
            if self.has_secondary_axis() && layout.value == "-" {
                self.secondary_value_axis.deleted = true;
            }
        }
        // A stock chart is its lines and bars.
        if !self.plots.iter().any(|p| p.kind == PlotKind::Stock) {
            self.pick_element(ChartElement::Lines(layout.line));
            for plot in &mut self.plots {
                plot.lines.up_down = None::<UpDownBars>;
            }
        }
        let count = self.all_series().count();
        let mut place = 0;
        for plot in &mut self.plots {
            match &mut plot.kind {
                PlotKind::Bar { gap, overlap, .. } => {
                    if let Some((g, o)) = layout.bars {
                        (*gap, *overlap) = (f32::from(g) / 100., f32::from(o) / 100.);
                    }
                }
                PlotKind::Pie { hole, .. } if *hole > 0. => *hole = layout.hole.unwrap_or(*hole),
                _ => {}
            }
            for s in &mut plot.series {
                place += 1;
                let labels = labels(layout.labels, &plot.kind, place == count);
                s.set_labels(labels);
                s.set_error_bars(Vec::new());
                s.set_trendlines(
                    layout
                        .trend
                        .map(|says| {
                            let mut line = TrendChoice::Linear.trendline();
                            (line.equation, line.r_squared) = (says, says);
                            line
                        })
                        .into_iter()
                        .collect(),
                );
            }
        }
        true
    }
}

fn lay_axis(axis: &mut AxisOptions, has: &str) {
    axis.deleted = has == "-";
    axis.gridlines = has.contains('G');
    axis.minor_gridlines = has.contains('g');
    axis.ticks = Some(if has.contains('o') {
        TickMark::Outside
    } else {
        TickMark::None
    });
    if !has.contains('T') {
        axis.title = None;
    } else if axis.title.is_none() {
        axis.title = Some(Source::text(super::elements::AXIS_TITLE));
    }
}

fn labels(choice: Labels, kind: &PlotKind, last: bool) -> Option<DataLabels> {
    let mut out = DataLabels::default();
    let mut position = None;
    match choice {
        Labels::None => return None,
        Labels::Last if !last => return None,
        Labels::Values => out.value = true,
        Labels::ValuesAt(pos) => (out.value, position) = (true, Some(pos)),
        Labels::Last => (out.value, position) = (true, Some(LabelPos::InsideEnd)),
        Labels::Both(pos) => (out.value, out.category, position) = (true, true, pos),
        Labels::Names => out.category = true,
        Labels::Shares => out.percent = true,
        Labels::NamesAndShares => (out.category, out.percent) = (true, true),
    }
    out.position = position.filter(|p| super::decor::label_position(kind, Some(*p)) == *p);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{ChartForm, ErrorChoice};
    use crate::{Book, CellRange, CellRef};

    fn chart(form: ChartForm) -> Chart {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (r, row) in [
            "M N S W",
            "Jan 1 2 3",
            "Feb 3 4 5",
            "Mar 5 6 7",
            "Apr 7 8 9",
        ]
        .iter()
        .enumerate()
        {
            for (c, text) in row.split(' ').enumerate() {
                book.set_input(sheet, CellRef::new(r as u32, c as u32), text)
                    .unwrap();
            }
        }
        let all = CellRange::new(CellRef::new(0, 0), CellRef::new(4, 3));
        book.chart_from_range(sheet, all, form).unwrap()
    }

    #[test]
    fn each_kind_has_as_many_layouts_as_excel() {
        for (form, count) in [
            (ChartForm::ClusteredColumn, 11),
            (ChartForm::StackedColumn, 10),
            (ChartForm::ClusteredBar, 10),
            (ChartForm::Line, 12),
            (ChartForm::Area, 8),
            (ChartForm::Doughnut, 7),
            (ChartForm::Scatter, 11),
            (ChartForm::Radar, 4),
            (ChartForm::HighLowClose, 7),
            (ChartForm::Contour, 5),
        ] {
            let mut c = chart(form);
            assert_eq!(c.layout_count(), count, "{form:?}");
            for n in 1..=count {
                assert!(c.apply_layout(n));
                assert_eq!(c.form(), Some(form), "layout {n}");
                assert!(c.layout_shows(n).contains(&"Chart Title") != c.auto_title_deleted);
            }
            assert!(!c.apply_layout(count + 1) && !c.apply_layout(0));
        }
    }

    #[test]
    fn a_layout_takes_away_what_it_does_not_show() {
        let mut c = chart(ChartForm::Line);
        c.set_title("Mine");
        for element in [
            ChartElement::ErrorBars(Some(ErrorChoice::Percentage)),
            ChartElement::Lines(PlotLine::Drop),
            ChartElement::UpDownBars(true),
        ] {
            assert!(c.pick_element(element));
        }
        assert!(c.add_trendline(0, TrendChoice::Linear));
        assert!(c.apply_layout(3));
        assert_eq!(c.title_input(), "Mine");
        assert_eq!(c.plots[0].lines, Default::default());
        assert!(c.all_series().all(|s| s.error_bars().next().is_none()));
        assert!(c.all_series().all(|s| s.trendlines().is_empty()));
    }

    #[test]
    fn a_clustered_layout_labels_the_last_series_only() {
        let mut c = chart(ChartForm::ClusteredColumn);
        assert!(c.apply_layout(10));
        let labelled: Vec<bool> = c.all_series().map(|s| s.labels().is_some()).collect();
        assert_eq!(labelled, [false, false, true]);
        assert!(matches!(c.plots[0].kind, PlotKind::Bar { overlap, .. } if overlap == 0.4));
    }
}
