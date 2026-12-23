//! The forms of chart Excel's Insert Chart offers under each kind
//! (stacked, 100% stacked, with markers, a doughnut...), and
//! combinations of them, a form and an axis for each series. Their
//! defaults are what Excel 365 gives a chart it makes.

use super::{Chart, ChartType, Grouping, LegendPos, Plot, PlotKind, Series};

/// A chart as Excel's galleries have it: a subtype of a [`ChartType`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChartForm {
    ClusteredColumn,
    StackedColumn,
    PercentColumn,
    Line,
    StackedLine,
    PercentLine,
    LineMarkers,
    StackedLineMarkers,
    PercentLineMarkers,
    Pie,
    Doughnut,
    ClusteredBar,
    StackedBar,
    PercentBar,
    Area,
    StackedArea,
    PercentArea,
    Scatter,
    ScatterSmoothMarkers,
    ScatterSmooth,
    ScatterLinesMarkers,
    ScatterLines,
}

impl ChartForm {
    pub const ALL: [Self; 22] = [
        Self::ClusteredColumn,
        Self::StackedColumn,
        Self::PercentColumn,
        Self::Line,
        Self::StackedLine,
        Self::PercentLine,
        Self::LineMarkers,
        Self::StackedLineMarkers,
        Self::PercentLineMarkers,
        Self::Pie,
        Self::Doughnut,
        Self::ClusteredBar,
        Self::StackedBar,
        Self::PercentBar,
        Self::Area,
        Self::StackedArea,
        Self::PercentArea,
        Self::Scatter,
        Self::ScatterSmoothMarkers,
        Self::ScatterSmooth,
        Self::ScatterLinesMarkers,
        Self::ScatterLines,
    ];

    /// The forms Excel's combinations can give a series that zcel draws
    /// together: those over a category axis with values going up.
    pub const COMBINED: [Self; 12] = [
        Self::ClusteredColumn,
        Self::StackedColumn,
        Self::PercentColumn,
        Self::Line,
        Self::StackedLine,
        Self::PercentLine,
        Self::LineMarkers,
        Self::StackedLineMarkers,
        Self::PercentLineMarkers,
        Self::Area,
        Self::StackedArea,
        Self::PercentArea,
    ];

    /// Excel's name for it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::ClusteredColumn => "Clustered Column",
            Self::StackedColumn => "Stacked Column",
            Self::PercentColumn => "100% Stacked Column",
            Self::Line => "Line",
            Self::StackedLine => "Stacked Line",
            Self::PercentLine => "100% Stacked Line",
            Self::LineMarkers => "Line with Markers",
            Self::StackedLineMarkers => "Stacked Line with Markers",
            Self::PercentLineMarkers => "100% Stacked Line with Markers",
            Self::Pie => "Pie",
            Self::Doughnut => "Doughnut",
            Self::ClusteredBar => "Clustered Bar",
            Self::StackedBar => "Stacked Bar",
            Self::PercentBar => "100% Stacked Bar",
            Self::Area => "Area",
            Self::StackedArea => "Stacked Area",
            Self::PercentArea => "100% Stacked Area",
            Self::Scatter => "Scatter",
            Self::ScatterSmoothMarkers => "Scatter with Smooth Lines and Markers",
            Self::ScatterSmooth => "Scatter with Smooth Lines",
            Self::ScatterLinesMarkers => "Scatter with Straight Lines and Markers",
            Self::ScatterLines => "Scatter with Straight Lines",
        }
    }

    /// The kind it is a form of.
    pub const fn chart_type(self) -> ChartType {
        match self {
            Self::ClusteredColumn | Self::StackedColumn | Self::PercentColumn => ChartType::Column,
            Self::ClusteredBar | Self::StackedBar | Self::PercentBar => ChartType::Bar,
            Self::Line
            | Self::StackedLine
            | Self::PercentLine
            | Self::LineMarkers
            | Self::StackedLineMarkers
            | Self::PercentLineMarkers => ChartType::Line,
            Self::Pie | Self::Doughnut => ChartType::Pie,
            Self::Area | Self::StackedArea | Self::PercentArea => ChartType::Area,
            Self::Scatter
            | Self::ScatterSmoothMarkers
            | Self::ScatterSmooth
            | Self::ScatterLinesMarkers
            | Self::ScatterLines => ChartType::Scatter,
        }
    }

    /// The forms of `kind`, in the order of Excel's gallery.
    pub fn of_type(kind: ChartType) -> impl Iterator<Item = Self> {
        Self::ALL
            .into_iter()
            .filter(move |form| form.chart_type() == kind)
    }

    pub const fn grouping(self) -> Grouping {
        match self {
            Self::StackedColumn
            | Self::StackedBar
            | Self::StackedLine
            | Self::StackedLineMarkers
            | Self::StackedArea => Grouping::Stacked,
            Self::PercentColumn
            | Self::PercentBar
            | Self::PercentLine
            | Self::PercentLineMarkers
            | Self::PercentArea => Grouping::PercentStacked,
            _ => Grouping::Standard,
        }
    }

    /// Whether its points are marked, for lines and scatter charts.
    const fn markers(self) -> bool {
        matches!(
            self,
            Self::LineMarkers
                | Self::StackedLineMarkers
                | Self::PercentLineMarkers
                | Self::Scatter
                | Self::ScatterSmoothMarkers
                | Self::ScatterLinesMarkers
        )
    }

    /// The plot a new chart of this form has, with Excel's defaults.
    pub fn plot_kind(self) -> PlotKind {
        let grouping = self.grouping();
        match self.chart_type() {
            kind @ (ChartType::Column | ChartType::Bar) => PlotKind::Bar {
                horizontal: kind == ChartType::Bar,
                grouping,
                gap: if grouping == Grouping::Standard {
                    2.19
                } else {
                    1.5
                },
            },
            ChartType::Line => PlotKind::Line {
                grouping,
                markers: self.markers(),
            },
            ChartType::Pie => PlotKind::Pie {
                hole: if self == Self::Doughnut { 0.75 } else { 0. },
                first_angle: 0.,
            },
            ChartType::Scatter => PlotKind::Scatter {
                lines: self != Self::Scatter,
                // As Excel has it, each series saying when it has none.
                markers: true,
            },
            ChartType::Area => PlotKind::Area { grouping },
        }
    }

    /// The form a plot has: a line or scatter plot's by what its series
    /// draw. `None` for a kind zcel does not draw.
    pub fn of(plot: &Plot) -> Option<Self> {
        let marked = |default: bool| {
            if plot.series.is_empty() {
                default
            } else {
                plot.series.iter().any(|s| s.markers.unwrap_or(default))
            }
        };
        let grouped = |grouping: Grouping, forms: [Self; 3]| match grouping {
            Grouping::Standard => forms[0],
            Grouping::Stacked => forms[1],
            Grouping::PercentStacked => forms[2],
        };
        Some(match plot.kind {
            PlotKind::Bar {
                horizontal: false,
                grouping,
                ..
            } => grouped(
                grouping,
                [
                    Self::ClusteredColumn,
                    Self::StackedColumn,
                    Self::PercentColumn,
                ],
            ),
            PlotKind::Bar { grouping, .. } => grouped(
                grouping,
                [Self::ClusteredBar, Self::StackedBar, Self::PercentBar],
            ),
            PlotKind::Line { grouping, markers } => {
                if marked(markers) {
                    grouped(
                        grouping,
                        [
                            Self::LineMarkers,
                            Self::StackedLineMarkers,
                            Self::PercentLineMarkers,
                        ],
                    )
                } else {
                    grouped(grouping, [Self::Line, Self::StackedLine, Self::PercentLine])
                }
            }
            PlotKind::Area { grouping } => {
                grouped(grouping, [Self::Area, Self::StackedArea, Self::PercentArea])
            }
            PlotKind::Pie { hole, .. } if hole > 0. => Self::Doughnut,
            PlotKind::Pie { .. } => Self::Pie,
            PlotKind::Scatter { lines, markers } => {
                let lined =
                    lines && (plot.series.is_empty() || plot.series.iter().any(|s| !s.no_line));
                let smooth = plot.series.iter().any(|s| s.smooth);
                match (lined, smooth, marked(markers)) {
                    (false, _, _) => Self::Scatter,
                    (true, true, true) => Self::ScatterSmoothMarkers,
                    (true, true, false) => Self::ScatterSmooth,
                    (true, false, true) => Self::ScatterLinesMarkers,
                    (true, false, false) => Self::ScatterLines,
                }
            }
            PlotKind::Other(_) => return None,
        })
    }

    /// Whether a series of this form can have trendlines: Excel gives
    /// none to stacked plots or pies.
    pub fn has_trendlines(self) -> bool {
        self.grouping() == Grouping::Standard && self.chart_type() != ChartType::Pie
    }

    /// Draws `series` as this form draws them: its line, its markers and
    /// whether it is smoothed.
    pub(super) fn dress(self, series: &mut Series) {
        series.no_line = self == Self::Scatter;
        series.markers = match self.chart_type() {
            ChartType::Line => Some(self.markers()),
            ChartType::Scatter if self != Self::Scatter => Some(self.markers()),
            _ => None,
        };
        series.smooth = matches!(self, Self::ScatterSmooth | Self::ScatterSmoothMarkers);
    }
}

impl From<ChartType> for ChartForm {
    /// The first form of the kind's gallery.
    fn from(kind: ChartType) -> Self {
        match kind {
            ChartType::Column => Self::ClusteredColumn,
            ChartType::Bar => Self::ClusteredBar,
            ChartType::Line => Self::Line,
            ChartType::Pie => Self::Pie,
            ChartType::Scatter => Self::Scatter,
            ChartType::Area => Self::Area,
        }
    }
}

/// How a combination draws one series.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeriesForm {
    /// The series' index, which it keeps.
    pub index: u32,
    pub form: ChartForm,
    pub secondary: bool,
}

/// The combinations of Excel's Insert Combo Chart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Combo {
    ColumnLine,
    ColumnLineSecondary,
    AreaColumn,
}

impl Combo {
    pub const ALL: [Self; 3] = [
        Self::ColumnLine,
        Self::ColumnLineSecondary,
        Self::AreaColumn,
    ];

    /// Excel's name for it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::ColumnLine => "Clustered Column - Line",
            Self::ColumnLineSecondary => "Clustered Column - Line on Secondary Axis",
            Self::AreaColumn => "Stacked Area - Clustered Column",
        }
    }

    /// The form and axis of series `n` of `count`: the first half (the
    /// larger, of an odd number) one form, the rest the other.
    pub const fn form(self, n: usize, count: usize) -> (ChartForm, bool) {
        let first = n < count.div_ceil(2);
        match (self, first) {
            (Self::ColumnLine | Self::ColumnLineSecondary, true) => {
                (ChartForm::ClusteredColumn, false)
            }
            (Self::ColumnLine, false) => (ChartForm::Line, false),
            (Self::ColumnLineSecondary, false) => (ChartForm::Line, true),
            (Self::AreaColumn, true) => (ChartForm::StackedArea, false),
            (Self::AreaColumn, false) => (ChartForm::ClusteredColumn, false),
        }
    }
}

/// What a cell of Excel's chart galleries makes: a form, or a
/// combination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChartChoice {
    Form(ChartForm),
    Combo(Combo),
}

impl ChartChoice {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Form(form) => form.name(),
            Self::Combo(combo) => combo.name(),
        }
    }
}

impl From<ChartForm> for ChartChoice {
    fn from(form: ChartForm) -> Self {
        Self::Form(form)
    }
}

impl From<ChartType> for ChartChoice {
    fn from(kind: ChartType) -> Self {
        Self::Form(kind.into())
    }
}

impl From<Combo> for ChartChoice {
    fn from(combo: Combo) -> Self {
        Self::Combo(combo)
    }
}

/// Gives series `at` of `forms` a form and an axis, as Excel's Combo page
/// does: the others of its kind on that axis take its grouping, since
/// they are drawn as one plot.
pub fn set_series_form(forms: &mut [SeriesForm], at: usize, form: ChartForm, secondary: bool) {
    let Some(one) = forms.get_mut(at) else {
        return;
    };
    one.form = form;
    one.secondary = secondary;
    for other in forms.iter_mut() {
        if other.form.chart_type() == form.chart_type() && other.secondary == secondary {
            // Each line keeps its own markers.
            let marks = other.form.markers();
            other.form = ChartForm::ALL
                .into_iter()
                .find(|f| {
                    f.chart_type() == form.chart_type()
                        && f.grouping() == form.grouping()
                        && (form.chart_type() != ChartType::Line || f.markers() == marks)
                })
                .unwrap_or(form);
        }
    }
}

impl Chart {
    /// The form of the chart, if all its plots have the one.
    pub fn form(&self) -> Option<ChartForm> {
        let mut forms = self.plots.iter().map(ChartForm::of);
        let first = forms.next()??;
        forms.all(|f| f == Some(first)).then_some(first)
    }

    /// Whether the chart draws series in more than one form.
    pub fn is_combo(&self) -> bool {
        self.plots.len() > 1 && self.form().is_none()
    }

    /// Every series' form and axis, by index: how Excel's Combo page lists
    /// them. Empty if any is of a form that is not combined.
    pub fn series_forms(&self) -> Vec<SeriesForm> {
        let mut out = Vec::new();
        for plot in &self.plots {
            for s in &plot.series {
                // A line's markers are its own.
                let own = Plot {
                    series: vec![s.clone()],
                    ..plot.clone()
                };
                match ChartForm::of(&own) {
                    Some(form) if ChartForm::COMBINED.contains(&form) => out.push(SeriesForm {
                        index: s.index,
                        form,
                        secondary: plot.secondary,
                    }),
                    _ => return Vec::new(),
                }
            }
        }
        out.sort_by_key(|s| s.index);
        out
    }

    /// Draws each series in the form and on the axis `forms` gives it (a
    /// series it leaves out stays a clustered column on the primary axis):
    /// one plot for each kind on each axis, areas under columns under
    /// lines. When every series is given the secondary axis they are all
    /// on the primary one, as a chart has to have one.
    pub fn set_series_forms(&mut self, forms: &[SeriesForm]) {
        if self.series_forms() == forms && !forms.is_empty() {
            return;
        }
        let first = self.is_in_first_style();
        let before: Vec<u32> = self.all_series().map(|s| s.index).collect();
        let old = std::mem::take(&mut self.plots);
        let all_secondary = !forms.is_empty() && forms.iter().all(|f| f.secondary);
        let mut series: Vec<(SeriesForm, Series)> = old
            .iter()
            .flat_map(|plot| plot.series.iter().map(move |s| (plot, s)))
            .map(|(plot, s)| {
                let mut s = s.clone();
                let mut want = forms
                    .iter()
                    .copied()
                    .find(|f| f.index == s.index)
                    .unwrap_or(SeriesForm {
                        index: s.index,
                        form: ChartForm::ClusteredColumn,
                        secondary: false,
                    });
                want.secondary &= !all_secondary;
                let was = ChartType::of(&plot.kind);
                if was != Some(want.form.chart_type()) {
                    s.point_fills.clear();
                    want.form.dress(&mut s);
                } else if want.form.chart_type() == ChartType::Line {
                    s.markers = Some(want.form.markers());
                }
                if !want.form.has_trendlines() {
                    s.extras.trendlines = 0;
                }
                s.extras.x_error_bars = 0;
                (want, s)
            })
            .collect();
        series.sort_by_key(|(_, s)| s.index);
        for secondary in [false, true] {
            for kind in [ChartType::Area, ChartType::Column, ChartType::Line] {
                let mut of_kind = series
                    .iter()
                    .filter(|(f, _)| f.secondary == secondary && f.form.chart_type() == kind)
                    .peekable();
                let Some((first, _)) = of_kind.peek() else {
                    continue;
                };
                let mut plot_kind = first.form.plot_kind();
                match &mut plot_kind {
                    PlotKind::Line { markers, .. } => {
                        *markers = of_kind.clone().any(|(f, _)| f.form.markers());
                    }
                    // Columns drawn so before keep the space between them.
                    PlotKind::Bar { grouping, gap, .. } => {
                        let was = old.iter().find_map(|p| match p.kind {
                            PlotKind::Bar {
                                horizontal: false,
                                grouping: g,
                                gap,
                            } if g == *grouping => Some(gap),
                            _ => None,
                        });
                        *gap = was.unwrap_or(*gap);
                    }
                    _ => {}
                }
                self.plots.push(Plot {
                    kind: plot_kind,
                    series: of_kind.map(|(_, s)| s.clone()).collect(),
                    vary_colors: false,
                    secondary,
                });
            }
        }
        let after: Vec<u32> = self.all_series().map(|s| s.index).collect();
        if before != after
            || old
                .iter()
                .any(|p| matches!(p.kind, PlotKind::Scatter { .. }))
        {
            self.other_formulas.clear();
        }
        self.keep_style(first);
    }

    /// Whether the chart is in the style Excel makes such a chart in.
    fn is_in_first_style(&self) -> bool {
        self.style.is_some() && self.style == self.first_style()
    }

    /// The chart's style after it took a new form. A style stays when the
    /// new form's gallery has it, as Excel's does; else, or when it is
    /// `first`, the one the chart was made in, the chart takes the one
    /// Excel makes the new form in, so that the part written for it says
    /// how it is formatted. A chart without one stays without.
    fn keep_style(&mut self, first: bool) {
        if first {
            self.style = self.first_style();
        } else if self.style.is_some() {
            self.style = self.gallery_style();
        }
    }

    /// Makes the chart what a gallery's cell stands for.
    pub fn set_choice(&mut self, choice: ChartChoice) {
        match choice {
            ChartChoice::Form(form) => self.set_form(form),
            ChartChoice::Combo(combo) => {
                let mut indexes: Vec<u32> = self.all_series().map(|s| s.index).collect();
                indexes.sort_unstable();
                let count = indexes.len();
                let forms: Vec<SeriesForm> = indexes
                    .into_iter()
                    .enumerate()
                    .map(|(n, index)| {
                        let (form, secondary) = combo.form(n, count);
                        SeriesForm {
                            index,
                            form,
                            secondary,
                        }
                    })
                    .collect();
                self.set_series_forms(&forms);
            }
        }
    }

    /// Makes the chart a plot of `form` holding all its series, and a
    /// second one of that form for the series on a secondary axis. Formats
    /// the old form implied (a scatter's missing lines, markers) go. Data
    /// labels, trendlines and error bars stay where `form` can have them,
    /// as Excel keeps them: a pie has no trendlines, error bars or axes, a
    /// stacked plot no trendlines, and only a scatter chart has error bars
    /// along x. Unlike Excel, which moves every series onto the primary
    /// axis, a secondary axis stays. [`Chart::type_warning`] says what is
    /// lost.
    pub fn set_form(&mut self, form: ChartForm) {
        let one_each = |secondary: bool| {
            self.plots
                .iter()
                .filter(|p| p.secondary == secondary)
                .count()
                <= 1
        };
        if self.form() == Some(form) && one_each(false) && one_each(true) {
            return;
        }
        let first = self.is_in_first_style();
        let kind = form.chart_type();
        let pie = kind == ChartType::Pie;
        let flat: Vec<bool> = self
            .plots
            .iter()
            .flat_map(|p| p.series.iter().map(|_| p.secondary))
            .collect();
        // The formulas outside the series follow the cells still if every
        // element holding one stays, in the order it was.
        let keeps_formulas = !pie && self.lost_by_type(form).is_empty() && flat.is_sorted();
        let (mut primary, mut secondary) = (Vec::new(), Vec::new());
        for plot in self.plots.drain(..) {
            let same_kind = ChartType::of(&plot.kind) == Some(kind);
            for mut s in plot.series {
                form.dress(&mut s);
                // The colours of single points stay between forms of the
                // one kind.
                if !same_kind {
                    s.point_fills.clear();
                }
                if !form.has_trendlines() {
                    s.extras.trendlines = 0;
                }
                if pie {
                    s.extras.error_bars = 0;
                }
                if kind != ChartType::Scatter {
                    s.extras.x_error_bars = 0;
                }
                if plot.secondary && !pie {
                    secondary.push(s);
                } else {
                    primary.push(s);
                }
            }
        }
        // A chart has its primary axes first.
        if primary.is_empty() {
            primary = std::mem::take(&mut secondary);
        }
        let plot = |series, secondary| Plot {
            kind: form.plot_kind(),
            series,
            vary_colors: pie,
            secondary,
        };
        self.plots = vec![plot(primary, false)];
        if !secondary.is_empty() {
            self.plots.push(plot(secondary, true));
        }
        if !keeps_formulas {
            self.other_formulas.clear();
        }
        if pie && self.legend.is_none() {
            self.legend = Some(LegendPos::Right);
        }
        self.keep_style(first);
    }
}
