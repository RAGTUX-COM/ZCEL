//! The elements of a chart that Add Chart Element shows and hides: axes,
//! titles, gridlines, the legend, the data table, data labels, error bars,
//! trendlines, and the lines and bars a chart draws between its series.

use super::decor::label_position;
use super::parts::Part;
use super::{
    AxisPart, Chart, ChartForm, DataLabels, DataTable, ErrorAmount, ErrorBars, Grouping, LabelPos,
    LegendPos, Plot, PlotKind, Series, Source, TrendKind, Trendline, UpDownBars,
};

/// An element as the menu names it: one shown or not, or one of the
/// choices of an element that has several.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartElement {
    /// Shown or not, each on its own.
    Axis(AxisPart),
    AxisTitle(AxisPart),
    Gridlines(AxisPart),
    MinorGridlines(AxisPart),
    /// The chart's title, or none.
    Title(Option<TitlePlace>),
    /// Data labels on every series, or none.
    DataLabels(Option<LabelChoice>),
    /// Error bars on every series, or none.
    ErrorBars(Option<ErrorChoice>),
    /// One more trendline on the only series, or none on any.
    Trendline(Option<TrendChoice>),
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
    /// From each bar of a stack to the next stack's.
    Series,
}

/// Where a chart's title is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitlePlace {
    Above,
    /// Over the plot, which takes the room it had.
    Overlay,
}

/// The choices of Add Chart Element > Data Labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelChoice {
    /// Where the kind has them, for one that has no other places.
    Shown,
    At(LabelPos),
    /// In boxes that point at the points, naming their categories too.
    Callout,
}

/// The choices of Add Chart Element > Error Bars.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorChoice {
    StandardError,
    /// Of 5%.
    Percentage,
    /// Of one standard deviation.
    StandardDeviation,
}

/// The choices of Add Chart Element > Trendline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrendChoice {
    Linear,
    Exponential,
    /// Linear, two periods on from the last point.
    LinearForecast,
    /// Over two periods.
    MovingAverage,
}

/// The elements listed by the Chart Elements button beside a chart, each
/// shown or taken away whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartPart {
    Axes,
    AxisTitles,
    Title,
    DataLabels,
    DataTable,
    ErrorBars,
    Gridlines,
    Legend,
    Trendline,
    UpDownBars,
}

impl ChartPart {
    pub const ALL: [Self; 10] = [
        Self::Axes,
        Self::AxisTitles,
        Self::Title,
        Self::DataLabels,
        Self::DataTable,
        Self::ErrorBars,
        Self::Gridlines,
        Self::Legend,
        Self::Trendline,
        Self::UpDownBars,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Axes => "Axes",
            Self::AxisTitles => "Axis Titles",
            Self::Title => "Chart Title",
            Self::DataLabels => "Data Labels",
            Self::DataTable => "Data Table",
            Self::ErrorBars => "Error Bars",
            Self::Gridlines => "Gridlines",
            Self::Legend => "Legend",
            Self::Trendline => "Trendline",
            Self::UpDownBars => "Up/Down Bars",
        }
    }

    /// The element given to a chart without the part, or for one of
    /// several (axes and their lines and titles) one of them.
    fn element(self) -> ChartElement {
        match self {
            Self::Axes => ChartElement::Axis(AxisPart::Value),
            Self::AxisTitles => ChartElement::AxisTitle(AxisPart::Value),
            Self::Title => ChartElement::Title(Some(TitlePlace::Above)),
            Self::DataLabels => ChartElement::DataLabels(Some(LabelChoice::Shown)),
            Self::DataTable => ChartElement::DataTable(Some(DataTable { keys: true })),
            Self::ErrorBars => ChartElement::ErrorBars(Some(ErrorChoice::StandardError)),
            Self::Gridlines => ChartElement::Gridlines(AxisPart::Value),
            Self::Legend => ChartElement::Legend(Some(LegendPos::Right)),
            Self::Trendline => ChartElement::Trendline(Some(TrendChoice::Linear)),
            Self::UpDownBars => ChartElement::UpDownBars(true),
        }
    }
}

impl ErrorChoice {
    fn amount(self) -> ErrorAmount {
        match self {
            Self::StandardError => ErrorAmount::StdErr,
            Self::Percentage => ErrorAmount::Percent(5.),
            Self::StandardDeviation => ErrorAmount::StdDev(1.),
        }
    }
}

impl TrendChoice {
    pub(super) fn trendline(self) -> Trendline {
        Trendline {
            kind: match self {
                Self::Linear | Self::LinearForecast => TrendKind::Linear,
                Self::Exponential => TrendKind::Exponential,
                Self::MovingAverage => TrendKind::MovingAverage(2),
            },
            forward: if self == Self::LinearForecast { 2. } else { 0. },
            // As Excel's new ones are drawn.
            width: Some(1.5),
            dashed: true,
            ..Trendline::default()
        }
    }
}

impl Series {
    /// Its data labels, if any are shown.
    pub fn labels(&self) -> Option<&DataLabels> {
        self.detail.labels.as_ref().filter(|l| l.shows())
    }

    /// Its trendlines, those its kind cannot have left out.
    pub fn trendlines(&self) -> &[Trendline] {
        let shown = self.extras.trendlines as usize;
        &self.detail.trendlines[..shown.min(self.detail.trendlines.len())]
    }

    /// Its error bars, those its kind cannot have left out.
    pub fn error_bars(&self) -> impl Iterator<Item = &ErrorBars> {
        let (mut along_values, mut along_x) = (0, 0);
        self.detail.error_bars.iter().filter(move |e| {
            let (seen, allowed) = if e.along_x {
                (&mut along_x, self.extras.x_error_bars)
            } else {
                (&mut along_values, self.extras.error_bars)
            };
            *seen += 1;
            *seen <= allowed
        })
    }

    /// Gives the series `labels`, or takes them away.
    pub fn set_labels(&mut self, labels: Option<DataLabels>) {
        self.extras.labels = labels.is_some();
        self.detail.labels = labels;
    }

    pub fn set_trendlines(&mut self, lines: Vec<Trendline>) {
        self.extras.trendlines = lines.len() as u32;
        self.detail.trendlines = lines;
    }

    pub fn set_error_bars(&mut self, bars: Vec<ErrorBars>) {
        let along_x = bars.iter().filter(|e| e.along_x).count() as u32;
        self.extras.x_error_bars = along_x;
        self.extras.error_bars = bars.len() as u32 - along_x;
        self.detail.error_bars = bars;
    }
}

/// Whether `test` holds for the form of `plot`.
fn form_has(plot: &Plot, test: fn(ChartForm) -> bool) -> bool {
    ChartForm::of(plot).is_some_and(test)
}

fn is_stack(plot: &Plot) -> bool {
    matches!(plot.kind, PlotKind::Bar { grouping, .. } if grouping != Grouping::Standard)
}

impl ChartElement {
    /// Whether picking it shows or hides it, rather than choosing it among
    /// others.
    pub fn is_toggle(self) -> bool {
        matches!(
            self,
            Self::Axis(_) | Self::AxisTitle(_) | Self::Gridlines(_) | Self::MinorGridlines(_)
        )
    }
}

/// What Excel names a title that says nothing yet.
pub(super) const CHART_TITLE: &str = "Chart Title";
pub(super) const AXIS_TITLE: &str = "Axis Title";

/// The style Excel makes lines with markers in, whose new up/down bars
/// have a gap of their own, in bars' widths.
const MARKED_LINES: (u32, f32) = (332, 2.19);

impl Chart {
    /// Where the labels of the series of `index` can be, as Excel lists
    /// the places, and where they are.
    pub fn label_places(&self, index: u32) -> (Vec<LabelPos>, Option<LabelPos>) {
        use LabelPos::{
            Above, Below, BestFit, Center, InsideBase, InsideEnd, Left, OutsideEnd, Right,
        };
        let Some((plot, at)) = self.series_at(index) else {
            return (Vec::new(), None);
        };
        let plot = &self.plots[plot];
        let places = [
            Center, Left, Right, Above, Below, InsideEnd, InsideBase, OutsideEnd, BestFit,
        ]
        .into_iter()
        .filter(|p| label_position(&plot.kind, Some(*p)) == *p)
        .collect::<Vec<_>>();
        // A kind with one place has none to choose.
        if places.len() < 2 {
            return (Vec::new(), None);
        }
        let given = plot.series[at].labels().and_then(|l| l.position);
        (places, Some(label_position(&plot.kind, given)))
    }

    /// Whether a title that says nothing of its own shows a series' name:
    /// the only series', or the first of a pie's, if it has one. The
    /// others' says `CHART_TITLE`, as do the kinds Excel 2016 brought.
    pub fn takes_series_name(&self) -> bool {
        let pie = matches!(
            self.plots.as_slice(),
            [Plot { kind: PlotKind::Pie { hole, .. }, .. }] if *hole <= 0.
        );
        let mut series = self.all_series();
        super::extended::of(self).is_none()
            && series.next().is_some_and(|s| s.name.is_some())
            && (pie || series.next().is_none())
    }

    /// Whether the chart shows a series' name for want of a title, which
    /// a file without one leaves to the only series there is.
    pub(super) fn named_by_series(&self) -> bool {
        self.title.is_none()
            && !self.auto_title_deleted
            && (self.takes_series_name()
                || (super::extended::of(self).is_none() && self.all_series().count() == 1))
    }

    /// Whether the title is the one Excel gives a chart by itself: a
    /// series' name, or `CHART_TITLE`.
    pub fn has_automatic_title(&self) -> bool {
        !self.auto_title_deleted
            && match &self.title {
                None => self.takes_series_name(),
                Some(title) => {
                    title.formula.is_none()
                        && title.input() == CHART_TITLE
                        && !self.takes_series_name()
                }
            }
    }

    /// Gives the chart the title Excel gives it by itself.
    pub(super) fn title_itself(&mut self) {
        self.title = (!self.takes_series_name()).then(|| Source::text(CHART_TITLE));
    }

    /// Makes a change to the chart's series after which a title that is
    /// automatic says what it does for those there are then.
    pub(super) fn keeping_title<T>(&mut self, change: impl FnOnce(&mut Self) -> T) -> T {
        let automatic = self.has_automatic_title();
        let out = change(self);
        if automatic && !self.auto_title_deleted {
            self.title_itself();
        }
        out
    }

    /// Whether what blank cells are drawn as shows in charts of the kind:
    /// in lines and areas.
    pub fn draws_blanks(&self) -> bool {
        self.plots
            .iter()
            .any(|p| p.kind.is_lined() || matches!(p.kind, PlotKind::Area { .. }))
    }

    /// Whether the chart's kind can have the element.
    pub fn takes_element(&self, element: ChartElement) -> bool {
        if let Some(kind) = super::extended::of(self) {
            return match element {
                ChartElement::Title(_)
                | ChartElement::Legend(_)
                | ChartElement::DataLabels(None | Some(LabelChoice::Shown)) => true,
                ChartElement::Axis(AxisPart::Value)
                | ChartElement::AxisTitle(AxisPart::Value)
                | ChartElement::Gridlines(AxisPart::Value)
                | ChartElement::MinorGridlines(AxisPart::Value)
                | ChartElement::Gridlines(AxisPart::Category) => kind.has_value_axis(),
                ChartElement::Axis(AxisPart::Category)
                | ChartElement::AxisTitle(AxisPart::Category) => kind.has_category_axis(),
                _ => false,
            };
        }
        // A chart in three dimensions has labels, but only a pie places
        // for them, and none of what stands between or beside points.
        let taken = match element {
            ChartElement::DataLabels(Some(LabelChoice::At(_))) => self
                .plots
                .iter()
                .all(|p| matches!(p.kind, PlotKind::Pie { .. })),
            ChartElement::ErrorBars(_)
            | ChartElement::Trendline(_)
            | ChartElement::DataTable(_)
            | ChartElement::Lines(_)
            | ChartElement::UpDownBars(_) => false,
            _ => true,
        };
        if self.view.is_some() && !taken {
            return false;
        }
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
            | ChartElement::Gridlines(part)
            | ChartElement::MinorGridlines(part) => {
                let first = matches!(part, AxisPart::Category | AxisPart::Value);
                square && (first || self.has_secondary_axis())
            }
            ChartElement::DataLabels(None | Some(LabelChoice::Shown)) => self
                .plots
                .iter()
                .any(|p| !matches!(p.kind, PlotKind::Surface { .. } | PlotKind::Other(_))),
            ChartElement::DataLabels(Some(LabelChoice::Callout)) => {
                self.view.is_none()
                    && self.takes_element(ChartElement::DataLabels(Some(LabelChoice::Shown)))
            }
            ChartElement::DataLabels(Some(LabelChoice::At(pos))) => self
                .plots
                .iter()
                .any(|p| label_position(&p.kind, Some(pos)) == pos && has_places(&p.kind)),
            ChartElement::ErrorBars(_) => self
                .plots
                .iter()
                .any(|p| form_has(p, ChartForm::has_error_bars)),
            ChartElement::Trendline(_) => self
                .plots
                .iter()
                .any(|p| form_has(p, ChartForm::has_trendlines)),
            ChartElement::DataTable(_) => {
                square && !self.plots.iter().any(|p| p.kind.has_x_values())
            }
            ChartElement::Lines(PlotLine::HighLow) | ChartElement::UpDownBars(_) => between(),
            ChartElement::Lines(PlotLine::Series) => self.plots.iter().any(is_stack),
            ChartElement::Lines(PlotLine::None) => {
                self.takes_element(ChartElement::Lines(PlotLine::Drop))
                    || self.takes_element(ChartElement::Lines(PlotLine::Series))
            }
            ChartElement::Lines(PlotLine::Drop) => self.plots.iter().any(|p| {
                matches!(
                    p.kind,
                    PlotKind::Line { .. } | PlotKind::Area { .. } | PlotKind::Stock
                )
            }),
        }
    }

    /// Whether the chart shows the element, or has made that choice.
    pub fn shows_element(&self, element: ChartElement) -> bool {
        let titled = || self.title.is_some() || self.named_by_series();
        let drop = || self.plots.iter().any(|p| p.lines.drop);
        let high_low = || self.plots.iter().any(|p| p.lines.high_low);
        let series_lines = || self.plots.iter().any(|p| p.lines.series);
        // Whether every series has labels at `pos`, or any has at all.
        let labelled = |pos: Option<LabelPos>| {
            let mut all = self
                .plots
                .iter()
                .flat_map(|p| p.series.iter().map(move |s| (p, s.labels())));
            match pos {
                None => all.any(|(_, l)| l.is_some()),
                Some(pos) => {
                    self.all_series().next().is_some()
                        && all.all(|(p, l)| {
                            l.is_some_and(|l| label_position(&p.kind, l.position) == pos)
                        })
                }
            }
        };
        match element {
            ChartElement::Axis(part) => !self.axis(part).deleted,
            ChartElement::AxisTitle(part) => self.axis(part).title.is_some(),
            ChartElement::Gridlines(part) => self.axis(part).gridlines,
            ChartElement::MinorGridlines(part) => self.axis(part).minor_gridlines,
            ChartElement::Title(place) => {
                let now = titled().then_some(if self.title_overlay {
                    TitlePlace::Overlay
                } else {
                    TitlePlace::Above
                });
                now == place
            }
            ChartElement::DataLabels(None) => !labelled(None),
            ChartElement::DataLabels(Some(LabelChoice::Shown)) => labelled(None),
            ChartElement::DataLabels(Some(LabelChoice::Callout)) => {
                let mut all = self.all_series();
                all.next().is_some()
                    && (self.all_series()).all(|s| s.labels().is_some_and(|l| l.callout))
            }
            ChartElement::DataLabels(Some(LabelChoice::At(pos))) => labelled(Some(pos)),
            ChartElement::ErrorBars(choice) => {
                let mut all = self.all_series().flat_map(Series::error_bars).peekable();
                match choice {
                    None => all.peek().is_none(),
                    Some(choice) => {
                        all.peek().is_some() && all.all(|e| e.amount == choice.amount())
                    }
                }
            }
            // Each picked is one more, so none is the only choice made.
            ChartElement::Trendline(choice) => {
                choice.is_none() && self.all_series().all(|s| s.trendlines().is_empty())
            }
            ChartElement::Legend(pos) => self.legend == pos,
            ChartElement::DataTable(table) => self.data_table == table,
            ChartElement::Lines(PlotLine::None) => !drop() && !high_low() && !series_lines(),
            ChartElement::Lines(PlotLine::Drop) => drop(),
            ChartElement::Lines(PlotLine::HighLow) => high_low(),
            ChartElement::Lines(PlotLine::Series) => series_lines(),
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
                // As Excel does, wherever it was before it was taken away.
                if part == AxisPart::SecondaryCategory && !axis.deleted {
                    axis.crosses = super::Crossing::Max;
                }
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
            ChartElement::MinorGridlines(part) => {
                let axis = self.axis_mut(part);
                axis.minor_gridlines = !axis.minor_gridlines;
            }
            ChartElement::Title(None) => {
                self.title = None;
                self.title_overlay = false;
                self.auto_title_deleted = true;
            }
            ChartElement::Title(Some(place)) => {
                self.auto_title_deleted = false;
                self.title_overlay = place == TitlePlace::Overlay;
                // A place picked is where it goes, wherever it was put.
                self.set_place(Part::Title, None);
                // The only series' name is the title by itself.
                if self.title.is_none() && !self.takes_series_name() {
                    self.title = Some(Source::text(CHART_TITLE));
                }
            }
            ChartElement::Legend(pos) => {
                self.legend = pos;
                // One put back later has all its entries, as in Excel.
                if pos.is_none() {
                    self.legend_hidden.clear();
                }
                self.set_place(Part::Legend, None);
            }
            ChartElement::DataTable(table) => self.data_table = table,
            ChartElement::DataLabels(choice) => {
                for plot in &mut self.plots {
                    if matches!(plot.kind, PlotKind::Surface { .. } | PlotKind::Other(_)) {
                        continue;
                    }
                    // A treemap's rectangles are named.
                    let named =
                        matches!(&plot.kind, PlotKind::Extended(kind) if kind.is_hierarchy());
                    if choice == Some(LabelChoice::Callout) {
                        let pie = matches!(plot.kind, PlotKind::Pie { .. });
                        let ring = matches!(plot.kind, PlotKind::Pie { hole, .. } if hole > 0.);
                        for s in &mut plot.series {
                            // Those there stay where they are.
                            let labels = s.labels().cloned().unwrap_or(DataLabels {
                                value: !pie,
                                percent: pie,
                                position: (pie && !ring).then_some(LabelPos::OutsideEnd),
                                ..DataLabels::default()
                            });
                            s.set_labels(Some(DataLabels {
                                category: true,
                                callout: true,
                                ..labels
                            }));
                        }
                        continue;
                    }
                    for s in &mut plot.series {
                        let labels = choice.map(|choice| DataLabels {
                            position: match choice {
                                LabelChoice::At(pos)
                                    if label_position(&plot.kind, Some(pos)) == pos =>
                                {
                                    Some(pos)
                                }
                                _ => None,
                            },
                            // What they say stays when they move.
                            ..s.labels().cloned().unwrap_or(DataLabels {
                                value: !named,
                                category: named,
                                ..DataLabels::default()
                            })
                        });
                        s.set_labels(labels);
                    }
                }
            }
            ChartElement::ErrorBars(choice) => {
                for plot in &mut self.plots {
                    if !form_has(plot, ChartForm::has_error_bars) {
                        continue;
                    }
                    let both = plot.kind.has_x_values();
                    for s in &mut plot.series {
                        let bars = |along_x: bool| {
                            choice.map(|choice| ErrorBars {
                                along_x,
                                plus: true,
                                minus: true,
                                amount: choice.amount(),
                                no_end_cap: false,
                                color: Some(ErrorBars::COLOR),
                                width: Some(0.75),
                            })
                        };
                        let along_x = if both { bars(true) } else { None };
                        s.set_error_bars(along_x.into_iter().chain(bars(false)).collect());
                    }
                }
            }
            ChartElement::Trendline(None) => {
                for s in self.plots.iter_mut().flat_map(|p| &mut p.series) {
                    s.set_trendlines(Vec::new());
                }
            }
            // Which of several it is of has to be said.
            ChartElement::Trendline(Some(choice)) => {
                return self.all_series().count() == 1 && self.add_trendline(0, choice);
            }
            ChartElement::Lines(line) => {
                for plot in &mut self.plots {
                    let lined = matches!(plot.kind, PlotKind::Line { .. } | PlotKind::Stock);
                    let area = matches!(plot.kind, PlotKind::Area { .. });
                    plot.lines.drop = line == PlotLine::Drop && (lined || area);
                    plot.lines.high_low =
                        line == PlotLine::HighLow && lined && plot.series.len() > 1;
                    plot.lines.series = line == PlotLine::Series && is_stack(plot);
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

    /// Whether the chart's kind can have `part`.
    pub fn takes_part(&self, part: ChartPart) -> bool {
        self.takes_element(part.element())
    }

    /// Whether the chart shows any of `part`.
    pub fn shows_part(&self, part: ChartPart) -> bool {
        let none = match part {
            ChartPart::Axes => return self.any_axis(|a| !a.deleted),
            ChartPart::AxisTitles => return self.any_axis(|a| a.title.is_some()),
            ChartPart::Gridlines => return self.any_axis(|a| a.gridlines || a.minor_gridlines),
            ChartPart::Title => ChartElement::Title(None),
            ChartPart::DataLabels => ChartElement::DataLabels(None),
            ChartPart::DataTable => ChartElement::DataTable(None),
            ChartPart::ErrorBars => ChartElement::ErrorBars(None),
            ChartPart::Legend => ChartElement::Legend(None),
            ChartPart::Trendline => ChartElement::Trendline(None),
            ChartPart::UpDownBars => ChartElement::UpDownBars(false),
        };
        !self.shows_element(none)
    }

    fn any_axis(&self, test: impl Fn(&super::AxisOptions) -> bool) -> bool {
        let used = if self.has_secondary_axis() { 4 } else { 2 };
        self.has_axes() && self.axes().into_iter().take(used).any(test)
    }

    /// Takes `part` away where the chart has any of it, and gives it the
    /// usual one where not; `false` if its kind cannot have it, or which
    /// series it is of has to be said.
    pub fn toggle_part(&mut self, part: ChartPart) -> bool {
        if !self.takes_part(part) {
            return false;
        }
        let shown = self.shows_part(part);
        let axes = [
            &mut self.category_axis,
            &mut self.value_axis,
            &mut self.secondary_value_axis,
            &mut self.secondary_category_axis,
        ];
        let element = match part {
            ChartPart::Axes if shown => {
                axes.into_iter().for_each(|a| a.deleted = true);
                return true;
            }
            ChartPart::AxisTitles if shown => {
                axes.into_iter().for_each(|a| a.title = None);
                return true;
            }
            ChartPart::Gridlines if shown => {
                for a in axes {
                    (a.gridlines, a.minor_gridlines) = (false, false);
                }
                return true;
            }
            ChartPart::Axes => {
                self.category_axis.deleted = false;
                part.element()
            }
            ChartPart::AxisTitles => {
                self.category_axis.title = Some(Source::text(AXIS_TITLE));
                part.element()
            }
            ChartPart::Title if shown => ChartElement::Title(None),
            ChartPart::DataLabels if shown => ChartElement::DataLabels(None),
            ChartPart::DataTable if shown => ChartElement::DataTable(None),
            ChartPart::ErrorBars if shown => ChartElement::ErrorBars(None),
            ChartPart::Legend if shown => ChartElement::Legend(None),
            ChartPart::Trendline if shown => ChartElement::Trendline(None),
            ChartPart::UpDownBars if shown => ChartElement::UpDownBars(false),
            _ => part.element(),
        };
        self.pick_element(element)
    }

    /// Gives series `n` one more trendline, if its kind can have them.
    pub fn add_trendline(&mut self, n: usize, choice: TrendChoice) -> bool {
        let mut at = n;
        for plot in &mut self.plots {
            if at >= plot.series.len() {
                at -= plot.series.len();
                continue;
            }
            if !form_has(plot, ChartForm::has_trendlines) {
                return false;
            }
            let s = &mut plot.series[at];
            let mut lines = s.trendlines().to_vec();
            lines.push(choice.trendline());
            s.set_trendlines(lines);
            return true;
        }
        false
    }

    /// The series a trendline can be added to: their places among all.
    pub fn trend_series(&self) -> Vec<usize> {
        let able = self.plots.iter().flat_map(|p| {
            std::iter::repeat_n(form_has(p, ChartForm::has_trendlines), p.series.len())
        });
        able.enumerate()
            .filter(|(_, a)| *a)
            .map(|(n, _)| n)
            .collect()
    }
}

/// Whether the labels of a plot of `kind` can be put in different places.
fn has_places(kind: &PlotKind) -> bool {
    label_position(kind, Some(LabelPos::Center)) != label_position(kind, None)
        || label_position(kind, Some(LabelPos::InsideEnd)) == LabelPos::InsideEnd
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
            ChartElement::MinorGridlines(AxisPart::Value),
        ] {
            let shown = c.shows_element(toggle);
            assert!(c.pick_element(toggle));
            assert_eq!(c.shows_element(toggle), !shown, "{toggle:?}");
        }
        assert_eq!(c.value_axis.title.as_ref().unwrap().input(), "Axis Title");
        for choice in [
            ChartElement::Title(None),
            ChartElement::Title(Some(TitlePlace::Above)),
            ChartElement::Title(Some(TitlePlace::Overlay)),
            ChartElement::Legend(Some(LegendPos::Left)),
            ChartElement::DataTable(Some(DataTable { keys: true })),
            ChartElement::Lines(PlotLine::Drop),
            ChartElement::Lines(PlotLine::HighLow),
            ChartElement::UpDownBars(true),
            ChartElement::Lines(PlotLine::None),
            ChartElement::UpDownBars(false),
            ChartElement::DataLabels(Some(LabelChoice::At(LabelPos::Above))),
            ChartElement::DataLabels(None),
            ChartElement::ErrorBars(Some(ErrorChoice::Percentage)),
            ChartElement::ErrorBars(None),
            ChartElement::Title(None),
        ] {
            assert!(!c.shows_element(choice), "{choice:?}");
            assert!(c.pick_element(choice));
            assert!(c.shows_element(choice), "{choice:?}");
            assert!(!c.pick_element(choice), "already so");
        }
        assert!(c.auto_title_deleted);
    }

    #[test]
    fn a_new_chart_has_the_title_excel_gives_it() {
        // Two named series: words of Excel's, but for a pie.
        for (kind, own) in [
            (ChartType::Column, false),
            (ChartType::Line, false),
            (ChartType::Scatter, false),
            (ChartType::Pie, true),
            (ChartType::Radar, false),
        ] {
            let mut c = chart(kind);
            let title = |c: &Chart| c.title.as_ref().map(Source::input);
            assert_eq!(title(&c).is_none(), own, "{kind:?}");
            assert!(c.has_automatic_title() && !c.auto_title_deleted);
            // One left gives it its name, and takes it back with it.
            if !own {
                let kept = c.clone();
                assert!(c.remove_series(1));
                assert_eq!(title(&c), None, "{kind:?}");
                c = kept;
            }
            // A title typed stays whatever becomes of the series.
            c.set_title("Mine");
            assert!(c.remove_series(1));
            assert_eq!(title(&c).as_deref(), Some("Mine"));
        }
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
        // Places for labels, as the kind has them.
        let at = |kind: ChartType, pos| {
            chart(kind).takes_element(ChartElement::DataLabels(Some(LabelChoice::At(pos))))
        };
        assert!(at(ChartType::Column, LabelPos::OutsideEnd));
        assert!(!at(ChartType::Column, LabelPos::Above));
        assert!(at(ChartType::Line, LabelPos::Above));
        assert!(at(ChartType::Pie, LabelPos::BestFit));
        assert!(!at(ChartType::Area, LabelPos::Center));
        let errors = ChartElement::ErrorBars(None);
        assert!(chart(ChartType::Bar).takes_element(errors));
        assert!(!chart(ChartType::Radar).takes_element(errors));
    }

    #[test]
    fn a_part_is_taken_away_whole_and_given_back() {
        for kind in [ChartType::Column, ChartType::Line, ChartType::Pie] {
            let mut c = chart(kind);
            for part in ChartPart::ALL {
                if !c.takes_part(part) {
                    assert!(!c.toggle_part(part), "{part:?}");
                    continue;
                }
                let shown = c.shows_part(part);
                // Which of two series a trendline is of has to be said.
                if part == ChartPart::Trendline && c.all_series().count() > 1 {
                    assert!(!c.toggle_part(part));
                    continue;
                }
                for want in [!shown, shown] {
                    assert!(c.toggle_part(part), "{part:?}");
                    assert_eq!(c.shows_part(part), want, "{part:?}");
                }
            }
        }
    }

    #[test]
    fn a_trendline_is_added_to_the_series_said() {
        let mut c = chart(ChartType::Column);
        let linear = ChartElement::Trendline(Some(TrendChoice::Linear));
        assert!(c.takes_element(linear) && !c.pick_element(linear), "which?");
        assert_eq!(c.trend_series(), [0, 1]);
        assert!(c.add_trendline(1, TrendChoice::LinearForecast));
        assert!(c.add_trendline(1, TrendChoice::MovingAverage));
        let lines = c.plots[0].series[1].trendlines();
        assert_eq!((lines.len(), lines[0].forward), (2, 2.));
        assert!(c.pick_element(ChartElement::Trendline(None)));
        assert!(c.all_series().all(|s| s.trendlines().is_empty()));
        c.set_form(ChartForm::StackedColumn);
        assert!(!c.takes_element(linear) && !c.add_trendline(0, TrendChoice::Linear));
        assert!(c.pick_element(ChartElement::Lines(PlotLine::Series)));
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
        // As many rows as columns make series of the rows.
        chart = book.chart_switched(sheet, &chart).unwrap();
        let draw = |chart: &Chart| {
            let measure =
                |t: &str, size: f32, _: crate::chart::Face| t.chars().count() as f32 * size / 2.;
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
            let found = marks.iter().rev().find_map(|m| match m {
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
