//! The forms of chart Excel's Insert Chart offers under each kind
//! (stacked, 100% stacked, with markers, a doughnut...), and
//! combinations of them, a form and an axis for each series. Their
//! defaults are what Excel 365 gives a chart it makes.

use super::{
    AxisOptions, Bins, BoxOptions, Chart, ChartType, DataLabels, Extended, Grouping, LabelPos,
    LegendPos, Plot, PlotKind, PlotLines, Series, UpDownBars, solid::View3d,
};

/// A chart as Excel's galleries have it: a subtype of a [`ChartType`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChartForm {
    ClusteredColumn,
    StackedColumn,
    PercentColumn,
    Clustered3dColumn,
    Stacked3dColumn,
    Percent3dColumn,
    Deep3dColumn,
    Line,
    StackedLine,
    PercentLine,
    LineMarkers,
    StackedLineMarkers,
    PercentLineMarkers,
    Line3d,
    Pie,
    Pie3d,
    Doughnut,
    ClusteredBar,
    StackedBar,
    PercentBar,
    Clustered3dBar,
    Stacked3dBar,
    Percent3dBar,
    Area,
    StackedArea,
    PercentArea,
    Area3d,
    Stacked3dArea,
    Percent3dArea,
    Scatter,
    ScatterSmoothMarkers,
    ScatterSmooth,
    ScatterLinesMarkers,
    ScatterLines,
    Bubble,
    HighLowClose,
    OpenHighLowClose,
    VolumeHighLowClose,
    VolumeOpenHighLowClose,
    Surface3d,
    WireframeSurface3d,
    Contour,
    WireframeContour,
    Radar,
    RadarMarkers,
    FilledRadar,
    Treemap,
    Sunburst,
    Histogram,
    Pareto,
    BoxWhisker,
    Waterfall,
    Funnel,
}

impl ChartForm {
    pub const ALL: [Self; 53] = [
        Self::ClusteredColumn,
        Self::StackedColumn,
        Self::PercentColumn,
        Self::Clustered3dColumn,
        Self::Stacked3dColumn,
        Self::Percent3dColumn,
        Self::Deep3dColumn,
        Self::Line,
        Self::StackedLine,
        Self::PercentLine,
        Self::LineMarkers,
        Self::StackedLineMarkers,
        Self::PercentLineMarkers,
        Self::Line3d,
        Self::Pie,
        Self::Pie3d,
        Self::Doughnut,
        Self::ClusteredBar,
        Self::StackedBar,
        Self::PercentBar,
        Self::Clustered3dBar,
        Self::Stacked3dBar,
        Self::Percent3dBar,
        Self::Area,
        Self::StackedArea,
        Self::PercentArea,
        Self::Area3d,
        Self::Stacked3dArea,
        Self::Percent3dArea,
        Self::Scatter,
        Self::ScatterSmoothMarkers,
        Self::ScatterSmooth,
        Self::ScatterLinesMarkers,
        Self::ScatterLines,
        Self::Bubble,
        Self::HighLowClose,
        Self::OpenHighLowClose,
        Self::VolumeHighLowClose,
        Self::VolumeOpenHighLowClose,
        Self::Surface3d,
        Self::WireframeSurface3d,
        Self::Contour,
        Self::WireframeContour,
        Self::Radar,
        Self::RadarMarkers,
        Self::FilledRadar,
        Self::Treemap,
        Self::Sunburst,
        Self::Histogram,
        Self::Pareto,
        Self::BoxWhisker,
        Self::Waterfall,
        Self::Funnel,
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
            Self::Bubble => "Bubble",
            Self::HighLowClose => "High-Low-Close",
            Self::OpenHighLowClose => "Open-High-Low-Close",
            Self::VolumeHighLowClose => "Volume-High-Low-Close",
            Self::VolumeOpenHighLowClose => "Volume-Open-High-Low-Close",
            Self::Contour => "Contour",
            Self::WireframeContour => "Wireframe Contour",
            Self::Radar => "Radar",
            Self::RadarMarkers => "Radar with Markers",
            Self::FilledRadar => "Filled Radar",
            Self::Treemap => "Treemap",
            Self::Sunburst => "Sunburst",
            Self::Histogram => "Histogram",
            Self::Pareto => "Pareto",
            Self::BoxWhisker => "Box and Whisker",
            Self::Waterfall => "Waterfall",
            Self::Clustered3dColumn => "3-D Clustered Column",
            Self::Stacked3dColumn => "3-D Stacked Column",
            Self::Percent3dColumn => "3-D 100% Stacked Column",
            Self::Deep3dColumn => "3-D Column",
            Self::Line3d => "3-D Line",
            Self::Pie3d => "3-D Pie",
            Self::Clustered3dBar => "3-D Clustered Bar",
            Self::Stacked3dBar => "3-D Stacked Bar",
            Self::Percent3dBar => "3-D 100% Stacked Bar",
            Self::Area3d => "3-D Area",
            Self::Stacked3dArea => "3-D Stacked Area",
            Self::Percent3dArea => "3-D 100% Stacked Area",
            Self::Surface3d => "3-D Surface",
            Self::WireframeSurface3d => "Wireframe 3-D Surface",
            Self::Funnel => "Funnel",
        }
    }

    /// The flat form it is with depth, or itself: what its series and its
    /// groupings are.
    pub const fn flat(self) -> Self {
        match self {
            Self::Clustered3dColumn => Self::ClusteredColumn,
            Self::Stacked3dColumn => Self::StackedColumn,
            Self::Percent3dColumn => Self::PercentColumn,
            Self::Deep3dColumn => Self::ClusteredColumn,
            Self::Line3d => Self::Line,
            Self::Pie3d => Self::Pie,
            Self::Clustered3dBar => Self::ClusteredBar,
            Self::Stacked3dBar => Self::StackedBar,
            Self::Percent3dBar => Self::PercentBar,
            Self::Area3d => Self::Area,
            Self::Stacked3dArea => Self::StackedArea,
            Self::Percent3dArea => Self::PercentArea,
            Self::Surface3d => Self::Contour,
            Self::WireframeSurface3d => Self::WireframeContour,
            _ => self,
        }
    }

    /// Whether it is drawn in three dimensions.
    pub const fn is_solid(self) -> bool {
        matches!(
            self,
            Self::Clustered3dColumn
                | Self::Stacked3dColumn
                | Self::Percent3dColumn
                | Self::Deep3dColumn
                | Self::Line3d
                | Self::Pie3d
                | Self::Clustered3dBar
                | Self::Stacked3dBar
                | Self::Percent3dBar
                | Self::Area3d
                | Self::Stacked3dArea
                | Self::Percent3dArea
                | Self::Surface3d
                | Self::WireframeSurface3d
        )
    }

    /// How a new chart of this form is turned and seen; `None` for a flat
    /// one.
    pub fn view(self) -> Option<View3d> {
        self.is_solid().then(|| View3d {
            in_depth: self == Self::Deep3dColumn,
            ..View3d::of(&self.plot_kind())
        })
    }

    /// The form this one is with a view: as it is without, or where Excel
    /// has none with depth.
    fn seen(self, view: Option<&View3d>) -> Self {
        let Some(view) = view else { return self };
        if self == Self::ClusteredColumn && view.in_depth {
            return Self::Deep3dColumn;
        }
        // Lines and areas in depth have the one form.
        let flat = match self.chart_type() {
            ChartType::Line => Self::Line,
            _ => self,
        };
        Self::ALL
            .into_iter()
            .find(|f| f.is_solid() && *f != Self::Deep3dColumn && f.flat() == flat)
            .unwrap_or(self)
    }

    /// The kind it is a form of.
    pub const fn chart_type(self) -> ChartType {
        match self {
            Self::ClusteredColumn
            | Self::StackedColumn
            | Self::PercentColumn
            | Self::Clustered3dColumn
            | Self::Stacked3dColumn
            | Self::Percent3dColumn
            | Self::Deep3dColumn => ChartType::Column,
            Self::ClusteredBar
            | Self::StackedBar
            | Self::PercentBar
            | Self::Clustered3dBar
            | Self::Stacked3dBar
            | Self::Percent3dBar => ChartType::Bar,
            Self::Line
            | Self::StackedLine
            | Self::PercentLine
            | Self::LineMarkers
            | Self::StackedLineMarkers
            | Self::PercentLineMarkers
            | Self::Line3d => ChartType::Line,
            Self::Pie | Self::Pie3d | Self::Doughnut => ChartType::Pie,
            Self::Area
            | Self::StackedArea
            | Self::PercentArea
            | Self::Area3d
            | Self::Stacked3dArea
            | Self::Percent3dArea => ChartType::Area,
            Self::Scatter
            | Self::ScatterSmoothMarkers
            | Self::ScatterSmooth
            | Self::ScatterLinesMarkers
            | Self::ScatterLines => ChartType::Scatter,
            Self::Bubble => ChartType::Bubble,
            Self::HighLowClose
            | Self::OpenHighLowClose
            | Self::VolumeHighLowClose
            | Self::VolumeOpenHighLowClose => ChartType::Stock,
            Self::Contour | Self::WireframeContour | Self::Surface3d | Self::WireframeSurface3d => {
                ChartType::Surface
            }
            Self::Radar | Self::RadarMarkers | Self::FilledRadar => ChartType::Radar,
            Self::Treemap => ChartType::Treemap,
            Self::Sunburst => ChartType::Sunburst,
            Self::Histogram | Self::Pareto => ChartType::Histogram,
            Self::BoxWhisker => ChartType::BoxWhisker,
            Self::Waterfall => ChartType::Waterfall,
            Self::Funnel => ChartType::Funnel,
        }
    }

    /// The forms of `kind`, in the order of Excel's gallery.
    pub fn of_type(kind: ChartType) -> impl Iterator<Item = Self> {
        Self::ALL
            .into_iter()
            .filter(move |form| form.chart_type() == kind)
    }

    pub const fn grouping(self) -> Grouping {
        match self.flat() {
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
                | Self::RadarMarkers
        )
    }

    /// The plot a new chart of this form has, with Excel's defaults.
    pub fn plot_kind(self) -> PlotKind {
        let grouping = self.grouping();
        match self.chart_type() {
            kind @ (ChartType::Column | ChartType::Bar) => PlotKind::Bar {
                horizontal: kind == ChartType::Bar,
                grouping,
                gap: match (grouping, kind) {
                    _ if self.is_solid() => 1.5,
                    (Grouping::Standard, ChartType::Column) => 2.19,
                    (Grouping::Standard, _) => 1.82,
                    _ => 1.5,
                },
                overlap: match (grouping, kind) {
                    _ if self.is_solid() => 0.,
                    (Grouping::Standard, ChartType::Column) => -0.27,
                    (Grouping::Standard, _) => 0.,
                    _ => 1.,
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
            ChartType::Bubble => PlotKind::Bubble {
                scale: 1.,
                by_width: false,
                negative: false,
            },
            ChartType::Stock => PlotKind::Stock,
            ChartType::Surface => PlotKind::Surface {
                wireframe: self.flat() == Self::WireframeContour,
            },
            // As Excel has it, each series saying when it has no markers.
            ChartType::Radar => PlotKind::Radar {
                markers: self != Self::FilledRadar,
                filled: self == Self::FilledRadar,
            },
            ChartType::Treemap => PlotKind::Extended(Extended::Treemap {
                parents: Default::default(),
            }),
            ChartType::Sunburst => PlotKind::Extended(Extended::Sunburst),
            ChartType::Histogram => PlotKind::Extended(Extended::Histogram {
                bins: Bins::default(),
                pareto: self == Self::Pareto,
            }),
            ChartType::BoxWhisker => {
                PlotKind::Extended(Extended::BoxWhisker(BoxOptions::default()))
            }
            ChartType::Waterfall => PlotKind::Extended(Extended::Waterfall {
                totals: Vec::new(),
                connectors: true,
            }),
            ChartType::Funnel => PlotKind::Extended(Extended::Funnel),
        }
    }

    /// Whether it is one of the kinds Excel 2016 brought ([`Extended`]).
    pub const fn is_extended(self) -> bool {
        matches!(
            self.chart_type(),
            ChartType::Treemap
                | ChartType::Sunburst
                | ChartType::Histogram
                | ChartType::BoxWhisker
                | ChartType::Waterfall
                | ChartType::Funnel
        )
    }

    /// Whether a stock chart of this form draws its first series as
    /// columns of volume.
    pub(super) const fn has_volume(self) -> bool {
        matches!(
            self,
            Self::VolumeHighLowClose | Self::VolumeOpenHighLowClose
        )
    }

    /// What a plot of this form draws between its series.
    fn plot_lines(self) -> PlotLines {
        PlotLines {
            drop: false,
            high_low: self.chart_type() == ChartType::Stock,
            series: false,
            up_down: matches!(self, Self::OpenHighLowClose | Self::VolumeOpenHighLowClose).then(
                || UpDownBars {
                    gap: 2.19,
                    ..UpDownBars::default()
                },
            ),
        }
    }

    /// The plots that draw `series` in this form: one, but for the volume
    /// of a stock chart, which has columns of its own with the prices on
    /// the secondary axes.
    pub(crate) fn plots(self, mut series: Vec<Series>) -> Vec<Plot> {
        let mut out = Vec::new();
        if self.is_extended() {
            return vec![self.extended_plot(series)];
        }
        if self.has_volume() && !series.is_empty() {
            let mut volume = series.remove(0);
            Self::ClusteredColumn.dress(&mut volume);
            out.push(Plot::new(Self::ClusteredColumn.plot_kind(), vec![volume]));
        }
        let count = series.len();
        for (n, s) in series.iter_mut().enumerate() {
            self.dress(s);
            // The close is marked where no bar ends at it.
            if self.chart_type() == ChartType::Stock {
                s.markers = Some(n + 1 == count && self.plot_lines().up_down.is_none());
            }
        }
        out.push(Plot {
            vary_colors: self.chart_type() == ChartType::Pie,
            secondary: self.has_volume(),
            lines: self.plot_lines(),
            ..Plot::new(self.plot_kind(), series)
        });
        out
    }

    /// The plot of one of the extended kinds that draws `series`: all but
    /// a box and whisker chart show the first alone, labelled as Excel
    /// labels a new one.
    fn extended_plot(self, mut series: Vec<Series>) -> Plot {
        if self != Self::BoxWhisker {
            series.truncate(1);
        }
        let mut kind = self.plot_kind();
        for s in &mut series {
            self.dress(s);
            s.set_labels(self.first_labels());
            match &mut kind {
                // Words sort the values of a Pareto chart; a histogram
                // has no use for them.
                PlotKind::Extended(Extended::Histogram { bins, pareto: true }) => {
                    bins.by_category = s.categories.is_some();
                }
                PlotKind::Extended(Extended::Histogram { .. }) => s.categories = None,
                _ => {}
            }
        }
        Plot::new(kind, series)
    }

    /// The data labels Excel gives a new chart of an extended kind.
    fn first_labels(self) -> Option<DataLabels> {
        let mut labels = DataLabels::default();
        match self {
            Self::Waterfall => {
                labels.value = true;
                labels.position = Some(LabelPos::OutsideEnd);
            }
            Self::Funnel => labels.value = true,
            Self::Treemap => {
                labels.category = true;
                labels.position = Some(LabelPos::InsideEnd);
            }
            Self::Sunburst => {
                labels.category = true;
                labels.position = Some(LabelPos::Center);
            }
            _ => return None,
        }
        Some(labels)
    }

    /// The first form of `kind` that draws `count` series, or its first.
    pub fn for_count(kind: ChartType, count: usize) -> Self {
        Self::of_type(kind)
            .find(|form| form.refusal(count).is_none())
            .unwrap_or_else(|| kind.into())
    }

    /// Why `count` series cannot be drawn in this form, if they cannot: a
    /// stock chart takes a number of them in an order of its own, and a
    /// surface lies between two or more.
    pub fn refusal(self, count: usize) -> Option<&'static str> {
        let (fits, why) = match self {
            Self::HighLowClose => (
                count == 3,
                "This stock chart needs three series, in this order: high, low, close",
            ),
            Self::OpenHighLowClose => (
                count == 4,
                "This stock chart needs four series, in this order: open, high, low, close",
            ),
            Self::VolumeHighLowClose => (
                count == 4,
                "This stock chart needs four series, in this order: volume, high, low, close",
            ),
            Self::VolumeOpenHighLowClose => (
                count == 5,
                "This stock chart needs five series, in this order: volume, open, high, low, close",
            ),
            Self::Contour | Self::WireframeContour | Self::Surface3d | Self::WireframeSurface3d => {
                (count >= 2, "A surface chart needs two series or more")
            }
            _ => return None,
        };
        (!fits).then_some(why)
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
            PlotKind::Bubble { .. } => Self::Bubble,
            PlotKind::Stock if plot.lines.up_down.is_some() => Self::OpenHighLowClose,
            PlotKind::Stock => Self::HighLowClose,
            PlotKind::Surface { wireframe: true } => Self::WireframeContour,
            PlotKind::Surface { .. } => Self::Contour,
            PlotKind::Radar { filled: true, .. } => Self::FilledRadar,
            PlotKind::Radar { markers, .. } if marked(markers) => Self::RadarMarkers,
            PlotKind::Radar { .. } => Self::Radar,
            PlotKind::Extended(ref kind) => match kind {
                Extended::Waterfall { .. } => Self::Waterfall,
                Extended::Funnel => Self::Funnel,
                Extended::Histogram { pareto: false, .. } => Self::Histogram,
                Extended::Histogram { .. } => Self::Pareto,
                Extended::BoxWhisker(_) => Self::BoxWhisker,
                Extended::Treemap { .. } => Self::Treemap,
                Extended::Sunburst => Self::Sunburst,
            },
            PlotKind::Other(_) => return None,
        })
    }

    /// Whether a series of this form can have trendlines: Excel gives
    /// none to stacked plots, pies, radars, surfaces or the extended
    /// kinds.
    pub fn has_trendlines(self) -> bool {
        self.grouping() == Grouping::Standard
            && !self.is_solid()
            && !self.is_extended()
            && !matches!(
                self.chart_type(),
                ChartType::Pie | ChartType::Radar | ChartType::Surface
            )
    }

    /// Whether a series of this form can have error bars.
    pub const fn has_error_bars(self) -> bool {
        !self.is_solid()
            && !self.is_extended()
            && !matches!(
                self.chart_type(),
                ChartType::Pie | ChartType::Radar | ChartType::Surface | ChartType::Stock
            )
    }

    /// Whether a chart of this form can draw series on secondary axes
    /// that are its own to choose.
    const fn has_secondary_axes(self) -> bool {
        !self.is_solid()
            && !self.is_extended()
            && !matches!(
                self.chart_type(),
                ChartType::Pie | ChartType::Radar | ChartType::Surface | ChartType::Stock
            )
    }

    /// Draws `series` as this form draws them: its line, its markers and
    /// whether it is smoothed.
    pub(super) fn dress(self, series: &mut Series) {
        series.no_line = self == Self::Scatter || self.chart_type() == ChartType::Stock;
        series.markers = match self.chart_type() {
            // Ribbons have none to leave out.
            _ if self.view().is_some() => None,
            ChartType::Line | ChartType::Stock => Some(self.markers()),
            ChartType::Radar if self != Self::FilledRadar => Some(self.markers()),
            ChartType::Scatter if self != Self::Scatter => Some(self.markers()),
            _ => None,
        };
        series.smooth = matches!(self, Self::ScatterSmooth | Self::ScatterSmoothMarkers);
        if self != Self::Bubble {
            series.sizes = None;
        }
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
            ChartType::Bubble => Self::Bubble,
            ChartType::Stock => Self::HighLowClose,
            ChartType::Surface => Self::Contour,
            ChartType::Radar => Self::Radar,
            ChartType::Treemap => Self::Treemap,
            ChartType::Sunburst => Self::Sunburst,
            ChartType::Histogram => Self::Histogram,
            ChartType::BoxWhisker => Self::BoxWhisker,
            ChartType::Waterfall => Self::Waterfall,
            ChartType::Funnel => Self::Funnel,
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
    /// The form of the chart, if all its plots have the one, or together
    /// are a stock chart with its volume.
    pub fn form(&self) -> Option<ChartForm> {
        if let [volume, prices] = self.plots.as_slice()
            && prices.secondary
            && !volume.secondary
            && volume.series.len() == 1
            && ChartForm::of(volume) == Some(ChartForm::ClusteredColumn)
            && prices.kind == PlotKind::Stock
        {
            return Some(if prices.lines.up_down.is_some() {
                ChartForm::VolumeOpenHighLowClose
            } else {
                ChartForm::VolumeHighLowClose
            });
        }
        let mut forms = self.plots.iter().map(ChartForm::of);
        let first = forms.next()??;
        forms
            .all(|f| f == Some(first))
            .then(|| first.seen(self.view.as_ref()))
    }

    /// Whether the chart draws series in more than one form.
    pub fn is_combo(&self) -> bool {
        self.plots.len() > 1 && self.form().is_none()
    }

    /// Every series' form and axis, by index: how Excel's Combo page lists
    /// them. Empty if any is of a form that is not combined.
    pub fn series_forms(&self) -> Vec<SeriesForm> {
        let mut out = Vec::new();
        // A chart in three dimensions is of one kind.
        if self.view.is_some() {
            return out;
        }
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
        self.keeping_title(|chart| chart.make_series_forms(forms));
    }

    fn make_series_forms(&mut self, forms: &[SeriesForm]) {
        if self.series_forms() == forms && !forms.is_empty() {
            return;
        }
        let first = self.is_in_first_style();
        self.view = None;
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
                    PlotKind::Bar {
                        grouping,
                        gap,
                        overlap,
                        ..
                    } => {
                        let was = old.iter().find_map(|p| match p.kind {
                            PlotKind::Bar {
                                horizontal: false,
                                grouping: g,
                                gap,
                                overlap,
                            } if g == *grouping => Some((gap, overlap)),
                            _ => None,
                        });
                        (*gap, *overlap) = was.unwrap_or((*gap, *overlap));
                    }
                    _ => {}
                }
                // Lines between the series of a plot stay with one of its
                // kind on its axes.
                let lines = old
                    .iter()
                    .find(|p| ChartType::of(&p.kind) == Some(kind) && p.secondary == secondary)
                    .map(|p| p.lines.clone())
                    .unwrap_or_default();
                self.plots.push(Plot {
                    secondary,
                    lines,
                    ..Plot::new(plot_kind, of_kind.map(|(_, s)| s.clone()).collect())
                });
            }
        }
        let after: Vec<u32> = self.all_series().map(|s| s.index).collect();
        if before != after || old.iter().any(|p| p.kind.has_x_values()) {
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

    /// Gives a chart just made one of `form`, an extended kind, what
    /// Excel gives a new one: a title that is always its own, a legend
    /// above where there is something to tell apart.
    pub(super) fn settle_extended(&mut self, form: ChartForm) {
        if self.title.is_none() && !self.auto_title_deleted {
            self.title_itself();
        }
        if matches!(form, ChartForm::Waterfall | ChartForm::Treemap) {
            self.legend = Some(LegendPos::Top);
        }
        self.data_table = None;
        self.secondary_value_axis = AxisOptions::default();
        self.secondary_category_axis = AxisOptions::hidden();
    }

    /// Makes the chart a plot of `form` holding all its series, and a
    /// second one of that form for the series on a secondary axis. Formats
    /// the old form implied (a scatter's missing lines, markers) go. Data
    /// labels, trendlines and error bars stay where `form` can have them,
    /// as Excel keeps them: a pie has no trendlines, error bars or axes, a
    /// stacked plot no trendlines, and only a scatter chart has error bars
    /// along x. Unlike Excel, which moves every series onto the primary
    /// axis, a secondary axis stays. [`Chart::type_warning`] says what is
    /// lost. A chart whose series the form cannot draw
    /// ([`ChartForm::refusal`]) stays as it is.
    pub fn set_form(&mut self, form: ChartForm) {
        self.keeping_title(|chart| chart.make_form(form));
    }

    fn make_form(&mut self, form: ChartForm) {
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
        if form.refusal(self.all_series().count()).is_some() {
            return;
        }
        let first = self.is_in_first_style();
        let kind = form.chart_type();
        let same_type = self.form().map(ChartForm::chart_type) == Some(kind);
        let pie = kind == ChartType::Pie;
        let flat: Vec<bool> = self
            .plots
            .iter()
            .flat_map(|p| p.series.iter().map(|_| p.secondary))
            .collect();
        // The formulas outside the series follow the cells still if every
        // element holding one stays, in the order it was.
        let keeps_formulas = !pie && self.lost_by_type(form).is_empty() && flat.is_sorted();
        // The prices of a stock chart are on the secondary axes for its
        // volume's sake, not for their own.
        let apart =
            form.has_secondary_axes() && !self.plots.iter().any(|p| p.kind == PlotKind::Stock);
        let had_volume = self.form().is_some_and(ChartForm::has_volume);
        let was_extended = self.form().is_some_and(ChartForm::is_extended);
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
                if !form.has_error_bars() {
                    s.extras.error_bars = 0;
                }
                if !form.plot_kind().has_x_values() {
                    s.extras.x_error_bars = 0;
                }
                if plot.secondary && apart {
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
        if kind == ChartType::Stock {
            primary.sort_by_key(|s| s.index);
        }
        self.plots = form.plots(primary);
        // Turned as it was, between forms with depth that start alike.
        let (new, old) = (form.view(), self.view);
        self.view = match (new, old) {
            (Some(new), Some(old)) if same_type => Some(View3d {
                in_depth: new.in_depth,
                ..old
            }),
            (new, _) => new,
        };
        if form.is_extended() {
            self.settle_extended(form);
        }
        // The prices beside a stock chart's volume have gridlines, which go
        // with their axis.
        if form.has_volume() != had_volume || (was_extended && !form.is_extended()) {
            self.secondary_value_axis = AxisOptions {
                gridlines: form.has_volume(),
                ..AxisOptions::facing()
            };
        }
        if !secondary.is_empty() {
            self.plots
                .extend(form.plots(secondary).into_iter().map(|p| Plot {
                    secondary: true,
                    ..p
                }));
        }
        if !keeps_formulas || form.is_extended() {
            self.other_formulas.clear();
        }
        if pie && self.legend.is_none() {
            self.legend = Some(LegendPos::Right);
        }
        self.keep_style(first);
    }
}
