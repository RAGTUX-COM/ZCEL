//! Charts: what a chart part describes, the data its series read from the
//! book, and the chart laid out as plain marks (rectangles, lines,
//! polygons and text) that anything can paint: the window, a printed page.
//!
//! The common kinds are drawn: column and bar (clustered, stacked,
//! percent), line, area, pie and doughnut, scatter and bubble, radar,
//! stock and surface (seen from above), and combinations of those over a
//! category axis, with their data labels, trendlines, error bars, drop
//! and high-low lines, up/down bars and a secondary value axis; and the
//! kinds Excel 2016 brought, waterfall to sunburst ([`Extended`]). A
//! chart of another kind is laid out as a frame saying so.

#[cfg(test)]
mod axes_tests;
mod dates;
mod decor;
mod edit;
mod elements;
mod extended;
mod fit;
pub mod format;
mod forms;
mod layouts;
mod legend;
pub mod look;
pub mod origin;
pub mod palette;
pub mod parts;
pub mod pivot;
pub mod places;
mod radar;
mod recommend;
mod rotation;
pub mod solid;
pub mod styles;
mod surface;
mod switch;
mod thin;

pub use dates::DateUnit;
pub use decor::trend_name;
pub use edit::{AxisField, AxisPart, ChartInputError, ChartType, SeriesPart};
pub use elements::{
    ChartElement, ChartPart, ErrorChoice, LabelChoice, PlotLine, TitlePlace, TrendChoice,
};
pub use extended::{Bins, BoxOptions, Extended, ParentLabels};
pub use fit::{Fit, error_extents, fit};
pub use format::{Cast, Dash, Fade, FormatEdit, Ink, MarkerEdit, MarkerFormat, PartFormat, Takes};
pub use forms::{ChartChoice, ChartForm, Combo, SeriesForm, set_series_form};
pub use look::Face;
pub use parts::{Handles, Part, Parts, Step};
pub use pivot::{
    ButtonKind, ButtonPlace, ButtonSet, ButtonSpec, ButtonsShown, FieldButton, FieldButtons,
    PivotLink,
};
pub use places::{Along, Boxed, Place};
pub use recommend::Recommended;
pub use rotation::ViewField;

use crate::formula::{self, Expr};
use crate::{Book, CellError, CellRange, CellValue, NumberFormat, SheetId, format_general};

/// How the series of a plot share a category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Grouping {
    /// Side by side (bars) or each on its own (lines, areas).
    #[default]
    Standard,
    Stacked,
    /// Stacked, each category scaled to 100%.
    PercentStacked,
}

/// One kind of plot.
#[derive(Debug, Clone, PartialEq)]
pub enum PlotKind {
    /// Columns, or bars when `horizontal`. `gap` is the space between
    /// categories as a share of a bar's width, and `overlap` how much of
    /// its width a series' bar lies over the one before: all of it (1) for
    /// bars on one another, less than none (down to -1) for bars apart.
    Bar {
        horizontal: bool,
        grouping: Grouping,
        gap: f32,
        overlap: f32,
    },
    Line {
        grouping: Grouping,
        /// Points are marked unless a series says otherwise.
        markers: bool,
    },
    Area {
        grouping: Grouping,
    },
    /// A pie, or a doughnut with a hole of `hole` (0 to 1) of its radius.
    /// The first slice starts `first_angle` degrees clockwise from the top.
    Pie {
        hole: f32,
        first_angle: f32,
    },
    Scatter {
        lines: bool,
        markers: bool,
    },
    /// Points as bubbles of the area (or `by_width`, the width) of a
    /// third number; `scale` is their size against Excel's own.
    Bubble {
        scale: f32,
        by_width: bool,
        /// Bubbles of a size below zero are shown.
        negative: bool,
    },
    /// The categories around a middle, each series a line through its
    /// values, or a shape when `filled`.
    Radar {
        /// Points are marked unless a series says otherwise.
        markers: bool,
        filled: bool,
    },
    /// Prices: lines that are not drawn, seen through the plot's high-low
    /// lines and up/down bars ([`Plot::lines`]).
    Stock,
    /// Heights over a grid of categories and series, seen from above: in
    /// bands of colour, or as the lines between them (`wireframe`).
    Surface {
        wireframe: bool,
    },
    /// One of the kinds Excel 2016 brought.
    Extended(Extended),
    /// A kind zcel does not draw, by its element's name.
    Other(String),
}

impl PlotKind {
    /// Whether its series are lines, with a width and markers.
    pub fn is_lined(&self) -> bool {
        matches!(
            self,
            Self::Line { .. }
                | Self::Scatter { .. }
                | Self::Stock
                | Self::Radar { filled: false, .. }
        )
    }

    /// Whether its points have markers unless a series says otherwise.
    pub(crate) fn marked(&self) -> bool {
        match self {
            Self::Line { markers, .. }
            | Self::Scatter { markers, .. }
            | Self::Radar { markers, .. } => *markers,
            Self::Stock => true,
            _ => false,
        }
    }

    /// Whether its points stand at numbers along x rather than in
    /// categories.
    pub fn has_x_values(&self) -> bool {
        matches!(self, Self::Scatter { .. } | Self::Bubble { .. })
    }

    /// How its series share a category.
    pub fn grouping(&self) -> Grouping {
        match self {
            Self::Bar { grouping, .. } | Self::Line { grouping, .. } | Self::Area { grouping } => {
                *grouping
            }
            _ => Grouping::Standard,
        }
    }
}

/// What a plot draws between its series at each category (Add Chart
/// Element > Lines and Up/Down Bars).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlotLines {
    /// From the highest point down to the axis (line and area plots).
    pub drop: bool,
    /// From the highest point to the lowest (line and stock plots).
    pub high_low: bool,
    /// Bars from the first series to the last (line and stock plots).
    pub up_down: Option<UpDownBars>,
    /// From the end of each bar of a stack to the next stack's.
    pub series: bool,
}

/// Up/down bars.
#[derive(Debug, Clone, PartialEq)]
pub struct UpDownBars {
    /// The space between them as a share of a bar's width.
    pub gap: f32,
    /// The fill of bars where the last series is above the first, and of
    /// those where it is below, when the file sets one.
    pub up: Option<u32>,
    pub down: Option<u32>,
}

impl PlotLines {
    /// Whether two plots have the same lines and bars, bars without a
    /// colour of their own being as whatever the style paints them.
    pub fn same_as(&self, other: &Self) -> bool {
        let fill = |a: Option<u32>, b: Option<u32>| a.is_none() || b.is_none() || a == b;
        self.drop == other.drop
            && self.high_low == other.high_low
            && self.series == other.series
            && match (&self.up_down, &other.up_down) {
                (Some(a), Some(b)) => a.gap == b.gap && fill(a.up, b.up) && fill(a.down, b.down),
                (a, b) => a.is_none() && b.is_none(),
            }
    }
}

impl Default for UpDownBars {
    fn default() -> Self {
        Self {
            // As Excel's new ones have it.
            gap: 1.5,
            up: None,
            down: None,
        }
    }
}

/// Where a series gets text or numbers from: a formula naming cells, with
/// the values the file cached for it, or text written in the chart.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Source {
    pub formula: Option<String>,
    /// Which of the part's formulas this is, counting them in the order
    /// the file has them, so a save can write a changed one back.
    pub slot: Option<u32>,
    pub cached: Vec<Option<Datum>>,
    /// The number format the cache was saved with.
    pub format: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Datum {
    Number(f64),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Series {
    /// The series' place among the chart's, which picks its automatic
    /// colour.
    pub index: u32,
    pub name: Option<Source>,
    /// Category labels, or the x values of a scatter series.
    pub categories: Option<Source>,
    pub values: Option<Source>,
    /// How large the bubbles of a bubble series are; all alike without.
    pub sizes: Option<Source>,
    /// The fill, as `0xRRGGBB`, when the file sets one.
    pub fill: Option<u32>,
    /// The line colour, when the file sets one.
    pub line: Option<u32>,
    /// The line of a line or a scatter series is turned off. (Bars whose
    /// outline is turned off have no colour for one.)
    pub no_line: bool,
    /// Line width in points.
    pub line_width: Option<f32>,
    /// Whether points are marked, when the series says.
    pub markers: Option<bool>,
    /// A line or scatter series' line is smoothed.
    pub smooth: bool,
    /// Fills of single points, by index (pie slices, mostly) and in its
    /// order.
    pub point_fills: Vec<(u32, u32)>,
    /// What the file gives the series that zcel keeps without drawing.
    pub extras: SeriesExtras,
    /// How its labels, trendlines and error bars are drawn. Those that
    /// `extras` no longer counts (a kind changed to one without them)
    /// are not drawn.
    pub detail: SeriesDetail,
}

/// The data labels, trendlines and error bars of a series, as they are
/// drawn. A save writes them from the part as it was read, not from here.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SeriesDetail {
    pub labels: Option<DataLabels>,
    pub trendlines: Vec<Trendline>,
    pub error_bars: Vec<ErrorBars>,
    /// How far each slice of a pie is pulled out, in percent of its
    /// radius, and the slices with a distance of their own, in order.
    pub explosion: u32,
    pub exploded: Vec<(u32, u32)>,
}

/// `of` with what it says of each point in the order of the points, as
/// [`of_point`] has it: of one said twice, the first.
pub fn by_point<T>(mut of: Vec<(u32, T)>) -> Vec<(u32, T)> {
    of.sort_by_key(|(i, _)| *i);
    of.dedup_by_key(|(i, _)| *i);
    of
}

/// What `of`, in the order of the points, says of `point`. A file can say
/// something of each of very many points.
pub fn of_point<T>(of: &[(u32, T)], point: u32) -> Option<&T> {
    let at = of.binary_search_by_key(&point, |(i, _)| *i).ok()?;
    Some(&of[at].1)
}

impl SeriesDetail {
    /// How far slice `point` is pulled out, in percent of its radius.
    pub fn pulled(&self, point: u32) -> u32 {
        let own = of_point(&self.exploded, point);
        own.map_or(self.explosion, |by| *by).min(400)
    }

    /// Pulls slice `point` out so far, or every slice with none; says
    /// whether that changes anything.
    pub fn pull(&mut self, point: Option<u32>, by: u32) -> bool {
        let by = by.min(400);
        let was = (self.explosion, self.exploded.clone());
        match point {
            None => {
                self.explosion = by;
                self.exploded.clear();
            }
            Some(point) if self.pulled(point) != by => {
                self.exploded.retain(|(i, _)| *i != point);
                if by != self.explosion {
                    let at = self.exploded.partition_point(|(i, _)| *i < point);
                    self.exploded.insert(at, (point, by));
                }
            }
            Some(_) => {}
        }
        was != (self.explosion, self.exploded.clone())
    }
}

/// What a series' data labels show, and where.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DataLabels {
    pub value: bool,
    pub category: bool,
    pub series: bool,
    /// The point's share of the whole (pies).
    pub percent: bool,
    /// Where the file puts them; `None` for the kind's default, which a
    /// position the kind does not allow falls back to as well.
    pub position: Option<LabelPos>,
    /// Between the parts; Excel's own is ", ", a new line on a pie.
    pub separator: Option<String>,
    /// The number format, unless the labels follow the data's.
    pub format: Option<String>,
    /// Points whose own label is deleted, in order.
    pub hidden: Vec<u32>,
    /// The cells whose text the labels can say, a cell to a point, and
    /// whether they do (Excel's Value From Cells).
    pub cells: Option<Source>,
    pub from_cells: bool,
    /// The points whose label says something of its own, in order.
    pub own: Vec<(u32, Vec<LabelPiece>)>,
    /// Their boxes point at what they are of (Excel's Data Callout).
    pub callout: bool,
}

/// A part of what a label says of its own.
#[derive(Debug, Clone, PartialEq)]
pub enum LabelPiece {
    Text(String),
    /// One of what every label can say.
    Field(LabelField),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelField {
    Cells,
    Series,
    Category,
    Value,
    Percent,
}

impl DataLabels {
    /// Whether the labels show anything at all.
    pub fn shows(&self) -> bool {
        self.fields().next().is_some()
    }

    /// What they say of each point, in Excel's order.
    pub fn fields(&self) -> impl Iterator<Item = LabelField> {
        [
            (LabelField::Cells, self.from_cells && self.cells.is_some()),
            (LabelField::Series, self.series),
            (LabelField::Category, self.category),
            (LabelField::Value, self.value),
            (LabelField::Percent, self.percent),
        ]
        .into_iter()
        .filter_map(|(field, on)| on.then_some(field))
    }

    /// Gives the label of `point` words of its own, or with none what the
    /// others say. Says whether that changes anything.
    pub fn say(&mut self, point: u32, text: Option<&str>) -> bool {
        let new = text.map(|text| vec![LabelPiece::Text(text.to_owned())]);
        if of_point(&self.own, point) == new.as_ref() {
            return false;
        }
        self.own.retain(|(i, _)| *i != point);
        if let Some(new) = new {
            let at = self.own.partition_point(|(i, _)| *i < point);
            self.own.insert(at, (point, new));
        }
        true
    }

    /// Has the labels say the text of `cells`, or, with none, no longer.
    pub fn read_cells(&mut self, cells: Option<Source>) {
        self.from_cells = cells.is_some();
        // A changed formula keeps its place in the file.
        let slot = self.cells.as_ref().and_then(|c| c.slot);
        self.cells = cells.map(|cells| Source { slot, ..cells });
    }
}

/// Where a data label sits by its point (`dLblPos`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelPos {
    Center,
    InsideEnd,
    InsideBase,
    OutsideEnd,
    BestFit,
    Left,
    Right,
    Above,
    Below,
}

/// A trendline over a series.
#[derive(Debug, Clone, PartialEq)]
pub struct Trendline {
    pub kind: TrendKind,
    /// Its own name, for the legend.
    pub name: Option<String>,
    /// How far it runs past the last x and before the first.
    pub forward: f64,
    pub backward: f64,
    /// Where it crosses x = 0, when set.
    pub intercept: Option<f64>,
    pub color: Option<u32>,
    /// Line width in points.
    pub width: Option<f32>,
    /// Drawn dotted or dashed rather than solid.
    pub dashed: bool,
    /// Its label shows the equation, and R².
    pub equation: bool,
    pub r_squared: bool,
    /// The label's number format, unless General.
    pub format: Option<String>,
}

impl Default for Trendline {
    fn default() -> Self {
        Self {
            kind: TrendKind::Linear,
            name: None,
            forward: 0.,
            backward: 0.,
            intercept: None,
            color: None,
            width: None,
            dashed: false,
            equation: false,
            r_squared: false,
            format: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrendKind {
    Linear,
    Exponential,
    Logarithmic,
    /// Of order 2 to 6.
    Polynomial(u8),
    Power,
    /// Over this many points.
    MovingAverage(u32),
}

/// Error bars on a series.
#[derive(Debug, Clone, PartialEq)]
pub struct ErrorBars {
    /// Along the x values (scatter charts) rather than the values.
    pub along_x: bool,
    pub plus: bool,
    pub minus: bool,
    pub amount: ErrorAmount,
    pub no_end_cap: bool,
    pub color: Option<u32>,
    /// Line width in points.
    pub width: Option<f32>,
}

impl ErrorBars {
    /// The colour of those Excel adds.
    pub const COLOR: u32 = 0x595959;
}

/// How far error bars reach (`errValType`).
#[derive(Debug, Clone, PartialEq)]
pub enum ErrorAmount {
    Fixed(f64),
    /// A percentage of each value.
    Percent(f64),
    /// This many standard deviations of the series, about its mean.
    StdDev(f64),
    StdErr,
    /// Read from cells, or written in the chart. A formula here is kept
    /// up to date in `Chart::other_formulas`, under its slot.
    Custom {
        plus: Option<Source>,
        minus: Option<Source>,
    },
}

/// The data labels, trendlines and error bars a series has in its file.
/// A save keeps them, across a change of kind too wherever the new kind
/// can have them; `SeriesDetail` says how they are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SeriesExtras {
    /// Its points are labelled.
    pub labels: bool,
    pub trendlines: u32,
    /// Error bars along the values.
    pub error_bars: u32,
    /// Error bars along the x values, which only a scatter chart has.
    pub x_error_bars: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plot {
    pub kind: PlotKind,
    pub series: Vec<Series>,
    /// Each point gets its own colour (pies; bars with one series).
    pub vary_colors: bool,
    /// The plot is drawn against the second pair of axes (a secondary
    /// axis), with a value axis of its own on the far side.
    pub secondary: bool,
    pub lines: PlotLines,
}

impl Plot {
    /// A plot of `kind` drawing `series` on the primary axes.
    pub fn new(kind: PlotKind, series: Vec<Series>) -> Self {
        Self {
            kind,
            series,
            vary_colors: false,
            secondary: false,
            lines: PlotLines::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegendPos {
    Right,
    Left,
    Top,
    Bottom,
}

/// What the file says about an axis.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AxisOptions {
    /// The title written on the axis, or the cell it is read from.
    pub title: Option<Source>,
    pub deleted: bool,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub major_unit: Option<f64>,
    /// How far apart the minor gridlines and tick marks of a value axis
    /// are; a fifth of the major unit when not said.
    pub minor_unit: Option<f64>,
    pub gridlines: bool,
    /// Lighter lines between those.
    pub minor_gridlines: bool,
    /// Its tick marks; `None` leaves them to the chart's style.
    pub ticks: Option<TickMark>,
    /// The marks between those.
    pub minor_ticks: Option<TickMark>,
    /// What a value axis' labels count in (1000 for thousands).
    pub units: Option<f64>,
    /// Whether the chart says so beside the axis.
    pub units_label: bool,
    /// The number format of its labels, unless they follow the data's.
    pub format: Option<String>,
    /// The axis runs the other way (`orientation="maxMin"`).
    pub reversed: bool,
    /// How far apart the bars along a category axis are, in widths of a
    /// bar, where the axis says so (the [`Extended`] kinds) and it is not
    /// what Excel gives the kind.
    pub gap: Option<f32>,
    /// The base of a logarithmic value axis, whose steps multiply.
    pub log: Option<f64>,
    /// Where it crosses the other axis of its pair.
    pub crosses: Crossing,
    /// Which side of the plot its labels are on.
    pub labels: LabelSide,
    /// Whether a category axis is one of dates.
    pub kind: AxisKind,
    /// What the places of one of dates are apart, where the file says so.
    pub base_unit: Option<DateUnit>,
    /// What the major unit of an axis of dates counts in; its places when
    /// not said.
    pub major_time: Option<DateUnit>,
    /// And the minor one.
    pub minor_time: Option<DateUnit>,
}

/// What the categories along an axis are taken for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AxisKind {
    /// Dates where the cells are dates, and else words.
    #[default]
    Auto,
    Text,
    Date,
}

/// The units an axis' labels can count in by name: as a file has them, as
/// Excel lists them, and what they are.
pub const UNITS: [(&str, &str, f64); 9] = [
    ("hundreds", "Hundreds", 1e2),
    ("thousands", "Thousands", 1e3),
    ("tenThousands", "10000", 1e4),
    ("hundredThousands", "100000", 1e5),
    ("millions", "Millions", 1e6),
    ("tenMillions", "10000000", 1e7),
    ("hundredMillions", "100000000", 1e8),
    ("billions", "Billions", 1e9),
    ("trillions", "Trillions", 1e12),
];

/// Where an axis crosses the other one of its pair.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Crossing {
    /// At zero, or at whichever end is nearest to it.
    #[default]
    Auto,
    Min,
    Max,
    /// At a value, or before a category counted from 1.
    At(f64),
}

/// Where the labels of an axis are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LabelSide {
    /// Beside the axis, wherever that crosses the other.
    #[default]
    Near,
    /// Along the side of the plot where the other axis starts, or ends.
    Low,
    High,
    None,
}

/// What a chart draws for a blank cell among its values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Blanks {
    #[default]
    Gap,
    Zero,
    /// A line goes on to the next value.
    Joined,
}

/// Where an axis has a mark at each step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TickMark {
    None,
    Inside,
    Outside,
    Cross,
}

impl AxisOptions {
    /// An axis that is not shown, as a secondary category axis is until it
    /// is asked for.
    pub fn hidden() -> Self {
        Self {
            deleted: true,
            ..Self::default()
        }
    }

    /// A secondary value axis as Excel makes one: at the far end of its
    /// categories, facing the primary one.
    pub fn facing() -> Self {
        Self {
            crosses: Crossing::Max,
            ..Self::default()
        }
    }

    /// The units its labels count in, if they are any to count in.
    pub fn counted_in(&self) -> Option<f64> {
        self.units.filter(|u| u.is_finite() && *u > 0.)
    }

    /// What the chart says beside the axis of what its labels count in.
    pub fn units_text(&self) -> Option<String> {
        let units = self.counted_in().filter(|_| self.units_label)?;
        let named = UNITS.iter().find(|(_, _, of)| *of == units);
        Some(match named {
            Some((_, name, _)) if !name.starts_with('1') => (*name).to_owned(),
            _ => format!("x {}", format_general(units)),
        })
    }

    /// Whether two axes say the same, tick marks one of them leaves to the
    /// style being as the other has them, and a title read from a cell being the
    /// same whatever its place in the file and its cache.
    pub fn same_as(&self, other: &Self) -> bool {
        let bare = |a: &Self| {
            let mut a = a.clone();
            if let Some(t) = a.title.as_mut().filter(|t| t.formula.is_some()) {
                t.slot = None;
                t.cached.clear();
                t.format = None;
            }
            // Written on the axis where it is; the unit is worked out.
            (a.kind, a.base_unit) = Default::default();
            a
        };
        let (mut a, b) = (bare(self), bare(other));
        if a.ticks.is_none() || b.ticks.is_none() {
            a.ticks = b.ticks;
        }
        if a.minor_ticks.is_none() || b.minor_ticks.is_none() {
            a.minor_ticks = b.minor_ticks;
        }
        a == b
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Chart {
    /// The title written in the chart, or the formula it is read from.
    pub title: Option<Source>,
    /// No title is shown when the chart has none of its own.
    pub auto_title_deleted: bool,
    /// The title lies over the plot, which has the room it would take.
    pub title_overlay: bool,
    pub plots: Vec<Plot>,
    pub legend: Option<LegendPos>,
    /// The legend lies over the plot, which has the room it would take.
    pub legend_overlay: bool,
    /// The entries deleted from the legend, by their places in it, in
    /// order (`c:legendEntry` with `c:delete`).
    pub legend_hidden: Vec<u32>,
    pub category_axis: AxisOptions,
    pub value_axis: AxisOptions,
    /// The value axis of the plots on the secondary axes.
    pub secondary_value_axis: AxisOptions,
    /// Their category (or x) axis, not shown unless asked for.
    pub secondary_category_axis: AxisOptions,
    /// The theme's six accent colours, which series take in turn.
    pub accents: [u32; 6],
    /// The theme's other colours: light 1, dark 1, light 2 and dark 2.
    pub grounds: [u32; 4],
    /// The Change Colors palette (Excel's `ChartColor`, the number its
    /// colours part has), which gives series without a colour of their
    /// own theirs.
    pub palette: u32,
    /// Excel's numbered chart style (`ChartStyle`, the `id` of the style
    /// part beside the chart), which formats the whole chart; `None` for
    /// a chart without one. See [`styles`].
    pub style: Option<u32>,
    /// Rows and columns that are hidden are left out.
    pub visible_only: bool,
    /// What a blank cell is drawn as.
    pub blanks: Blanks,
    /// The part's formulas that no source above holds (an axis title read
    /// from a cell, error bars...), by slot: they follow the cells too.
    pub other_formulas: Vec<(u32, String)>,
    /// The table of the values under the plot, if it has one.
    pub data_table: Option<DataTable>,
    /// How its parts are painted, as its file or its style says.
    pub painted: look::Painted,
    /// What was set by hand on single parts since the chart was read or
    /// made, which a writer puts into those parts of its file
    /// ([`Chart::format_part`]).
    pub formats: Vec<(Part, PartFormat)>,
    /// Where its parts were put by hand, in the parts' order; the others
    /// are where the layout puts them.
    pub places: Vec<(Part, Place)>,
    /// The part of the file it was read from.
    pub origin: origin::Origin,
    /// The PivotTable it is a PivotChart of. Its series then draw what
    /// was last read from the table, not the cells of their formulas,
    /// which take in the table's totals.
    pub pivot: Option<PivotLink>,
    /// How it is turned and seen, for a chart in three dimensions. Such a
    /// chart has one plot.
    pub view: Option<solid::View3d>,
}

/// A chart's data table: each series' values in a row under the
/// categories they are of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DataTable {
    /// Each row starts with its series' key, as in the legend.
    pub keys: bool,
}

impl Chart {
    /// The chart with each of its formulas put through `rewrite`, or
    /// `None` if that changes none of them. A source whose cells are now
    /// gone (its formula only `#REF!`) holds what Excel caches for one: a
    /// name or title reads `#REF!`, values the single number 1, and
    /// categories nothing.
    pub fn with_formulas(&self, rewrite: &dyn Fn(&str) -> String) -> Option<Self> {
        let mut chart = self.clone();
        let mut changed = false;
        let mut apply = |formula: &mut String| {
            let new = rewrite(formula);
            if new != *formula {
                *formula = new;
                changed = true;
                return true;
            }
            false
        };
        let text = [Some(Datum::Text(CellError::Ref.to_string()))];
        let number = [Some(Datum::Number(1.))];
        let mut source = |source: &mut Option<Source>, gone: &[Option<Datum>]| {
            let Some(source) = source else { return };
            let Some(formula) = source.formula.as_mut() else {
                return;
            };
            if apply(formula) && reads_nothing(formula) {
                source.cached = gone.to_vec();
                source.format = None;
            }
        };
        source(&mut chart.title, &text);
        for axis in [
            &mut chart.category_axis,
            &mut chart.value_axis,
            &mut chart.secondary_value_axis,
            &mut chart.secondary_category_axis,
        ] {
            source(&mut axis.title, &text);
        }
        for series in chart.plots.iter_mut().flat_map(|p| &mut p.series) {
            source(&mut series.name, &text);
            source(&mut series.categories, &[]);
            source(&mut series.values, &number);
            source(&mut series.sizes, &number);
            if let Some(labels) = &mut series.detail.labels {
                source(&mut labels.cells, &[]);
            }
        }
        chart
            .other_formulas
            .iter_mut()
            .for_each(|(_, f)| _ = apply(f));
        changed.then_some(chart)
    }

    /// Puts what `values` gives in place of each part of the chart that
    /// reads cells; it is asked with whether the part is text, whatever
    /// the cells hold. The chart then reads no cells.
    pub(crate) fn write_values_in(&mut self, values: &dyn Fn(&Source, bool) -> Source) {
        let write = |source: &mut Option<Source>, text: bool| {
            if let Some(source) = source.as_mut().filter(|s| s.formula.is_some()) {
                *source = values(source, text);
            }
        };
        write(&mut self.title, true);
        for axis in [
            &mut self.category_axis,
            &mut self.value_axis,
            &mut self.secondary_value_axis,
            &mut self.secondary_category_axis,
        ] {
            write(&mut axis.title, true);
        }
        for series in self.plots.iter_mut().flat_map(|p| &mut p.series) {
            write(&mut series.name, true);
            write(&mut series.categories, false);
            write(&mut series.values, false);
            write(&mut series.sizes, false);
            if let Some(labels) = &mut series.detail.labels {
                write(&mut labels.cells, true);
            }
        }
        self.other_formulas.clear();
    }

    /// The chart's formulas that have a place in the file, by slot.
    pub fn formulas(&self) -> Vec<(u32, &str)> {
        let series = self.plots.iter().flat_map(|p| &p.series).flat_map(|s| {
            s.name
                .iter()
                .chain(s.categories.iter())
                .chain(s.values.iter())
                .chain(s.sizes.iter())
                .chain(s.detail.labels.iter().filter_map(|l| l.cells.as_ref()))
        });
        self.title
            .iter()
            .chain(self.axes().into_iter().filter_map(|a| a.title.as_ref()))
            .chain(series)
            .filter_map(|s| Some((s.slot?, s.formula.as_deref()?)))
            .chain(self.other_formulas.iter().map(|(i, f)| (*i, f.as_str())))
            .collect()
    }
}

/// Whether a chart's formula reads no cells, its reference gone:
/// `#REF!`, or `Data!#REF!`.
pub fn reads_nothing(formula: &str) -> bool {
    let gone = CellError::Ref.to_string();
    formula == gone || formula.ends_with(&format!("!{gone}"))
}

impl Default for Chart {
    fn default() -> Self {
        Self {
            title: None,
            auto_title_deleted: false,
            title_overlay: false,
            plots: Vec::new(),
            legend: None,
            legend_overlay: false,
            legend_hidden: Vec::new(),
            category_axis: AxisOptions::default(),
            value_axis: AxisOptions::default(),
            secondary_value_axis: AxisOptions::facing(),
            secondary_category_axis: AxisOptions::hidden(),
            accents: OFFICE_ACCENTS,
            grounds: [0xFFFFFF, 0x000000, 0xE7E6E6, 0x44546A],
            palette: palette::DEFAULT_PALETTE,
            style: None,
            visible_only: true,
            blanks: Blanks::Gap,
            other_formulas: Vec::new(),
            data_table: None,
            painted: look::Painted::default(),
            formats: Vec::new(),
            places: Vec::new(),
            origin: origin::Origin::default(),
            pivot: None,
            view: None,
        }
    }
}

/// The accent colours of the Office theme.
pub const OFFICE_ACCENTS: [u32; 6] = [0x4472C4, 0xED7D31, 0xA5A5A5, 0xFFC000, 0x5B9BD5, 0x70AD47];

/// A series with the data it reads, as of now.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SeriesData {
    pub name: String,
    pub categories: Vec<String>,
    /// Every level of the categories of an [`Extended`] kind or a
    /// PivotChart, the outermost first; empty for the others.
    pub levels: Vec<Vec<String>>,
    /// The categories as numbers, for scatter plots and axes of dates.
    pub xs: Vec<Option<f64>>,
    /// How its categories show their dates, where they are dates.
    pub dates: Option<(NumberFormat, crate::format::DateSystem)>,
    pub values: Vec<Option<f64>>,
    /// The sizes of a bubble series' bubbles; empty for all alike.
    pub sizes: Vec<Option<f64>>,
    /// The text of the cells its labels say.
    pub notes: Vec<String>,
    /// The number format of its first value cell.
    pub format: Option<NumberFormat>,
    /// What each of its custom error bars reads, in the order of
    /// `SeriesDetail::error_bars`.
    pub errors: Vec<ErrorValues>,
}

/// What custom error bars read for each point: minus, then plus.
pub type ErrorValues = (Vec<Option<f64>>, Vec<Option<f64>>);

/// One level of categories: the column or row it is in, and what
/// [`Book::chart_source`] reads there.
type ChartLevel = (u32, Vec<(Option<f64>, String)>);

/// What a chart's series read, plot by plot and series by series.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChartData {
    pub title: Option<String>,
    /// The titles of the axes that are read from cells, in the order of
    /// [`Chart::axes`], as the cells show them now.
    pub axis_titles: [Option<String>; 4],
    pub plots: Vec<Vec<SeriesData>>,
    /// The number format of the first value cell, for the value axis.
    pub value_format: Option<NumberFormat>,
    /// The buttons a PivotChart has for its table's fields.
    pub buttons: Option<ButtonsShown>,
}

impl Book {
    /// The cells a chart formula names, in reading order: a range, several
    /// in parentheses, or a defined name for either.
    pub(crate) fn chart_ranges(
        &self,
        sheet: SheetId,
        text: &str,
    ) -> Option<Vec<(SheetId, CellRange)>> {
        let text = text.trim().trim_start_matches('=');
        let expr = formula::parse_with(text, &|n| self.worksheet_by_name(n)).ok()?;
        let mut out = Vec::new();
        self.collect_chart_ranges(sheet, &expr, &mut out, 0)?;
        Some(out)
    }

    fn collect_chart_ranges(
        &self,
        sheet: SheetId,
        expr: &Expr,
        out: &mut Vec<(SheetId, CellRange)>,
        depth: u8,
    ) -> Option<()> {
        match expr {
            Expr::Ref(at) => out.push((sheet, CellRange::single(*at))),
            Expr::Range(r) => out.push((sheet, *r)),
            Expr::SheetRef(s, r) => out.push((*s, *r)),
            Expr::Union(parts) => {
                for part in parts.iter() {
                    self.collect_chart_ranges(sheet, part, out, depth)?;
                }
            }
            Expr::Name(name) if depth < 8 => out.push(self.name_target(sheet, name)?),
            Expr::SheetName(s, name) if depth < 8 => out.push(self.name_target(*s, name)?),
            _ => return None,
        }
        Some(())
    }

    /// What a source holds now: the cells its formula names, hidden rows
    /// and columns left out when `visible_only`, or what the file cached
    /// when the formula names nothing zcel can read. Each item is the
    /// number in the cell, if it is one, and the text the cell shows.
    pub fn chart_source(
        &self,
        sheet: SheetId,
        source: &Source,
        visible_only: bool,
    ) -> (Vec<(Option<f64>, String)>, Option<NumberFormat>) {
        self.chart_start(sheet, source, visible_only, usize::MAX)
    }

    /// The first `most` items [`Book::chart_source`] gives; no more cells
    /// are read.
    pub(crate) fn chart_start(
        &self,
        sheet: SheetId,
        source: &Source,
        visible_only: bool,
        most: usize,
    ) -> (Vec<(Option<f64>, String)>, Option<NumberFormat>) {
        self.chart_cells(sheet, source, visible_only, most, |value| match value {
            CellValue::Number(n) => Some(*n),
            _ => None,
        })
    }

    /// [`Book::chart_source`] for what a chart plots: words (those of a
    /// formula that gives none too) and errors stand at zero and `TRUE` at
    /// one, as in Excel; only a blank cell and `#N/A` leave a gap.
    pub fn chart_values(
        &self,
        sheet: SheetId,
        source: &Source,
        visible_only: bool,
    ) -> (Vec<(Option<f64>, String)>, Option<NumberFormat>) {
        self.chart_cells(
            sheet,
            source,
            visible_only,
            usize::MAX,
            |value| match value {
                CellValue::Number(n) => Some(*n),
                CellValue::Bool(b) => Some(f64::from(u8::from(*b))),
                CellValue::Error(crate::CellError::NA) => None,
                CellValue::Text(_) | CellValue::Error(_) | CellValue::Picture(_) => Some(0.),
            },
        )
    }

    fn chart_cells(
        &self,
        sheet: SheetId,
        source: &Source,
        visible_only: bool,
        most: usize,
        number: impl Fn(&CellValue) -> Option<f64>,
    ) -> (Vec<(Option<f64>, String)>, Option<NumberFormat>) {
        let ranges = source
            .formula
            .as_deref()
            .and_then(|f| self.chart_ranges(sheet, f));
        let Some(ranges) = ranges else {
            let items = source
                .cached
                .iter()
                .take(most)
                .map(|d| match d {
                    Some(Datum::Number(n)) => (Some(*n), format_general(*n)),
                    Some(Datum::Text(t)) => (None, t.clone()),
                    None => (None, String::new()),
                })
                .collect();
            let format = source.format.as_deref().map(NumberFormat::new);
            return (items, format);
        };
        let mut items = Vec::new();
        let mut format = None;
        for (s, range) in ranges {
            // A whole column or row stops where the sheet's cells do.
            let used = self.used_range(s);
            let end_row = range
                .end
                .row
                .min(used.map_or(0, |u| u.end.row).max(range.start.row));
            let end_col = range
                .end
                .col
                .min(used.map_or(0, |u| u.end.col).max(range.start.col));
            for row in range.start.row..=end_row {
                if visible_only && self.is_row_hidden(s, row) {
                    continue;
                }
                for col in range.start.col..=end_col {
                    if visible_only && self.is_col_hidden(s, col) {
                        continue;
                    }
                    if items.len() >= most {
                        return (items, format);
                    }
                    let at = crate::CellRef::new(row, col);
                    let number = self.get(s, at).and_then(&number);
                    if format.is_none() && number.is_some() {
                        format = self.format_at(s, at).cloned();
                    }
                    items.push((number, self.display(s, at).unwrap_or_default()));
                }
            }
        }
        (items, format)
    }

    /// The levels of a series' categories, each a column beside the
    /// others (or a row, where the values run along one), with where it
    /// is: none when the categories are not one block of cells.
    fn chart_levels(&self, sheet: SheetId, series: &Series, visible_only: bool) -> Vec<ChartLevel> {
        let block = |source: &Option<Source>| -> Option<(SheetId, CellRange)> {
            let formula = source.as_ref()?.formula.as_deref()?;
            match self.chart_ranges(sheet, formula)?.as_slice() {
                [one] => Some(*one),
                _ => None,
            }
        };
        let Some((of, cells)) = block(&series.categories) else {
            return Vec::new();
        };
        let along_row = block(&series.values).is_some_and(|(_, r)| r.rows() == 1 && r.cols() > 1);
        let lines = match along_row {
            true => cells.start.row..=cells.end.row,
            false => cells.start.col..=cells.end.col,
        };
        lines
            // Excel's own limit is far below this.
            .take(256)
            .map(|line| {
                let mut range = cells;
                if along_row {
                    (range.start.row, range.end.row) = (line, line);
                } else {
                    (range.start.col, range.end.col) = (line, line);
                }
                let at = format!(
                    "{}!{}",
                    formula::quote_sheet_name(self.sheet_name(of)),
                    crate::print::absolute_range(range)
                );
                let source = Source::reading(at);
                (line, self.chart_source(sheet, &source, visible_only).0)
            })
            .collect()
    }

    /// The data of a chart on `sheet`, read from the cells as they are.
    pub fn chart_data(&self, sheet: SheetId, chart: &Chart) -> ChartData {
        if let Some(link) = &chart.pivot {
            // The part of the table it draws, as last worked out.
            let mut data = self.chart_data(sheet, &chart.reading_nothing());
            for series in data.plots.iter_mut().flatten() {
                series.levels.clone_from(&link.levels);
            }
            data.buttons = self.field_buttons_of(chart);
            return data;
        }
        let text = |source: &Source| -> String {
            self.chart_source(sheet, source, false)
                .0
                .into_iter()
                .map(|(_, text)| text)
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let mut value_format = None;
        let plots = chart
            .plots
            .iter()
            .map(|plot| {
                plot.series
                    .iter()
                    .map(|series| {
                        let levels = match &plot.kind {
                            PlotKind::Extended(_) => {
                                self.chart_levels(sheet, series, chart.visible_only)
                            }
                            _ => Vec::new(),
                        };
                        let (cats, shown) = series.categories.as_ref().map_or_else(
                            || (Vec::new(), None),
                            |s| match levels.last() {
                                Some((_, inner)) if levels.len() > 1 => (inner.clone(), None),
                                _ => self.chart_source(sheet, s, chart.visible_only),
                            },
                        );
                        let (values, format) = series.values.as_ref().map_or_else(
                            || (Vec::new(), None),
                            |s| self.chart_values(sheet, s, chart.visible_only),
                        );
                        if value_format.is_none() {
                            value_format = format.clone();
                        }
                        // Custom error bars read their cells, by the
                        // formula kept up to date under its slot.
                        let numbers = |source: &Option<Source>| -> Vec<Option<f64>> {
                            let Some(source) = source else {
                                return Vec::new();
                            };
                            let mut source = source.clone();
                            if let Some(f) = source.slot.and_then(|slot| {
                                chart.other_formulas.iter().find(|(s, _)| *s == slot)
                            }) {
                                source.formula = Some(f.1.clone());
                            }
                            self.chart_source(sheet, &source, chart.visible_only)
                                .0
                                .into_iter()
                                .map(|(n, _)| n)
                                .collect()
                        };
                        let errors = series
                            .detail
                            .error_bars
                            .iter()
                            .map(|e| match &e.amount {
                                ErrorAmount::Custom { plus, minus } => {
                                    (numbers(minus), numbers(plus))
                                }
                                _ => (Vec::new(), Vec::new()),
                            })
                            .collect();
                        SeriesData {
                            name: series
                                .name
                                .as_ref()
                                .map(text)
                                .filter(|n| !n.is_empty())
                                .unwrap_or_else(|| {
                                    format!("Series{}", u64::from(series.index) + 1)
                                }),
                            dates: shown
                                .filter(NumberFormat::has_calendar_date)
                                .map(|f| (f, self.date_system())),
                            // With a word among them the points are
                            // numbered, as Excel does.
                            xs: if cats.iter().any(|(n, t)| n.is_none() && !t.is_empty()) {
                                Vec::new()
                            } else {
                                cats.iter().map(|(n, _)| *n).collect()
                            },
                            categories: cats.into_iter().map(|(_, t)| t).collect(),
                            levels: match &plot.kind {
                                PlotKind::Extended(_) => levels
                                    .into_iter()
                                    .map(|(_, level)| level.into_iter().map(|(_, t)| t).collect())
                                    .collect(),
                                _ => Vec::new(),
                            },
                            values: values.into_iter().map(|(n, _)| n).collect(),
                            sizes: numbers(&series.sizes),
                            notes: series
                                .labels()
                                .and_then(|l| l.cells.as_ref())
                                .map(|cells| {
                                    let (said, _) =
                                        self.chart_source(sheet, cells, chart.visible_only);
                                    said.into_iter().map(|(_, text)| text).collect()
                                })
                                .unwrap_or_default(),
                            format,
                            errors,
                        }
                    })
                    .collect()
            })
            .collect();
        let axis_title = |axis: &AxisOptions| {
            axis.title
                .as_ref()
                .filter(|t| t.formula.is_some())
                .map(text)
                .filter(|t| !t.is_empty())
        };
        ChartData {
            title: chart.title.as_ref().map(text).filter(|t| !t.is_empty()),
            axis_titles: chart.axes().map(axis_title),
            plots,
            value_format,
            buttons: None,
        }
    }
}

// ---- Layout --------------------------------------------------------------

/// How text sits on its position along the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
}

/// One thing to paint. Positions are in pixels from the chart's top-left
/// corner; colours are `0xRRGGBB`.
#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        fill: Option<u32>,
        /// Colour and width of an outline.
        stroke: Option<(u32, f32)>,
    },
    Line {
        points: Vec<(f32, f32)>,
        color: u32,
        width: f32,
    },
    Polygon {
        points: Vec<(f32, f32)>,
        fill: u32,
    },
    /// One line of text; `y` is its top.
    Text {
        x: f32,
        y: f32,
        text: String,
        size: f32,
        face: Face,
        color: u32,
        align: Align,
    },
    /// One line of text turned `degrees` clockwise about its middle, which
    /// is at (`x`, `y`).
    Turned {
        x: f32,
        y: f32,
        text: String,
        size: f32,
        face: Face,
        color: u32,
        degrees: f32,
    },
}

/// The size of a chart's title, and of the text of its other parts: 14
/// and 9 points.
const TITLE_SIZE: f32 = 56. / 3.;
const LABEL_SIZE: f32 = 12.;
/// Excel's margin round what a chart shows, and the room beside the plot
/// left of the axis' labels and between them and the plot.
const MARGIN: f32 = 15.4;
const SIDE: f32 = 8.8;
const BESIDE: f32 = 10.9;
/// Height of a line of text as a multiple of its size.
const LINE: f32 = 1.3;
/// The room between the text of a title and the box a selection draws
/// round it.
const TITLE_PAD: (f32, f32) = (6., 3.);

/// The automatic colour of the `index`th series or point in the default
/// palette: the accents in turn, then darker and lighter rounds of them,
/// as Excel varies them.
pub fn automatic_color(accents: &[u32; 6], index: u32) -> u32 {
    palette::tone(palette::DEFAULT_PALETTE, index, index, 1).rgb(accents)
}

impl Chart {
    /// The chart's axes: category, value, secondary value, secondary
    /// category.
    pub fn axes(&self) -> [&AxisOptions; 4] {
        [
            &self.category_axis,
            &self.value_axis,
            &self.secondary_value_axis,
            &self.secondary_category_axis,
        ]
    }

    /// The colour the chart's palette gives the series of `index`: by
    /// index, or for a monochromatic palette by its place among them all.
    pub fn automatic_tone(&self, index: u32) -> palette::Tone {
        let count = self.all_series().count() as u32;
        let place = self
            .all_series()
            .position(|s| s.index == index)
            .map_or(index, |p| p as u32);
        palette::tone(self.palette, index, place, count)
    }

    /// [`Chart::automatic_tone`] as `0xRRGGBB`.
    pub fn automatic_color(&self, index: u32) -> u32 {
        self.automatic_tone(index).rgb(&self.accents)
    }

    /// The colour the palette gives point `point` of `count`, in a series
    /// whose points vary.
    pub fn automatic_point_tone(&self, point: u32, count: u32) -> palette::Tone {
        palette::tone(self.palette, point, point, count)
    }
}

/// Round numbers for an axis covering `lo..=hi`: where it starts, where
/// it ends and the step between labels, as Excel 365 picks them for an
/// axis with room for ten steps. Starts at zero unless the values sit in a
/// narrow band well away from it.
pub fn nice_scale(lo: f64, hi: f64, opts: &AxisOptions) -> (f64, f64, f64) {
    axis_scale(lo, hi, opts, 0.05, 10)
}

/// The most steps a value axis up a plot `length` pixels high has.
fn steps_up(length: f32) -> u32 {
    let steps = (length * 0.75 / 12.5).max(0.) as u32;
    (if steps <= 3 {
        steps.saturating_sub(1)
    } else {
        steps
    })
    .clamp(1, 10)
}

/// The most steps a value axis along a plot `length` pixels wide has.
fn steps_along(length: f32) -> u32 {
    ((length * 0.75 / 30.).max(0.) as u32).clamp(1, 10)
}

/// The smallest of 1, 2 and 5 times a power of ten that is `raw` or more.
fn nice_step(raw: f64) -> f64 {
    let power = 10f64.powf(raw.log10().floor());
    let unit = raw / power * (1. - 1e-9);
    power
        * if unit <= 1. {
            1.
        } else if unit <= 2. {
            2.
        } else if unit <= 5. {
            5.
        } else {
            10.
        }
}

/// The largest number an axis is made for: its steps go on beyond it.
const MOST: f64 = 1e307;

/// [`nice_scale`], with `room` left beyond the values as a share of what
/// they span, which is none on a radar chart or a surface, and `most`
/// steps between where the values with their room start and end.
fn axis_scale(lo: f64, hi: f64, opts: &AxisOptions, room: f64, most: u32) -> (f64, f64, f64) {
    // Held where what the axis spans, and its room, is still a number: a
    // cell can hold 9.99E+307 and another its opposite.
    let held = |v: f64| v.clamp(-MOST, MOST);
    let bound = |v: Option<f64>| v.filter(|v| !v.is_nan()).map(held);
    let opts = &AxisOptions {
        min: bound(opts.min),
        max: bound(opts.max),
        major_unit: opts.major_unit.filter(|u| u.is_finite()).map(held),
        ..AxisOptions::default()
    };
    let (mut lo, mut hi) = if lo.is_finite() && hi.is_finite() && lo <= hi {
        (held(lo), held(hi))
    } else {
        (0., 1.)
    };
    if lo == 0. && hi == 0. {
        return (
            opts.min.unwrap_or(0.),
            opts.max.unwrap_or(1.),
            opts.major_unit.filter(|u| *u > 0.).unwrap_or(0.1),
        );
    }
    // Zero is in view unless the values vary by less than a sixth of
    // their size.
    let narrow = lo < hi && (hi - lo) < hi.abs().max(lo.abs()) / 6.;
    let values = hi - lo;
    if lo > 0. && !narrow {
        lo = 0.;
    }
    if hi < 0. && !narrow {
        hi = 0.;
    }
    // Room beyond the values: a narrow band's side towards zero has half
    // of what it spans.
    let pad = (hi - lo) * room;
    let wide = if room > 0. { values / 2. } else { 0. };
    let top = match hi {
        _ if hi > 0. => hi + pad,
        _ if hi < 0. => hi + wide,
        _ => hi,
    };
    let bottom = match lo {
        _ if lo < 0. => lo - pad,
        _ if lo > 0. => lo - wide,
        _ => lo,
    };
    let span = opts.max.unwrap_or(top) - opts.min.unwrap_or(bottom);
    let span = if span > 0. { span } else { top - bottom };
    let step = opts
        .major_unit
        // One too small to count in is as none.
        .filter(|u| *u > 0. && span / *u < 1e12)
        .unwrap_or_else(|| nice_step(span / f64::from(most.max(1))));
    // Whole steps, clear of the dust multiplying leaves.
    let places = (3. - step.log10().floor()).max(12.);
    let clean = |v: f64| {
        let power = 10f64.powf(places);
        match v * power {
            scaled if scaled.is_finite() && power.is_finite() => scaled.round() / power,
            _ => v,
        }
    };
    let start = opts
        .min
        .unwrap_or_else(|| clean((bottom / step + 1e-9).floor() * step));
    let mut end = opts
        .max
        .unwrap_or_else(|| clean((top / step - 1e-9).ceil() * step));
    if end <= start {
        end = start + step;
    }
    (start, end, step)
}

/// The values an axis is labelled at, from its scale.
fn steps((start, end, step): (f64, f64, f64)) -> Vec<f64> {
    let n = ((end - start) / step).round().clamp(1., 200.) as usize;
    (0..=n).map(|i| start + step * i as f64).collect()
}

/// The text at `v` on a value axis labelled every `step`: in the axis'
/// own number format, or the data's (`data`).
fn axis_label(axis: &AxisOptions, data: Option<&NumberFormat>, step: f64, v: f64) -> String {
    // Clear of the dust that adding steps leaves.
    let v = Some((v / step).round() * step)
        .filter(|v| v.is_finite())
        .unwrap_or(v)
        / axis.counted_in().unwrap_or(1.);
    let own = axis
        .format
        .as_deref()
        .filter(|f| !f.eq_ignore_ascii_case("general"))
        .map(NumberFormat::new);
    match own.as_ref().or(data) {
        Some(f) if !f.is_general() => f.format(v),
        _ => format_general(v),
    }
}

/// The width a lined series is drawn in, in pixels.
fn line_width(series: &Series) -> f32 {
    series.line_width.map_or(2.25, |w| w.clamp(0.25, 12.)) * 96. / 72.
}

/// Lays a chart out in a box `w` by `h` pixels. `measure` gives the width
/// of text at a size in a face.
pub fn layout(
    chart: &Chart,
    data: &ChartData,
    (w, h): (f32, f32),
    measure: &dyn Fn(&str, f32, Face) -> f32,
) -> Vec<Mark> {
    let (mut marks, buttons) = arranged(chart, data, (w, h), measure);
    pivot::draw(&buttons, measure, &mut marks);
    marks
}

/// Where a chart `w` by `h` has the buttons of its table's fields; none
/// but on a PivotChart.
pub fn field_buttons(
    chart: &Chart,
    data: &ChartData,
    size: (f32, f32),
    measure: &dyn Fn(&str, f32, Face) -> f32,
) -> Vec<FieldButton> {
    match &data.buttons {
        Some(_) => arranged(chart, data, size, measure).1,
        None => Vec::new(),
    }
}

/// The marks of a chart but its field buttons, and where those go.
fn arranged(
    chart: &Chart,
    data: &ChartData,
    (w, h): (f32, f32),
    measure: &dyn Fn(&str, f32, Face) -> f32,
) -> (Vec<Mark>, Vec<FieldButton>) {
    let settled = match chart.plots.is_empty() {
        true => None,
        false => solid::settled(chart, data, (w, h)),
    };
    let chart = settled.as_ref().unwrap_or(chart);
    let in_pixels = chart.in_pixels((w, h));
    let chart = in_pixels.as_ref().unwrap_or(chart);
    let look = chart.look();
    let mut marks = Vec::new();
    look::paint_rect((0., 0., w, h), &look.area, 0xFFFFFF, &mut marks);
    parts::note_box(Part::ChartArea, (0., 0., w, h));
    if w < 24. || h < 24. {
        return (marks, Vec::new());
    }
    let sideways = matches!(
        chart.plots.first().map(|p| &p.kind),
        Some(PlotKind::Bar {
            horizontal: true,
            ..
        })
    );
    // A small chart has its margins in proportion.
    let shrink = (w.min(h) / 200.).min(1.);
    let mut area = (
        SIDE * shrink,
        MARGIN * shrink,
        w - MARGIN * shrink,
        h - MARGIN * shrink,
    );
    let mut buttons = Vec::new();
    if let Some(shown) = &data.buttons {
        buttons = pivot::place(shown, (w, h), sideways, &mut area, measure);
        if shown.empty {
            pivot::draw_empty(chart, (w, h), &mut marks);
            return (marks, buttons);
        }
    }
    let unsupported = chart.plots.iter().find_map(|p| match &p.kind {
        PlotKind::Other(name) => Some(name.clone()),
        _ => None,
    });
    if chart.plots.is_empty() || unsupported.is_some() {
        let what = unsupported.map_or_else(
            || "This chart has nothing zcel can draw".to_owned(),
            |name| format!("zcel does not draw this kind of chart yet ({name})"),
        );
        let y = (h - look.legend.line()) / 2.;
        marks.push(look.legend.mark(w / 2., y, &what, Align::Center));
        return (marks, buttons);
    }
    if extended::of(chart).is_some() {
        extended::layout(chart, data, (w, h), measure, &mut marks);
        return (thin::thinned(marks), buttons);
    }

    // The title: the chart's own, or the only series' name.
    let title = data.title.clone().or_else(|| {
        chart
            .named_by_series()
            .then(|| data.plots.iter().flatten().next().map(|s| s.name.clone()))
            .flatten()
    });
    if let Some(title) = title {
        // In the middle of the room it takes.
        let turn = look.title.turn.unwrap_or(0.);
        let flat = (
            look.title.width(&title, measure) + TITLE_PAD.0 * 2.,
            look.title.size * 1.24,
        );
        let high = look::Lettering::turned_box(flat, turn).1;
        let room = high + 11.6 * shrink;
        let y = area.1 + (room - 14. * shrink) / 2.;
        marks.push(look.title.about(w / 2., y, &title, turn));
        chart.put_text(Part::Title, &mut marks, TITLE_PAD, measure);
        chart.paint_title_box(Part::Title, &mut marks, TITLE_PAD, measure);
        parts::note_text(Part::Title, &marks, TITLE_PAD, measure);
        if !chart.title_overlay {
            area.1 += room;
        }
    }
    let whole = area;
    let mut over = legend::draw(chart, data, (w, h), &mut area, measure, &mut marks);
    if chart.legend_overlay {
        area = whole;
    }
    buttons.append(&mut over);
    let axes_drawn = !matches!(chart.plots[0].kind, PlotKind::Pie { .. });
    if let Some((x, y, w, h)) = chart.place(Part::PlotArea).and_then(Place::boxed)
        && !(axes_drawn && chart.view.is_none())
    {
        // A pie and a chart in depth are drawn within it; one with axes
        // sees to them itself.
        area = (x, y, x + w, y + h);
    }
    let (left, top, right, bottom) = area;
    if right - left < 16. || bottom - top < 16. {
        return (marks, buttons);
    }
    let draw = match chart.plots[0].kind {
        _ if chart.view.is_some() => solid::draw,
        PlotKind::Pie { .. } => pie,
        PlotKind::Radar { .. } => radar::draw,
        PlotKind::Surface { .. } => surface::draw,
        _ => cartesian,
    };
    draw(chart, data, (left, top, right, bottom), measure, &mut marks);
    (thin::thinned(marks), buttons)
}

/// The title of axis `n` ([`Chart::axes`]) as drawn:
/// the text of the cell it reads, or the text written on it.
fn axis_title(chart: &Chart, data: &ChartData, n: usize) -> Option<String> {
    let source = chart.axes()[n].title.as_ref()?;
    if source.formula.is_some() {
        // As `Book::chart_data` read the cells.
        return data.axis_titles[n].clone();
    }
    Some(source.input()).filter(|t| !t.is_empty())
}

impl Chart {
    /// Whether the series of `plot` are drawn as lines: those of a line
    /// chart in three dimensions are ribbons, with a fill.
    pub fn is_lined(&self, plot: &Plot) -> bool {
        plot.kind.is_lined() && self.view.is_none()
    }

    /// The colour of a series: the file's, or its automatic one.
    pub fn drawn_color(&self, plot: &Plot, series: &Series) -> u32 {
        series_color(self, plot, series)
    }

    /// The colour of point `point` of `count` in a series, `vary` when its
    /// points take colours of their own.
    pub fn drawn_point_color(&self, series: &Series, point: u32, count: usize, vary: bool) -> u32 {
        point_color(self, series, point, count, vary)
    }
}

/// The colour of a series: the file's, or its automatic one.
fn series_color(chart: &Chart, plot: &Plot, series: &Series) -> u32 {
    let explicit = if chart.is_lined(plot) {
        series.line.or(series.fill)
    } else {
        series.fill.or(series.line)
    };
    explicit.unwrap_or_else(|| chart.automatic_color(series.index))
}

/// The colour of one point of `count` in a series whose points vary
/// (`vary`), or that sets a fill for this point.
fn point_color(chart: &Chart, series: &Series, point: u32, count: usize, vary: bool) -> u32 {
    of_point(&series.point_fills, point)
        .copied()
        .or(if vary {
            Some(
                chart
                    .automatic_point_tone(point, count as u32)
                    .rgb(&chart.accents),
            )
        } else {
            series.fill
        })
        .unwrap_or_else(|| chart.automatic_color(series.index))
}

fn pie(
    chart: &Chart,
    data: &ChartData,
    (l, t, r, b): (f32, f32, f32, f32),
    measure: &dyn Fn(&str, f32, Face) -> f32,
    marks: &mut Vec<Mark>,
) {
    let PlotKind::Pie { hole, first_angle } = chart.plots[0].kind else {
        return;
    };
    // Its labels can lie beside the title.
    let room = (0., 0., r + MARGIN - 2., b);
    // Room for the labels round it, and as Excel leaves under it.
    let labelled = chart.plots[0].series.iter().any(|s| {
        s.detail.labels.as_ref().is_some_and(|l| {
            let place = decor::label_position(&chart.plots[0].kind, l.position);
            hole > 0. || matches!(place, LabelPos::BestFit | LabelPos::OutsideEnd)
        })
    });
    // Given a place, it fills that.
    let own = chart.place(Part::PlotArea).and_then(Place::boxed);
    let (l, b) = match own {
        Some(_) => (l, b),
        None => (l + MARGIN - SIDE, b - (b - t) * 0.02),
    };
    let (cx, cy) = ((l + r) / 2., (t + b) / 2.);
    let share = match labelled {
        _ if own.is_some() => 1.,
        true if hole > 0. => 0.82,
        true => 0.9,
        false => 1.,
    };
    // Smaller with every slice of a series pulled out, not with one alone.
    let drawn = match hole > 0. {
        true => &chart.plots[0].series[..],
        false => chart.plots[0].series.get(..1).unwrap_or_default(),
    };
    let out = drawn.iter().map(|s| s.detail.explosion.min(400)).max();
    let whole = ((r - l).min(b - t) / 2. * share).max(4.);
    let radius = whole / (1. + out.unwrap_or(0) as f32 / 100.);
    let inner = radius * hole.clamp(0., 0.95);
    let around = own.unwrap_or((cx - whole, cy - whole, whole * 2., whole * 2.));
    parts::note_box(Part::PlotArea, around);
    // One shadow for the whole, under every slice.
    let plot = &chart.plots[0];
    if let Some(spec) = plot.series.last() {
        let body = chart.point_body(plot, spec, 0, 1, true);
        let shadow = look::Surface {
            // Painted over, by the slices or by the hole.
            fill: look::Paint::Solid(look::Shade::solid(look::seen(
                marks,
                (cx, cy),
                chart.ground(),
            ))),
            line: None,
            shadow: body.shadow,
            glow: body.glow,
        };
        // Slices apart are not one, and have none here.
        if shadow.casts().next().is_some() && radius == whole {
            look::paint(&circle((cx, cy), radius), &shadow, chart.ground(), marks);
        }
    }
    if hole <= 0. {
        // A pie draws its first series only.
        let mut labels = ring(
            chart,
            data,
            0,
            (cx, cy),
            (radius, 0.),
            first_angle,
            room,
            measure,
            marks,
        );
        marks.append(&mut labels);
        return;
    }
    // A doughnut has a ring for each series, the first innermost.
    let count = data.plots[0].len();
    let width = (radius - inner) / count.max(1) as f32;
    // The labels lie over every ring.
    let mut labels = Vec::new();
    for n in 0..count {
        let inside = inner + width * n as f32;
        let edges = (inside + width, inside);
        let mut ring = ring(
            chart,
            data,
            n,
            (cx, cy),
            edges,
            first_angle,
            room,
            measure,
            marks,
        );
        labels.append(&mut ring);
    }
    marks.append(&mut labels);
}

/// Series `n` of a pie or a doughnut, its slices between two radii; what
/// it gives back is its labels.
#[allow(clippy::too_many_arguments)]
fn ring(
    chart: &Chart,
    data: &ChartData,
    n: usize,
    (cx, cy): (f32, f32),
    (radius, inner): (f32, f32),
    first_angle: f32,
    room: (f32, f32, f32, f32),
    measure: &dyn Fn(&str, f32, Face) -> f32,
    marks: &mut Vec<Mark>,
) -> Vec<Mark> {
    let (Some(spec), Some(series)) = (chart.plots[0].series.get(n), data.plots[0].get(n)) else {
        return Vec::new();
    };
    let values: Vec<f64> = series
        .values
        .iter()
        .map(|v| v.unwrap_or(0.).abs())
        .collect();
    let total: f64 = values.iter().sum();
    if total <= 0. {
        return Vec::new();
    }
    let ground = chart.ground();
    // Angles run clockwise from the top.
    let from_middle = |(x, y): (f32, f32), angle: f64, radius: f32| {
        (
            x + radius * angle.sin() as f32,
            y - radius * angle.cos() as f32,
        )
    };
    let first = f64::from(first_angle).to_radians();
    let mut slices = Vec::new();
    let mut shapes = Vec::new();
    let mut place = None;
    let mut done = 0.;
    for (i, value) in values.iter().enumerate() {
        let share = value / total;
        if share <= 0. {
            continue;
        }
        let ends = (done, done + share);
        done = ends.1;
        // Slices too thin to tell apart are drawn as one.
        let Some((from, to)) = thin::slice(&mut place, ends, radius) else {
            continue;
        };
        let start = first + from * std::f64::consts::TAU;
        let sweep = (to - from) * std::f64::consts::TAU;
        // Pulled out along its middle.
        let out = radius * spec.detail.pulled(i as u32) as f32 / 100.;
        let middle = from_middle((cx, cy), start + sweep / 2., out);
        let at = |angle: f64, radius: f32| from_middle(middle, angle, radius);
        slices.push((i, start + sweep / 2., out));
        let steps = ((sweep / 0.05).ceil() as usize).max(2);
        let arc = |radius: f32| (0..=steps).map(move |s| (s, radius));
        let mut points: Vec<(f32, f32)> = arc(radius)
            .map(|(s, radius)| at(start + sweep * s as f64 / steps as f64, radius))
            .collect();
        if inner > 0. {
            points.extend(
                arc(inner)
                    .rev()
                    .map(|(s, radius)| at(start + sweep * s as f64 / steps as f64, radius)),
            );
        } else {
            points.push(middle);
        }
        parts::note(
            Part::Point {
                series: spec.index,
                point: i as u32,
            },
            || {
                let outer = [points[0], points[steps]];
                let within = match inner > 0. {
                    true => vec![points[steps + 1], points[points.len() - 1]],
                    false => vec![middle],
                };
                parts::Shape::Area {
                    points: points.clone(),
                    corners: outer.into_iter().chain(within).collect(),
                }
            },
        );
        let mut body = chart.point_body(&chart.plots[0], spec, i, values.len(), true);
        let line = body.line.take();
        shapes.push((points, body, line));
    }
    for (points, body, _) in &shapes {
        let fill = look::Surface {
            fill: body.fill.clone(),
            ..look::Surface::NONE
        };
        look::paint(points, &fill, ground, marks);
    }
    // Slices with no look of their own have a white line between them, as
    // Excel's first style draws them.
    let plain = chart.look().series.is_empty() && values.len() > 1;
    for (points, _, line) in shapes {
        let line = line.or(plain.then_some(look::Stroke::new(0xFFFFFF, 1.5)));
        if let Some(line) = line {
            let mut round = points;
            round.push(round[0]);
            look::stroke(&round, &line, ground, marks);
        }
    }
    let mut drawn = Vec::new();
    decor::pie_labels(
        chart,
        n,
        series,
        total,
        (cx, cy),
        (radius, inner),
        1.,
        &slices,
        room,
        measure,
        &mut drawn,
    );
    drawn
}

/// Where each value of a plot's `series` is drawn from and to: stacking
/// turns a value into a span.
fn spans_of(chart: &Chart, plot: &Plot, series: &[SeriesData], count: usize) -> Vec<Vec<Span>> {
    let grouping = plot.kind.grouping();
    let (mut up, mut down) = (vec![0f64; count], vec![0f64; count]);
    let totals: Vec<f64> = (0..count)
        .map(|i| {
            series
                .iter()
                .map(|s| s.values.get(i).copied().flatten().unwrap_or(0.).abs())
                .sum()
        })
        .collect();
    // Bars go up and down from where they stand; lines and areas go on from
    // the one before, whichever way.
    let parted = matches!(plot.kind, PlotKind::Bar { .. });
    let mut span = |s: &SeriesData, i: usize| {
        let v = s.values.get(i).copied().flatten();
        if grouping == Grouping::Standard {
            let zero = as_zero(chart, &plot.kind) && i < s.values.len();
            return v.or(zero.then_some(0.)).map(|v| (0., v));
        }
        let mut v = v.unwrap_or(0.);
        if grouping == Grouping::PercentStacked {
            v = if totals[i] > 0. { v / totals[i] } else { 0. };
        }
        let base = if v >= 0. || !parted {
            &mut up[i]
        } else {
            &mut down[i]
        };
        let from = *base;
        *base += v;
        Some((from, *base))
    };
    series
        .iter()
        .map(|s| (0..count).map(|i| span(s, i)).collect())
        .collect()
}

/// How much of a plot area lies beyond the labels of its axes, at the
/// left, above and below.
const OUTSIDE: (f32, f32, f32) = (2.1, 7.3, 9.3);

/// Bars, lines, areas and scatter points over a category (or x) axis and
/// a value axis, with a second value axis on the far side for the plots
/// on the secondary axes; then their error bars, trendlines and labels.
fn cartesian(
    chart: &Chart,
    data: &ChartData,
    (mut l, t, mut r, mut b): (f32, f32, f32, f32),
    measure: &dyn Fn(&str, f32, Face) -> f32,
    marks: &mut Vec<Mark>,
) {
    // A plot area with a place of its own: within its axes, or with
    // their labels, for which the room is then taken from it.
    let own = chart
        .place(Part::PlotArea)
        .and_then(|p| Some((p.boxed()?, p.outer)));
    let inner = own.is_some_and(|(_, outer)| !outer);
    let mut t = t;
    if let Some(((x, y, w, h), outer)) = own {
        (l, t, r, b) = (x, y, x + w, y + h);
        if outer {
            (l, t, b) = (l + OUTSIDE.0, t + OUTSIDE.1, b - OUTSIDE.2);
        }
    }
    let scatter = chart.plots[0].kind.has_x_values();
    let horizontal = matches!(
        chart.plots[0].kind,
        PlotKind::Bar {
            horizontal: true,
            ..
        }
    );
    // The secondary axes have a scale of their own, unless every plot is
    // on them.
    let two_axes =
        chart.plots.iter().any(|p| p.secondary) && chart.plots.iter().any(|p| !p.secondary);
    let group_of = |p: usize| usize::from(two_axes && chart.plots[p].secondary);
    let values = [&chart.value_axis, &chart.secondary_value_axis];
    let named = [&chart.category_axis, &chart.secondary_category_axis];
    // With one of the value axes taken away every plot is on the scale of
    // the other, and on the primary one's with both.
    let one_scale = two_axes && values.iter().any(|a| a.deleted);
    let axes = match one_scale {
        true => [values[usize::from(values[0].deleted && !values[1].deleted)]; 2],
        false => values,
    };
    let percent = [0, 1].map(|group| {
        chart.plots.iter().enumerate().any(|(p, plot)| {
            (one_scale || group_of(p) == group) && plot.kind.grouping() == Grouping::PercentStacked
        })
    });
    let categories: Vec<String> = data
        .plots
        .iter()
        .flatten()
        .map(|s| &s.categories)
        .max_by_key(|c| c.len())
        .cloned()
        .unwrap_or_default();
    let count = data
        .plots
        .iter()
        .flatten()
        .map(|s| s.values.len())
        .max()
        .unwrap_or(0)
        .max(categories.len());
    if count == 0 {
        return;
    }
    // Where the categories are dates, each has its place among all the
    // days (or months, or years) there are.
    let dates = dates::Dates::of(chart, data);
    let slots = dates.as_ref().map_or(count, |d| d.count);

    // Where each value is drawn from and to, plot by plot, series by
    // series, point by point: stacking turns a value into a span.
    let mut spans: Vec<Vec<Vec<Span>>> = chart
        .plots
        .iter()
        .zip(&data.plots)
        .map(|(plot, series)| spans_of(chart, plot, series, count))
        .collect();
    // A logarithmic axis has no place for what is not above zero.
    let logs = axes.map(log_base);
    let x_log = log_base(&chart.category_axis).filter(|_| scatter);
    for (p, plot_spans) in spans.iter_mut().enumerate() {
        if logs[group_of(p)].is_some() {
            for span in plot_spans.iter_mut().flatten() {
                *span = span.filter(|(_, to)| *to > 0.);
            }
        }
    }
    let fits = decor::trend_fits(chart, data, scatter, dates.as_ref());
    let errors = decor::error_ends(chart, data, &spans, scatter);

    // What each value axis has to show: the values, the error bars'
    // reach and the trendlines, which Excel's automatic axes take in.
    let mut extent = [(f64::INFINITY, f64::NEG_INFINITY); 2];
    let mut widen = |group: usize, v: f64| {
        if v.is_finite() && (v > 0. || logs[group].is_none()) {
            for (n, e) in extent.iter_mut().enumerate() {
                if one_scale || n == group {
                    *e = (e.0.min(v), e.1.max(v));
                }
            }
        }
    };
    for (p, plot_spans) in spans.iter().enumerate() {
        for v in plot_spans.iter().flatten().flatten().map(|s| s.1) {
            widen(group_of(p), v);
        }
    }
    let mut x_extent = (f64::INFINITY, f64::NEG_INFINITY);
    let mut widen_x = |x: f64| {
        if x.is_finite() && (x > 0. || x_log.is_none()) {
            x_extent = (x_extent.0.min(x), x_extent.1.max(x));
        }
    };
    // Where the points of a scatter or bubble chart are.
    let point_at = |d: &SeriesData, i: usize| match d.xs.get(i) {
        Some(x) => *x,
        None => Some((i + 1) as f64),
    };
    if scatter {
        for d in data.plots.iter().flatten() {
            for i in 0..d.values.len() {
                if let (Some(x), Some(_)) = (point_at(d, i), d.values[i]) {
                    widen_x(x);
                }
            }
        }
    }
    for e in &errors {
        for &(_, _, lo, hi) in &e.points {
            if e.along_x {
                widen_x(lo);
                widen_x(hi);
            } else {
                widen(group_of(e.plot), lo);
                widen(group_of(e.plot), hi);
            }
        }
    }
    for f in &fits {
        for (x, v) in f.samples() {
            widen(group_of(f.plot), v);
            if scatter {
                widen_x(x);
            }
        }
    }
    // Room for the bubbles about the outermost points.
    let bubbles = chart
        .plots
        .iter()
        .any(|p| matches!(p.kind, PlotKind::Bubble { .. }));
    if bubbles {
        let (w, h) = (r - l, b - t);
        let roomy = |(lo, hi): (f64, f64), length: f32| {
            let reach = f64::from(BUBBLE * w.min(h) / 2. / length);
            let room = (hi - lo.min(0.)) * reach / (1. - 2. * reach);
            (lo - room, hi + room)
        };
        x_extent = roomy(x_extent, w);
        for e in &mut extent {
            *e = roomy(*e, h);
        }
    }
    let looks = &chart.look().axes;
    let ground = chart.ground();
    // The secondary axis' labels follow the first secondary series' data.
    let secondary_format = chart
        .plots
        .iter()
        .zip(&data.plots)
        .filter(|(p, _)| p.secondary)
        .flat_map(|(_, s)| s)
        .find_map(|s| s.format.clone());
    let formats = [data.value_format.clone(), secondary_format];
    // Room for the axis titles and labels. What lies above and below the
    // plot comes first: how high it is decides how many steps a value axis
    // up it has.
    let foot_line = |n: usize| looks[n].text.line();
    // The titles beside the plot, each with where its middle is across and
    // how it is turned: upwards unless the file has it otherwise. They and
    // those above and below are set once the plot has its place, being in
    // the middle of it. A title is on the side its axis crosses the other
    // of its pair on, wherever its labels are, and the secondary axis'
    // outside the primary one's.
    let mut beside_titles: Vec<(String, usize, f32, f32)> = Vec::new();
    let mut level_titles: Vec<(String, usize, f32)> = Vec::new();
    // What the values count in, between the titles and the labels.
    let mut units: Vec<(String, usize, f32)> = Vec::new();
    // The secondary category axis, which a scatter chart draws none of.
    let far_categories = two_axes && !scatter && !named[1].deleted;
    // Whether the categories of a group run the other way.
    let back = |group: usize| named[group].reversed && !scatter;
    let unlabelled = |axis: &AxisOptions| axis.deleted || axis.labels == LabelSide::None;
    let far_edges = (l + MARGIN - SIDE, r);
    let mut plot_top = t;
    for group in [1, 0] {
        if group == 1 && !two_axes {
            continue;
        }
        let beyond = |axis: &AxisOptions, back: bool| (axis.crosses == Crossing::Max) != back;
        let (value, name) = ([1, 2][group], [0, 3][group]);
        let value_far = beyond(values[group], back(group));
        let name_far = beyond(named[group], axes[group].reversed);
        let value = (axis_title(chart, data, value), value, value_far);
        let name = (
            axis_title(chart, data, name).filter(|_| group == 0 || far_categories),
            name,
            name_far,
        );
        let value_axis = value.1;
        let (upright, level) = if horizontal {
            (name, value)
        } else {
            (value, name)
        };
        let counted = values[group]
            .units_text()
            .filter(|_| !unlabelled(values[group]));
        if let Some(text) = counted {
            let n = value_axis;
            let look = &looks[n].title;
            let wide = look.size * 1.22 + 4.;
            if horizontal {
                let room = look.size * 1.24 + 4.;
                let at = if value_far { plot_top } else { b - look.line() };
                units.push((text, n, at));
                if own.is_none() {
                    *(if value_far { &mut plot_top } else { &mut b }) +=
                        if value_far { room } else { -room };
                }
            } else {
                let at = if value_far {
                    r - wide / 2.
                } else {
                    l + MARGIN - SIDE + wide / 2.
                };
                units.push((text, n, at));
                if own.is_none() {
                    *(if value_far { &mut r } else { &mut l }) +=
                        if value_far { -wide } else { wide };
                }
            }
        }
        if let (Some(title), n, far) = upright {
            let look = &looks[n].title;
            let turn = look.turn.unwrap_or(-90.);
            let flat = (look.width(&title, measure), look.size * 1.22);
            let wide = look::Lettering::turned_box(flat, turn).0 + 4.;
            if far {
                beside_titles.push((title, n, r - wide / 2., turn));
                if own.is_none() {
                    r -= wide + SIDE;
                }
            } else {
                beside_titles.push((title, n, l + MARGIN - SIDE + wide / 2., turn));
                if own.is_none() {
                    l += wide + SIDE;
                }
            }
        }
        if let (Some(title), n, far) = level {
            let look = &looks[n].title;
            let room = look.size * 1.24 + 12.;
            if far {
                level_titles.push((title, n, plot_top));
                if own.is_none() {
                    plot_top += room;
                }
            } else {
                level_titles.push((title, n, b - look.line()));
                if own.is_none() {
                    b -= room;
                }
            }
        }
    }
    let (foot_deleted, side_deleted) = if horizontal {
        (
            unlabelled(&chart.value_axis),
            unlabelled(&chart.category_axis),
        )
    } else {
        (
            unlabelled(&chart.category_axis),
            unlabelled(&chart.value_axis),
        )
    };
    // The data table's rows take the place of the category labels, its
    // series' names that of the value labels.
    let table = chart.data_table.filter(|_| !scatter);
    let names: Vec<String> = data
        .plots
        .iter()
        .flatten()
        .map(|s| s.name.clone())
        .collect();
    let table_text = chart.look().table.0;
    let row = table_text.size * 1.58;
    let rows = match table {
        Some(_) => row * (names.len() + 1) as f32,
        None => 0.,
    };
    if !inner {
        b -= rows;
    }
    let edge = l;
    let steps_for = |length: f32| match horizontal {
        true => steps_along(length),
        false => steps_up(length),
    };
    let scales_for = |length: f32| -> [(f64, f64, f64); 2] {
        [0, 1].map(|group| {
            let (lo, hi) = extent[group];
            // Shares have as good as none beyond them, but a narrow band of
            // them has its room towards zero.
            let room = if percent[group] { 1e-12 } else { 0.05 };
            match logs[group] {
                Some(base) => log_scale(lo, hi, axes[group], base, length),
                None => axis_scale(lo, hi, axes[group], room, steps_for(length)),
            }
        })
    };
    let share = NumberFormat::new(SHARE);
    let labels_for = |scales: &[(f64, f64, f64); 2]| -> Vec<Vec<String>> {
        let label = |group: usize, v: f64| -> String {
            let (v, step) = match logs[group] {
                Some(base) => (base.powf(v), base.powf(v)),
                None => (v, scales[group].2),
            };
            let format = match percent[group] {
                true => Some(&share),
                false => formats[group].as_ref(),
            };
            axis_label(axes[group], format, step, v)
        };
        (0..2)
            .map(|g| steps(scales[g]).into_iter().map(|v| label(g, v)).collect())
            .collect()
    };
    // A scatter plot's x axis is a second value axis.
    let x_scale_for = |length: f32| {
        let (lo, hi) = if x_extent.0.is_finite() {
            x_extent
        } else {
            // No x values: the points are numbered.
            (1., count as f64)
        };
        match x_log {
            Some(base) => log_scale(lo, hi, &chart.category_axis, base, length),
            None => axis_scale(lo, hi, &chart.category_axis, 0.05, steps_along(length)),
        }
    };
    // The outer levels of a PivotChart's categories, a row (or beside bars
    // a column) of names each, the innermost of them first.
    let outer: Vec<&Vec<String>> = match data.plots.iter().flatten().next() {
        Some(s) if table.is_none() => s.levels.iter().rev().skip(1).collect(),
        _ => Vec::new(),
    };
    let edges = slots > 1
        && table.is_none()
        && chart
            .plots
            .iter()
            .all(|p| matches!(p.kind, PlotKind::Area { .. }));
    // Where the category axis crosses the values, and the value axis the
    // categories, and so where their labels are.
    let across_values = |group: usize, scale: (f64, f64, f64)| {
        let axis = named[group];
        let at = crossing(axis.crosses, scale, logs[group]);
        Beside::new(axis, at, axes[group].reversed)
    };
    let along_categories = |group: usize, length: f32| {
        let crosses = values[group].crosses;
        let at = if scatter {
            crossing(crosses, x_scale_for(length), x_log)
        } else {
            let last = (slots - usize::from(edges)).max(1) as f64;
            match crosses {
                Crossing::Auto | Crossing::Min => 0.,
                Crossing::Max => 1.,
                Crossing::At(n) if !n.is_finite() => 0.,
                Crossing::At(n) => match &dates {
                    Some(dates) => dates.share(n, last),
                    None => ((n - 1.) / last).clamp(0., 1.),
                },
            }
        };
        Beside::new(values[group], at, back(group))
    };
    // The secondary axes with labels: of the values, and of the categories.
    let far_valued = two_axes && !unlabelled(values[1]);
    let far_named = far_categories && !unlabelled(named[1]);
    let far_level = if horizontal { far_valued } else { far_named };
    // How far the secondary labels of a pair of axes are beyond the
    // primary ones along the same edge of the plot, above or below it and
    // beside it.
    let under = match horizontal {
        true => SECOND_ROW,
        false => SECOND_ROW + outer.len() as f32 * LEVEL,
    };
    let beside = |labels: Vec<&String>, n: usize| {
        let mut room = if side_deleted {
            MARGIN - SIDE
        } else {
            looks[n].text.reach(labels, measure) + BESIDE
        };
        if n == 0 && !side_deleted {
            room += outer.len() as f32 * LEVEL;
        }
        if let Some(table) = table {
            let names = table_text.widest(&names, measure);
            room = room.max(names + if table.keys { 20. } else { 8. });
        }
        room
    };
    // The room at the left and at the right for the labels of the primary
    // axis up the plot, which take `need`, and those of the secondary one.
    let both = |first: Beside, need: f32, second: Option<(Beside, f32)>, length: f32| {
        let (mut left, mut right) = first.room(need, length);
        if table.is_some() {
            (left, right) = (need, 0.);
        }
        if let Some((place, need)) = second {
            let own = place.room(need, length);
            let one_edge = !side_deleted && first.edge() == place.edge();
            let with = |a: f32, b: f32| if one_edge { a + b } else { a.max(b) };
            (left, right) = (with(left, own.0), with(right, own.1));
        }
        (left, right)
    };
    // The room the labels take from the plot, none of one within its axes.
    let taking = |room: f32| if inner { 0. } else { room };
    // How far the labels of the value axes up the plot reach to its left
    // and right, on a plot `length` wide.
    let value_sides = |scales: &[(f64, f64, f64); 2], length: f32| {
        let labels = labels_for(scales);
        let room = beside(labels[0].iter().collect(), 1).min(length * 0.4);
        let second = far_valued.then(|| {
            let room = looks[2].text.reach(&labels[1], measure) + BESIDE;
            (along_categories(1, length), room.min(length * 0.3))
        });
        let place = along_categories(0, length - taking(room));
        let (left, right) = both(place, room, second, length);
        // At the right they have the margin there is.
        (left, (right - MARGIN * 0.4).max(0.))
    };
    // The labels of an axis of dates under the plot, which are turned when
    // there is no room for them level.
    let marks_along = |length: f32| {
        [0, 3].map(|n| {
            let dates = dates.as_ref()?;
            Some(dates.marked(length, &looks[n].text, horizontal, measure))
        })
    };
    let mut marked = [None, None];
    let mut turned = *looks;
    if dates.is_some() && !horizontal {
        let (left, right) = value_sides(&scales_for(b - plot_top), r - l);
        marked = marks_along(r - l - taking(left) - taking(right));
        for (n, marked) in [0, 3].into_iter().zip(&marked) {
            if let Some(marked) = marked.as_ref().filter(|m| m.turn != 0.) {
                turned[n].text.turn = Some(marked.turn);
            }
        }
    }
    let looks = &turned;
    // Labels above or below the plot, as far as they are not over it.
    // Under bars the values keep theirs, above the table.
    let mut rooms = (0., 0.);
    let mut taken = None;
    // How much higher the labels of axis `n`, above or below the plot, are
    // for being turned.
    let (long, tall) = (r - l, b - plot_top);
    let more = |n: usize| {
        let text = &looks[n].text;
        let turned = text.turn.filter(|turn| *turn != 0.);
        turned.map_or(0., |turn| {
            let widest = match n {
                0 | 3 if !scatter => match &marked[usize::from(n == 3)] {
                    Some(m) => text.widest(m.labels.iter().map(|l| &l.1), measure),
                    None => text.widest(&categories, measure),
                },
                0 => text.width("00.0", measure),
                _ => {
                    let labels = labels_for(&scales_for(long));
                    text.widest(&labels[n - 1], measure)
                }
            };
            let high = look::Lettering::turned_box((widest, text.line()), turn).1;
            (high - text.line()).clamp(0., (tall * 0.4).max(0.))
        })
    };
    let raised = if horizontal { 0. } else { more(0) };
    let level_place = |group: usize| match horizontal {
        true => along_categories(group, r - l),
        false => across_values(group, scales_for(b - plot_top)[group]),
    };
    if (table.is_none() || horizontal) && !foot_deleted {
        let place = level_place(0);
        let n = usize::from(horizontal);
        let mut room = looks[n].text.size * 1.24 + more(n);
        if !horizontal {
            room += outer.len() as f32 * LEVEL;
        }
        rooms = place.room(room, b - plot_top);
        taken = place.edge();
    }
    if far_level {
        let place = level_place(1);
        let n = if horizontal { 2 } else { 3 };
        let room = looks[n].text.size * 1.24 + more(n);
        rooms = match place.edge() {
            Some(true) if taken == Some(true) => (rooms.0, rooms.1 + SECOND_ROW),
            Some(false) if taken == Some(false) => (rooms.0 + SECOND_ROW, rooms.1),
            _ => {
                let own = place.room(room, b - plot_top);
                (f32::max(rooms.0, own.0), f32::max(rooms.1, own.1))
            }
        };
    }
    if !inner {
        (b, plot_top) = (b - rooms.0, plot_top + rooms.1);
    }
    if horizontal {
        marked = marks_along(b - plot_top);
    }
    // What is said along a category axis.
    let shown = |n: usize| -> Vec<&String> {
        match &marked[usize::from(n == 3)] {
            Some(m) => m.labels.iter().map(|l| &l.1).collect(),
            None => categories.iter().collect(),
        }
    };
    // And how far the labels reach beside it.
    let reach;
    let scales = if horizontal {
        let room = beside(shown(0), 0).min((r - l) * 0.4);
        let likely = scales_for(r - l - taking(room));
        let second = far_named.then(|| {
            let room = looks[3].text.reach(shown(3), measure) + BESIDE;
            (across_values(1, likely[1]), room.min((r - l) * 0.3))
        });
        let (left, right) = both(across_values(0, likely[0]), room, second, r - l);
        (l, r) = (l + taking(left), r - taking(right));
        reach = Some((left, right));
        scales_for(r - l)
    } else {
        reach = None;
        scales_for(b - plot_top)
    };
    let mut reach = reach.unwrap_or_default();
    let value_ticks = scales.map(steps);
    let value_labels = labels_for(&scales);
    if !horizontal {
        let (left, right) = value_sides(&scales, r - l);
        (l, r) = (l + taking(left), r - taking(right));
        reach = (left, right);
    }
    if r - l < 8. || b - plot_top < 8. {
        return;
    }
    if own.is_some() {
        // The titles go with a plot that has a place of its own, outside
        // the labels.
        let (left, right) = (l - reach.0 - OUTSIDE.0, r + reach.1);
        let (above, below) = (
            plot_top - rooms.1 - OUTSIDE.1,
            b + rooms.0 + rows + OUTSIDE.2,
        );
        let middle = (l + r) / 2.;
        for (_, _, x, _) in &mut beside_titles {
            let half = if *x < middle {
                *x - far_edges.0
            } else {
                far_edges.1 - *x
            };
            *x = if *x < middle {
                left - half
            } else {
                right + half
            };
        }
        for (_, n, y) in &mut level_titles {
            *y = if *y < (plot_top + b) / 2. {
                above - TITLE_PAD.1 - looks[*n].title.line()
            } else {
                below + TITLE_PAD.1
            };
        }
    }
    for (title, n, x, turn) in &beside_titles {
        let middle = (plot_top + b) / 2.;
        marks.push(looks[*n].title.about(*x, middle, title, *turn));
        chart.put_text(Part::AxisTitle(*n), marks, TITLE_PAD, measure);
        chart.paint_title_box(Part::AxisTitle(*n), marks, TITLE_PAD, measure);
        parts::note_text(Part::AxisTitle(*n), marks, TITLE_PAD, measure);
    }
    for (title, n, y) in &level_titles {
        let middle = (l + r) / 2.;
        marks.push(looks[*n].title.mark(middle, *y, title, Align::Center));
        chart.put_text(Part::AxisTitle(*n), marks, TITLE_PAD, measure);
        chart.paint_title_box(Part::AxisTitle(*n), marks, TITLE_PAD, measure);
        parts::note_text(Part::AxisTitle(*n), marks, TITLE_PAD, measure);
    }
    for (text, n, at) in &units {
        let look = &looks[*n].title;
        let wide = look.width(text, measure);
        marks.push(match horizontal {
            true => look.mark(r, *at, text, Align::End),
            false => look.about(*at, plot_top + wide / 2., text, -90.),
        });
        // They belong to the axis.
        parts::note_text(Part::Axis(*n), marks, TITLE_PAD, measure);
    }
    let x_scale = scatter.then(|| x_scale_for(r - l));
    for group in 0..if two_axes { 2 } else { 1 } {
        parts::note_scale(1 + group, scales[group], logs[group]);
    }
    if let Some(scale) = x_scale {
        parts::note_scale(0, scale, x_log);
    }

    let frame = decor::Frame {
        horizontal,
        scatter,
        l,
        r,
        top: plot_top,
        b,
        values: [0, 1].map(|g| (scales[g].0, scales[g].1, axes[g].reversed)),
        logs,
        x_scale: x_scale.map(|(x0, x1, _)| (x0, x1)),
        x_log,
        count: slots,
        dates: dates.clone(),
        category_reversed: named.map(|a| a.reversed != horizontal),
        edges,
    };
    let plot_box = (l, plot_top, r - l, b - plot_top);
    let outside = chart.look().area.fill.color(0xFFFFFF).unwrap_or(0xFFFFFF);
    look::paint_rect(plot_box, &chart.look().plot, outside, marks);
    parts::note_box(Part::PlotArea, plot_box);
    let band = frame.band();

    // A line across the plot at a place along the category axis, or along
    // it at a place up the value axis.
    let across = |at: f32| match horizontal {
        true => [(l, at), (r, at)],
        false => [(at, plot_top), (at, b)],
    };
    let along = |at: f32| match horizontal {
        true => [(at, plot_top), (at, b)],
        false => [(l, at), (r, at)],
    };
    let rule = |points: [(f32, f32); 2], line: &look::Stroke, marks: &mut Vec<Mark>| {
        look::stroke(&points, line, ground, marks);
    };
    // A gridline of axis `n` ([`Chart::axes`]).
    let grid = |points: [(f32, f32); 2], n: usize, minor: bool, marks: &mut Vec<Mark>| {
        let look = &looks[n];
        let line = if minor {
            &look.minor_gridlines
        } else {
            &look.gridlines
        };
        rule(points, line, marks);
        parts::note_line(Part::Gridlines { axis: n, minor }, &points, line.width);
    };
    // The line of axis `n`, or one of its tick marks.
    let axis_rule =
        |points: [(f32, f32); 2], n: usize, line: &look::Stroke, marks: &mut Vec<Mark>| {
            rule(points, line, marks);
            parts::note_line(Part::Axis(n), &points, line.width);
        };
    let groups = if two_axes { 2 } else { 1 };
    let axes_from = marks.len();
    // Minor gridlines lie under everything, five to a step as Excel has it.
    for group in (0..groups).filter(|g| values[*g].minor_gridlines) {
        for v in minor_steps_of(scales[group], axes[group]) {
            let at = frame.scaled_at(group, v);
            grid(along(at), 1 + group, true, marks);
        }
    }
    if chart.category_axis.minor_gridlines
        && let Some(scale) = x_scale
    {
        for x in minor_steps_of(scale, &chart.category_axis) {
            grid(across(frame.x_scaled_at(x)), 0, true, marks);
        }
    }
    // The axes, each by how far along the other of its pair it is.
    let value_place = [0, 1].map(|g| along_categories(g, r - l));
    let category_place = [0, 1].map(|g| across_values(g, scales[g]));
    let across_at = |share: f32| match horizontal {
        true => b - share * (b - plot_top),
        false => l + share * (r - l),
    };
    let along_at = |share: f32| match horizontal {
        true => l + share * (r - l),
        false => b - share * (b - plot_top),
    };
    // A secondary axis along an edge of the plot that has the primary one's
    // labels is out beyond them, with its own.
    let aside = match horizontal {
        true => looks[0].text.reach(shown(0), measure) + 11.,
        false => looks[1].text.reach(&value_labels[0], measure) + 11.,
    };
    let pushed = |first: &Beside, labelled: bool, by: f32, share: f32| {
        let edge = first.edge().filter(|_| two_axes && labelled);
        match edge {
            Some(true) if share >= 1. => by,
            Some(false) if share <= 0. => -by,
            _ => 0.,
        }
    };
    let value_at = |group: usize, share: f32| {
        let by = match (group, horizontal) {
            (0, _) => 0.,
            (_, true) => -pushed(&value_place[0], !foot_deleted, under, share),
            (_, false) => pushed(&value_place[0], !side_deleted, aside, share),
        };
        across_at(share) + by
    };
    let names_at = |group: usize, share: f32| {
        let by = match (group, horizontal) {
            (0, _) => 0.,
            (_, true) => pushed(&category_place[0], !side_deleted, aside, share),
            (_, false) => -pushed(&category_place[0], !foot_deleted, under, share),
        };
        along_at(share) + by
    };
    // How far an axis' tick marks reach from it, towards where the other
    // axis starts and away.
    let reach = |axis: &AxisOptions, minor: bool| {
        let (mark, far) = match minor {
            true => (axis.minor_ticks, MINOR_TICK),
            false => (axis.ticks, TICK),
        };
        match mark {
            None | Some(TickMark::None) => None,
            Some(TickMark::Inside) => Some((-far, 0.)),
            Some(TickMark::Outside) => Some((0., far)),
            Some(TickMark::Cross) => Some((-far, far)),
        }
    };
    // Gridlines and value labels.
    for group in 0..groups {
        let (axis, look) = (values[group], &looks[1 + group]);
        let place = value_place[group];
        let text = &look.text;
        for (v, label) in value_ticks[group].iter().zip(&value_labels[group]) {
            let at = frame.scaled_at(group, *v);
            if axis.gridlines {
                grid(along(at), 1 + group, false, marks);
            }
            if unlabelled(axis) {
                continue;
            }
            let from = value_at(group, place.labels);
            marks.push(match (horizontal, place.beyond) {
                (true, true) => text.level(at, from, -1., label, measure),
                (true, false) => text.level(at, from, 1., label, measure),
                (false, true) => text.aside(from + BESIDE, at, 1., label, measure),
                (false, false) => text.aside(from - BESIDE, at, -1., label, measure),
            });
            parts::note_text(Part::Axis(1 + group), marks, (2., 0.), measure);
        }
        if let Some(line) = look.line.filter(|_| !axis.deleted) {
            let at = value_at(group, place.line);
            axis_rule(across(at), 1 + group, &line, marks);
            // Its tick marks, away from the plot or from the axis' labels.
            for minor in [false, true] {
                let Some((from, to)) = reach(axis, minor) else {
                    continue;
                };
                let between;
                let places = if minor {
                    between = minor_steps_of(scales[group], axis);
                    &between
                } else {
                    &value_ticks[group]
                };
                let out = if place.beyond == horizontal { -1. } else { 1. };
                for v in places {
                    let v = frame.scaled_at(group, *v);
                    let ends = [at + from * out, at + to * out];
                    rule(
                        ends.map(|x| if horizontal { (v, x) } else { (x, v) }),
                        &line,
                        marks,
                    );
                }
            }
        }
    }
    // Every label if they fit, else every second, third...
    let every = |n: usize| {
        let text = &looks[n].text;
        let turn = text.turn.unwrap_or(0.).to_radians();
        let across = if horizontal { turn.cos() } else { turn.sin() };
        let wide = text.widest(&categories, measure) + 6.;
        // Turned, one is beside the next once their lines are clear.
        let room = match (horizontal, turn == 0.) {
            (true, true) => text.line(),
            (false, true) => wide,
            _ => (text.line() / across.abs().max(0.01)).min(wide),
        };
        ((room / band).ceil() as usize).max(1).max(slots / 4000)
    };
    // Where the marks along the category axis are: at the edges of the
    // categories, or on them where the plot starts at the first, and the
    // minor ones halfway between. Dates have one by each label, not by
    // each day.
    let stops = |minor: bool| -> Vec<f32> {
        let start = if horizontal { plot_top } else { l };
        let place = |i: usize| match frame.edges {
            true => frame.slot_start(0, i as i64) + band / 2.,
            false if frame.category_reversed[0] => start + band * (slots - i) as f32,
            false => start + band * i as f32,
        };
        let last = if frame.edges { slots } else { slots + 1 };
        match &marked[0] {
            Some(m) => {
                let places = if minor { &m.minor } else { &m.ticks };
                let places = places.iter().copied().filter(|i| *i < last);
                places.map(place).collect()
            }
            None if minor => {
                let half = (0..slots).map(|i| start + band * (i as f32 + 0.5));
                half.collect()
            }
            None => (0..last).map(place).collect(),
        }
    };
    if x_scale.is_none() {
        // Whichever axis they are of.
        let owner = |f: fn(&AxisOptions) -> bool| {
            if f(&chart.category_axis) {
                Some(0)
            } else {
                (two_axes && f(&chart.secondary_category_axis)).then_some(3)
            }
        };
        if let Some(n) = owner(|a| a.minor_gridlines) {
            for at in stops(true) {
                if !frame.edges || at < r {
                    grid(across(at), n, true, marks);
                }
            }
        }
        if let Some(n) = owner(|a| a.gridlines) {
            for at in stops(false) {
                grid(across(at), n, false, marks);
            }
        }
    } else if chart.category_axis.gridlines {
        for x in x_scale.map(steps).into_iter().flatten() {
            grid(across(frame.x_scaled_at(x)), 0, false, marks);
        }
    }
    if let Some(table) = table {
        // Under bars, below the values' labels.
        let top = if horizontal && !foot_deleted {
            b + foot_line(1) + 6.
        } else {
            b
        };
        let bounds = (edge, top, row);
        let from = marks.len();
        decor::draw_table(
            &frame,
            chart,
            data,
            &categories,
            table,
            bounds,
            measure,
            marks,
        );
        parts::note_marks(Part::DataTable, &marks[from..], (0., 0.), measure);
    }
    // A category axis' tick marks, between the categories; `out` is the way
    // out of the plot from its line `at`.
    let ticks = |axis: &AxisOptions, line: &look::Stroke, at: f32, out: f32, marks: &mut _| {
        for minor in [false, true] {
            let Some((from, to)) = reach(axis, minor) else {
                continue;
            };
            let (from, to) = (at + from * out, at + to * out);
            for along in stops(minor) {
                let points = if horizontal {
                    [(from, along), (to, along)]
                } else {
                    [(along, from), (along, to)]
                };
                rule(points, line, marks);
            }
        }
    };
    // What is said along category axis `n`, and at which place.
    let said = |n: usize| -> Vec<(usize, String)> {
        match &marked[usize::from(n == 3)] {
            Some(marked) => marked.labels.clone(),
            None => {
                let names = categories.iter().cloned().enumerate();
                names.step_by(every(n)).collect()
            }
        }
    };
    // The category axis sits where the values cross zero, or where it is
    // told to, and bars and areas stand on it.
    let bases = [0, 1].map(|g| along_at(category_place[g].line));
    let outward = |group: usize| match horizontal == category_place[group].beyond {
        true => 1.,
        false => -1.,
    };
    if far_categories {
        let (axis, look, place, outward) = (named[1], &looks[3], category_place[1], outward(1));
        if let Some(line) = &look.line {
            let at = names_at(1, place.line);
            axis_rule(along(at), 3, line, marks);
            ticks(axis, line, at, outward, marks);
        }
        let text = &look.text;
        let from = names_at(1, place.labels);
        let said = if far_named { said(3) } else { Vec::new() };
        for (i, name) in &said {
            if name.is_empty() {
                continue;
            }
            let middle = frame.slot_start(1, *i as i64) + band / 2.;
            marks.push(match (horizontal, place.beyond) {
                (true, false) => text.aside(from - BESIDE, middle, -1., name, measure),
                (true, true) => text.aside(from + BESIDE, middle, 1., name, measure),
                (false, _) => text.level(middle, from, outward, name, measure),
            });
            parts::note_text(Part::Axis(3), marks, (2., 0.), measure);
        }
    }
    let (zero, outward, category_place) = (bases[0], outward(0), category_place[0]);
    if !chart.category_axis.deleted {
        if let Some(line) = &looks[0].line {
            axis_rule(along(zero), 0, line, marks);
            if x_scale.is_none() {
                ticks(&chart.category_axis, line, zero, outward, marks);
            } else if let Some(scale) = x_scale {
                let axis = &chart.category_axis;
                for (minor, places) in [(false, steps(scale)), (true, minor_steps_of(scale, axis))]
                {
                    let Some((from, to)) = reach(axis, minor) else {
                        continue;
                    };
                    for x in places {
                        let x = frame.x_scaled_at(x);
                        let ends = [(x, zero + from * outward), (x, zero + to * outward)];
                        rule(ends, line, marks);
                    }
                }
            }
        }
        let text = &looks[0].text;
        let from = along_at(category_place.labels);
        if chart.category_axis.labels == LabelSide::None {
        } else if let Some(scale) = x_scale {
            for x in steps(scale) {
                let (v, step) = match x_log {
                    Some(base) => (base.powf(x), base.powf(x)),
                    None => (x, scale.2),
                };
                let label = axis_label(&chart.category_axis, None, step, v);
                let at = frame.x_scaled_at(x);
                marks.push(text.level(at, from, outward, &label, measure));
                parts::note_text(Part::Axis(0), marks, (2., 0.), measure);
            }
        } else if table.is_none() || horizontal {
            for (i, name) in &said(0) {
                if name.is_empty() {
                    continue;
                }
                let middle = frame.slot_start(0, *i as i64) + band / 2.;
                marks.push(match (horizontal, category_place.beyond) {
                    (true, false) => text.aside(from - BESIDE, middle, -1., name, measure),
                    (true, true) => text.aside(from + BESIDE, middle, 1., name, measure),
                    (false, _) => text.level(middle, from, outward, name, measure),
                });
                parts::note_text(Part::Axis(0), marks, (2., 0.), measure);
            }
            let inner = match horizontal {
                true => text.reach(shown(0), measure) + BESIDE,
                false => 24. + raised,
            };
            for (k, names) in outer.iter().enumerate() {
                let starts: Vec<usize> = (0..count)
                    .filter(|&i| i == 0 || names.get(i).is_some_and(|n| !n.is_empty()))
                    .collect();
                let far = from + (inner + LEVEL * (k + 1) as f32) * outward;
                let middle_line = far - LEVEL / 2. * outward;
                for (n, &i) in starts.iter().enumerate() {
                    let last = starts.get(n + 1).copied().unwrap_or(count) - 1;
                    let (a, z) = (frame.band_start(0, i), frame.band_start(0, last));
                    let (a, z) = (a.min(z), a.max(z) + band);
                    for edge in [a, z] {
                        let ends = match horizontal {
                            true => [(from, edge), (far, edge)],
                            false => [(edge, from), (edge, far)],
                        };
                        rule(ends, &look::Stroke::new(0xD9D9D9, 1.), marks);
                    }
                    let name = names.get(i).map_or("", String::as_str);
                    if name.is_empty() {
                        continue;
                    }
                    let middle = (a + z) / 2.;
                    marks.push(match horizontal {
                        true => text.about(middle_line, middle, name, -90.),
                        false => {
                            text.mark(middle, middle_line - text.line() / 2., name, Align::Center)
                        }
                    });
                }
            }
        }
    }

    // What the axes say is over the series, as where an axis crosses among
    // the bars; their lines are under them.
    let (said, lines): (Vec<_>, Vec<_>) = marks
        .split_off(axes_from)
        .into_iter()
        .partition(|m| matches!(m, Mark::Text { .. } | Mark::Turned { .. }));
    marks.extend(lines);

    // The series, areas first so that lines and bars lie over them.
    let order = |kind: &PlotKind| match kind {
        PlotKind::Area { .. } => 0,
        PlotKind::Bar { .. } => 1,
        _ => 2,
    };
    let mut plots: Vec<usize> = (0..chart.plots.len()).collect();
    plots.sort_by_key(|&p| order(&chart.plots[p].kind));
    let mut placed: Vec<decor::Placed> = Vec::new();
    // A line goes from date to date, however the cells are in order.
    let in_order = |span: &[Span], joined: bool| match &dates {
        Some(dates) => {
            let order = dates.order(span);
            let span: Vec<Span> = order.iter().map(|&i| span[i]).collect();
            let mut runs = runs_joined(&span, joined);
            for (i, _) in runs.iter_mut().flatten() {
                *i = order[*i];
            }
            runs
        }
        None => runs_joined(span, joined),
    };
    for p in plots {
        let (plot, series, plot_spans) = (&chart.plots[p], &data.plots[p], &spans[p]);
        let group = group_of(p);
        let value_at = |v: f64| frame.value_at(group, frame.clamp(group, v));
        // Where a span starts: on the axis, or on the span under it. The
        // foot of a pile of bars is no value a logarithmic axis has: they
        // stand on its end, wherever it is crossed.
        let piled =
            matches!(plot.kind, PlotKind::Bar { .. }) && plot.kind.grouping() != Grouping::Standard;
        let stand = match logs[group] {
            Some(_) if piled => frame.scaled_at(group, scales[group].0),
            _ => bases[group],
        };
        let base_at = |v: f64| if v == 0. { stand } else { value_at(v) };
        let joined = chart.blanks == Blanks::Joined;
        match &plot.kind {
            PlotKind::Bar { gap, overlap, .. } => {
                let bars = frame.bars(group, series.len(), *gap, *overlap);
                let vary = plot.vary_colors && series.len() == 1;
                // Bars too many to see how each is shaded are of one colour.
                let many = count * series.len() > 400;
                let drawn = match piled {
                    true => thin::piles(plot_spans, band, |v| match v == 0. {
                        true => stand,
                        false => value_at(v),
                    }),
                    false => Vec::new(),
                };
                // Every shadow lies under every bar.
                let mut boxes = Vec::new();
                for (n, (s, span)) in plot.series.iter().zip(plot_spans).enumerate() {
                    let points = span.len();
                    for (i, span) in span.iter().enumerate() {
                        let Some((from, to)) = span.as_ref().filter(|_| frame.shows(i)) else {
                            continue;
                        };
                        let (a, z) = (base_at(*from), value_at(*to));
                        let (across, bar) = bars(i, n);
                        placed.push(decor::Placed {
                            plot: p,
                            series: n,
                            point: i,
                            anchor: decor::Anchor::Bar {
                                base: a,
                                end: z,
                                across: across + bar / 2.,
                            },
                        });
                        let (a, z) = match drawn.get(n).map(|s| s[i]) {
                            Some(None) => continue,
                            Some(Some((from, to))) => (base_at(from), value_at(to)),
                            None => (a, z),
                        };
                        let mut body = chart.point_body(plot, s, i, points, vary);
                        if many {
                            body = body.flat(ground);
                        }
                        let place = if horizontal {
                            (a.min(z), across, (a - z).abs(), bar)
                        } else {
                            (across, a.min(z), bar, (a - z).abs())
                        };
                        look::cast_rect(place, &body, ground, marks);
                        look::paint_box(place, &body, ground, &mut boxes);
                        let point = Part::Point {
                            series: s.index,
                            point: i as u32,
                        };
                        parts::note_box(point, place);
                    }
                }
                marks.append(&mut boxes);
            }
            PlotKind::Area { .. } => {
                for (n, (s, span)) in plot.series.iter().zip(plot_spans).enumerate() {
                    // Runs of points, broken where a value is missing.
                    for run in in_order(span, false) {
                        let x = |i: usize| frame.band_start(group, i) + band / 2.;
                        let mut points: Vec<(f32, f32)> = run
                            .iter()
                            .map(|&(i, (_, to))| (x(i), value_at(to)))
                            .collect();
                        points.extend(
                            run.iter()
                                .rev()
                                .map(|&(i, (from, _))| (x(i), base_at(from))),
                        );
                        let corners = frame.cut(points[..run.len()].to_vec(), false);
                        let points = frame.cut(points, true);
                        look::paint(&points, &chart.body(plot, s), ground, marks);
                        // An area has no points to select, as in Excel.
                        parts::note(Part::Series(s.index), || parts::Shape::Area {
                            corners,
                            points: points.clone(),
                        });
                        let run = run.iter().filter(|(i, _)| frame.shows(*i));
                        placed.extend(run.map(|&(i, (from, to))| decor::Placed {
                            plot: p,
                            series: n,
                            point: i,
                            anchor: decor::Anchor::Point {
                                x: x(i),
                                y: (base_at(from) + value_at(to)) / 2.,
                                centred: true,
                            },
                        }));
                    }
                }
            }
            PlotKind::Line { .. } | PlotKind::Stock => {
                // A stock plot marks its points unless told not to.
                let marked = plot.kind.marked();
                let mut lines = Vec::new();
                for (n, (s, span)) in plot.series.iter().zip(plot_spans).enumerate() {
                    let body = chart.body(plot, s);
                    let marker = chart.marker(plot, s, marked);
                    let point = |&(i, (_, to)): &(usize, (f64, f64))| {
                        (frame.band_start(group, i) + band / 2., value_at(to))
                    };
                    for run in in_order(span, joined) {
                        let points: Vec<(f32, f32)> = run.iter().map(point).collect();
                        let path = if s.smooth { smoothed(&points) } else { points };
                        let path = frame.cut(path, false);
                        let mut run = run;
                        run.retain(|(i, _)| frame.shows(*i));
                        let points: Vec<(f32, f32)> = run.iter().map(point).collect();
                        look::cast_line(&path, &body, ground, marks);
                        look::paint_line(&path, &body, ground, &mut lines);
                        if let Some(marker) = &marker {
                            for at in &points {
                                look::paint_marker(*at, marker, ground, &mut lines);
                            }
                        }
                        if body.line.is_some() {
                            parts::note_line(Part::Series(s.index), &path, line_width(s));
                        }
                        let reach = marker.as_ref().map_or(DOT, |m| m.1 / 2.);
                        for (&(i, _), &(x, y)) in run.iter().zip(&points) {
                            parts::note_dot(s.index, i, (x, y), reach);
                        }
                        placed.extend(run.iter().zip(&points).map(|(&(i, _), &(x, y))| {
                            decor::Placed {
                                plot: p,
                                series: n,
                                point: i,
                                anchor: decor::Anchor::Point {
                                    x,
                                    y,
                                    centred: false,
                                },
                            }
                        }));
                    }
                }
                marks.append(&mut lines);
            }
            PlotKind::Scatter { lines, markers } => {
                let mut drawn = Vec::new();
                for (n, (s, d)) in plot.series.iter().zip(series).enumerate() {
                    let zero = as_zero(chart, &plot.kind);
                    let place = |i: usize, y: Option<f64>| {
                        let y = y.or(zero.then_some(0.))?;
                        let x = point_at(d, i)?;
                        // Nor has a logarithmic axis a place for these.
                        if (x_log.is_some() && x <= 0.) || (logs[group].is_some() && y <= 0.) {
                            return None;
                        }
                        Some((f64::from(frame.x_at(x)), f64::from(value_at(y))))
                    };
                    let there: Vec<Span> = d
                        .values
                        .iter()
                        .enumerate()
                        .map(|(i, y)| place(i, *y))
                        .collect();
                    let body = chart.body(plot, s);
                    let marker = chart.marker(plot, s, *markers);
                    let mut at: Vec<(usize, (f32, f32))> = Vec::new();
                    for run in runs_joined(&there, joined) {
                        let points: Vec<(f32, f32)> = run
                            .iter()
                            .map(|&(_, (x, y))| (x as f32, y as f32))
                            .collect();
                        if *lines {
                            let path = if s.smooth {
                                smoothed(&points)
                            } else {
                                points.clone()
                            };
                            look::cast_line(&path, &body, ground, marks);
                            look::paint_line(&path, &body, ground, &mut drawn);
                            if body.line.is_some() {
                                parts::note_line(Part::Series(s.index), &path, line_width(s));
                            }
                        }
                        at.extend(run.iter().map(|r| r.0).zip(points));
                    }
                    let reach = marker.as_ref().map_or(DOT, |m| m.1 / 2.);
                    for &(i, place) in &at {
                        parts::note_dot(s.index, i, place, reach);
                    }
                    if let Some(marker) = marker {
                        for (_, at) in &at {
                            look::paint_marker(*at, &marker, ground, &mut drawn);
                        }
                    }
                    placed.extend(at.iter().map(|&(i, (x, y))| decor::Placed {
                        plot: p,
                        series: n,
                        point: i,
                        anchor: decor::Anchor::Point {
                            x,
                            y,
                            centred: false,
                        },
                    }));
                }
                marks.append(&mut drawn);
            }
            PlotKind::Bubble {
                scale,
                by_width,
                negative,
            } => {
                let size = |d: &SeriesData, i: usize| match d.sizes.get(i) {
                    Some(size) => size.unwrap_or(0.),
                    None if d.sizes.is_empty() => 1.,
                    None => 0.,
                };
                let largest = series
                    .iter()
                    .flat_map(|d| (0..d.values.len()).map(|i| size(d, i).abs()))
                    .fold(0., f64::max);
                let full = (r - l).min(b - plot_top) * BUBBLE / 2. * scale.max(0.);
                for (n, (s, d)) in plot.series.iter().zip(series).enumerate() {
                    let body = chart.body(plot, s);
                    let mut drawn: Vec<(f32, (f32, f32))> = Vec::new();
                    for (i, y) in d.values.iter().enumerate() {
                        let (Some(x), Some(y), size) = (point_at(d, i), *y, size(d, i)) else {
                            continue;
                        };
                        if size == 0. || (size < 0. && !negative) {
                            continue;
                        }
                        // A logarithmic axis has no place for these.
                        if (x_log.is_some() && x <= 0.) || (logs[group].is_some() && y <= 0.) {
                            continue;
                        }
                        let share = (size.abs() / largest) as f32;
                        let radius = full * if *by_width { share } else { share.sqrt() };
                        let at = (frame.x_at(x), value_at(y));
                        drawn.push((radius, at));
                        parts::note_dot(s.index, i, at, radius);
                        placed.push(decor::Placed {
                            plot: p,
                            series: n,
                            point: i,
                            anchor: decor::Anchor::Point {
                                x: at.0,
                                y: at.1,
                                centred: false,
                            },
                        });
                    }
                    // The largest first, for none to hide a smaller one.
                    drawn.sort_by(|a, b| b.0.total_cmp(&a.0));
                    for (radius, at) in drawn {
                        look::paint(&circle(at, radius), &body, ground, marks);
                    }
                }
            }
            PlotKind::Pie { .. }
            | PlotKind::Radar { .. }
            | PlotKind::Surface { .. }
            | PlotKind::Extended(_)
            | PlotKind::Other(_) => {}
        }
        // Over the series, as Excel draws them.
        decor::draw_plot_lines(
            &frame,
            (group, bases[group]),
            chart,
            plot,
            plot_spans,
            marks,
        );
    }
    marks.extend(said);
    decor::draw_error_bars(&frame, chart, &errors, &placed, &group_of, marks);
    decor::draw_trendlines(&frame, chart, &fits, &group_of, measure, marks);
    decor::draw_labels(frame.horizontal, chart, data, &placed, measure, marks);
}

/// The number format of a 100% stacked plot's axis, unless it has its own.
const SHARE: &str = "0%";

/// How long tick marks are.
const TICK: f32 = 5.;
/// And one between two of them.
const MINOR_TICK: f32 = TICK * 0.6;

/// How far from a point of a line without markers a click still means the
/// point.
const DOT: f32 = 3.5;

/// How far apart the labels of two axes along one edge of the plot are.
const SECOND_ROW: f32 = 24.;

/// How much each outer level of a category axis takes beside the inner.
const LEVEL: f32 = 22.8;

/// The values between those an axis is labelled at that have minor
/// gridlines: Excel's automatic minor unit is a fifth of the major.
fn minor_steps((start, end, step): (f64, f64, f64)) -> Vec<f64> {
    let count = ((end - start) / step * 5.).round().clamp(1., 1000.) as usize;
    (0..=count)
        .filter(|i| i % 5 != 0)
        .map(|i| start + step * i as f64 / 5.)
        .collect()
}

/// [`minor_steps`], or as far apart as the axis says; for a logarithmic
/// axis the multiples between two powers of its base.
fn minor_steps_of(scale: (f64, f64, f64), axis: &AxisOptions) -> Vec<f64> {
    let Some(base) = log_base(axis) else {
        let (start, end, step) = scale;
        let own = axis
            .minor_unit
            .filter(|u| *u > 0. && (end - start) / u <= 1000.);
        let Some(unit) = own else {
            return minor_steps(scale);
        };
        let major = |v: f64| {
            let steps = (v - start) / step;
            (steps - steps.round()).abs() < 1e-6
        };
        return (1..)
            .map(|i| start + unit * f64::from(i))
            .take_while(|v| *v < end)
            .filter(|v| !major(*v))
            .collect();
    };
    let multiples = (2..base.min(100.).ceil() as u32).map(|m| f64::from(m).log(base));
    let powers = ((scale.1 - scale.0).ceil().clamp(1., 400.)) as u32;
    (0..powers)
        .flat_map(|p| {
            let from = scale.0 + f64::from(p);
            multiples.clone().map(move |m| from + m)
        })
        .filter(|v| *v < scale.1)
        .collect()
}

/// The base of a logarithmic axis, if it is one.
fn log_base(axis: &AxisOptions) -> Option<f64> {
    axis.log.filter(|b| (2. ..=1000.).contains(b))
}

/// A logarithmic axis for values from `lo` to `hi` (above zero), as powers
/// of `base`: from a whole power, and from one at most, to a whole power.
fn log_scale(lo: f64, hi: f64, opts: &AxisOptions, base: f64, length: f32) -> (f64, f64, f64) {
    let power = |v: f64| v.log(base);
    let (lo, hi) = match lo.is_finite() && hi.is_finite() {
        true => (lo, hi),
        false => (1., 1.),
    };
    let above = |v: Option<f64>| v.filter(|v| *v > 0. && v.is_finite()).map(power);
    let start = above(opts.min).unwrap_or_else(|| (power(lo) + 1e-9).floor().min(0.));
    let mut end = above(opts.max).unwrap_or_else(|| (power(hi) - 1e-9).ceil());
    if end <= start {
        end = start + 1.;
    }
    // A step is a power, or the whole powers in the unit asked for; more
    // where their labels would lie over one another.
    let step = opts
        .major_unit
        .filter(|u| *u >= base && u.is_finite())
        .map_or(1., power);
    let fits = f64::from((length / 13.).max(1.));
    let times = ((end - start) / step / fits).ceil().max(1.);
    (start, end, step * times)
}

/// How far up a scale an axis crosses it, as a share of its length.
fn crossing(crosses: Crossing, (start, end, _): (f64, f64, f64), log: Option<f64>) -> f64 {
    let at = match (crosses, log) {
        (Crossing::Min, _) => return 0.,
        (Crossing::Max, _) => return 1.,
        // Zero, or one on a logarithmic axis.
        (Crossing::Auto, _) => 0.,
        // A file can say anything.
        (Crossing::At(v), _) if !v.is_finite() => 0.,
        (Crossing::At(v), None) => v,
        (Crossing::At(v), Some(_)) if v <= 0. => start,
        (Crossing::At(v), Some(base)) => v.log(base),
    };
    ((at - start) / (end - start)).clamp(0., 1.)
}

/// Where an axis and its labels are along the other axis of its pair, as
/// shares of the plot from its left or from its foot.
#[derive(Clone, Copy)]
struct Beside {
    line: f32,
    labels: f32,
    /// The labels are to the right of there, or above.
    beyond: bool,
}

impl Beside {
    /// For `axis`, which crosses the other `at` its share, `reversed` when
    /// that runs from the right or from the top.
    fn new(axis: &AxisOptions, at: f64, reversed: bool) -> Self {
        let from = |share: f32| if reversed { 1. - share } else { share };
        let line = from(at as f32);
        let (labels, high) = match axis.labels {
            LabelSide::Near | LabelSide::None => (line, axis.crosses == Crossing::Max),
            LabelSide::Low => (from(0.), false),
            LabelSide::High => (from(1.), true),
        };
        Self {
            line,
            labels,
            beyond: high != reversed,
        }
    }

    /// Whether the labels are beyond the far edge of the plot (`true`) or
    /// before the near one, or neither, being over it.
    fn edge(&self) -> Option<bool> {
        match self.beyond {
            true => (self.labels >= 1.).then_some(true),
            false => (self.labels <= 0.).then_some(false),
        }
    }

    /// The room labels that take `need` have to have beside a plot, before
    /// it and beyond it, `length` being the plot's with that room.
    fn room(&self, need: f32, length: f32) -> (f32, f32) {
        let inside = if self.beyond {
            1. - self.labels
        } else {
            self.labels
        };
        let room = if inside >= 1. {
            0.
        } else {
            ((need - inside * length) / (1. - inside)).clamp(0., need)
        };
        match self.beyond {
            true => (0., room),
            false => (room, 0.),
        }
    }
}

/// Whether a blank cell is a zero in a plot of `kind`: areas have nothing
/// else to join their values by.
fn as_zero(chart: &Chart, kind: &PlotKind) -> bool {
    match chart.blanks {
        Blanks::Gap => false,
        Blanks::Joined => matches!(kind, PlotKind::Area { .. }),
        Blanks::Zero => kind.is_lined() || matches!(kind, PlotKind::Area { .. }),
    }
}

/// [`runs`], or one run of all there is where a line goes on over a gap.
fn runs_joined(span: &[Span], joined: bool) -> Vec<Vec<(usize, (f64, f64))>> {
    let all = runs(span);
    match joined && all.len() > 1 {
        true => vec![all.concat()],
        false => all,
    }
}

/// Where a value is drawn from and to along the value axis, if there is
/// a value.
type Span = Option<(f64, f64)>;

/// The points of a series in runs with no gap: index and span of each.
fn runs(span: &[Span]) -> Vec<Vec<(usize, (f64, f64))>> {
    let mut out: Vec<Vec<(usize, (f64, f64))>> = vec![Vec::new()];
    for (i, s) in span.iter().enumerate() {
        match s {
            Some(s) => out.last_mut().expect("never empty").push((i, *s)),
            None => out.push(Vec::new()),
        }
    }
    out.retain(|run| !run.is_empty());
    out
}

/// A curve through `points`: between each two, a cubic whose ends head
/// the way the points on either side of them lie, as a smoothed line of
/// Excel's does.
fn smoothed(points: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let steps = 12;
    let mut out = Vec::with_capacity(points.len() * steps);
    out.extend(points.first());
    for i in 1..points.len() {
        let (a, b) = (points[i - 1], points[i]);
        let before = points[i.saturating_sub(2)];
        let after = points[(i + 1).min(points.len() - 1)];
        let (c, d) = (
            (a.0 + (b.0 - before.0) / 6., a.1 + (b.1 - before.1) / 6.),
            (b.0 - (after.0 - a.0) / 6., b.1 - (after.1 - a.1) / 6.),
        );
        for s in 1..=steps {
            let t = s as f32 / steps as f32;
            let u = 1. - t;
            let at = |a: f32, c: f32, d: f32, b: f32| {
                u * u * u * a + 3. * u * u * t * c + 3. * u * t * t * d + t * t * t * b
            };
            out.push((at(a.0, c.0, d.0, b.0), at(a.1, c.1, d.1, b.1)));
        }
    }
    out
}

/// The largest bubble's width as a share of the shorter side of the
/// plot, as Excel draws one at a scale of 100%.
const BUBBLE: f32 = 0.25;

/// The outline of a circle.
fn circle((x, y): (f32, f32), radius: f32) -> Vec<(f32, f32)> {
    (0..48)
        .map(|i| {
            let a = i as f32 / 48. * std::f32::consts::TAU;
            (x + radius * a.cos(), y + radius * a.sin())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: SheetId = SheetId(0);

    fn measure(text: &str, size: f32, _: Face) -> f32 {
        text.chars().count() as f32 * size * 0.5
    }

    fn source(formula: &str) -> Option<Source> {
        Some(Source {
            formula: Some(formula.to_owned()),
            ..Source::default()
        })
    }

    fn book() -> Book {
        let mut book = Book::new();
        for (at, text) in [
            ("A1", "Month"),
            ("B1", "North"),
            ("C1", "South"),
            ("A2", "Jan"),
            ("B2", "10"),
            ("C2", "30"),
            ("A3", "Feb"),
            ("B3", "40"),
            ("C3", "-5"),
            ("A4", "Mar"),
            ("B4", "50"),
            ("C4", "20"),
        ] {
            book.set_input(S, at.parse().unwrap(), text).unwrap();
        }
        book
    }

    fn series(index: u32, column: char) -> Series {
        Series {
            index,
            name: source(&format!("Sheet1!${column}$1")),
            categories: source("Sheet1!$A$2:$A$4"),
            values: source(&format!("Sheet1!${column}$2:${column}$4")),
            ..Series::default()
        }
    }

    fn chart(kind: PlotKind) -> Chart {
        Chart {
            plots: vec![Plot {
                kind,
                series: vec![series(0, 'B'), series(1, 'C')],
                vary_colors: false,
                secondary: false,
                lines: Default::default(),
            }],
            legend: Some(LegendPos::Right),
            value_axis: AxisOptions {
                gridlines: true,
                ..AxisOptions::default()
            },
            ..Chart::default()
        }
    }

    fn columns() -> PlotKind {
        PlotKind::Bar {
            horizontal: false,
            grouping: Grouping::Standard,
            gap: 1.5,
            overlap: 0.,
        }
    }

    fn rects(marks: &[Mark], color: u32) -> Vec<(f32, f32, f32, f32)> {
        marks
            .iter()
            .filter_map(|m| match m {
                Mark::Rect {
                    x,
                    y,
                    w,
                    h,
                    fill: Some(fill),
                    ..
                } if *fill == color && *h != legend::KEY => Some((*x, *y, *w, *h)),
                _ => None,
            })
            .collect()
    }

    /// Whether a line is the key of a series in the legend.
    fn is_key(points: &[(f32, f32)]) -> bool {
        points.len() == 2
            && points[0].1 == points[1].1
            && (points[1].0 - points[0].0 - 28.6).abs() < 0.1
    }

    fn texts(marks: &[Mark]) -> Vec<&str> {
        marks
            .iter()
            .filter_map(|m| match m {
                Mark::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn data_is_read_from_the_cells_as_they_are() {
        let mut book = book();
        let chart = chart(columns());
        let data = book.chart_data(S, &chart);
        assert_eq!(data.plots[0][0].name, "North");
        assert_eq!(data.plots[0][0].categories, ["Jan", "Feb", "Mar"]);
        assert_eq!(data.plots[0][1].values, [Some(30.), Some(-5.), Some(20.)]);
        // An edit shows; text is at zero; a hidden row is left out.
        book.set_input(S, "B3".parse().unwrap(), "45").unwrap();
        book.set_input(S, "C4".parse().unwrap(), "n/a").unwrap();
        book.set_row_hidden(S, 1, true);
        let data = book.chart_data(S, &chart);
        assert_eq!(data.plots[0][0].values, [Some(45.), Some(50.)]);
        assert_eq!(data.plots[0][1].values, [Some(-5.), Some(0.)]);
        assert_eq!(data.plots[0][0].categories, ["Feb", "Mar"]);
    }

    /// Where Excel 365 put the points of a column and a line chart of
    /// these cells (`Point.Top`).
    #[test]
    fn only_a_blank_and_a_missing_value_leave_a_gap() {
        let mut book = Book::new();
        let cells = ["10", "=\"\"", "text", "=1/0", "=NA()", "TRUE", "", "30"];
        for (row, text) in cells.iter().enumerate() {
            book.set_input(S, crate::CellRef::new(row as u32, 0), text)
                .unwrap();
        }
        let source = Source::reading("Sheet1!$A$1:$A$8");
        let (points, _) = book.chart_values(S, &source, true);
        let values: Vec<Option<f64>> = points.into_iter().map(|(n, _)| n).collect();
        let zero = Some(0.);
        assert_eq!(
            values,
            [Some(10.), zero, zero, zero, None, Some(1.), None, Some(30.)]
        );
    }

    #[test]
    fn a_formula_zcel_cannot_read_falls_back_on_the_cache() {
        let book = Book::new();
        let mut chart = chart(columns());
        chart.plots[0].series.truncate(1);
        chart.plots[0].series[0].values = Some(Source {
            formula: Some("[1]Elsewhere!$A$1:$A$2".to_owned()),
            cached: vec![Some(Datum::Number(3.)), None, Some(Datum::Number(4.))],
            format: Some("0.0".to_owned()),
            slot: None,
        });
        chart.plots[0].series[0].name = Some(Source {
            cached: vec![Some(Datum::Text("Kept".to_owned()))],
            ..Source::default()
        });
        chart.plots[0].series[0].categories = None;
        let data = book.chart_data(S, &chart);
        assert_eq!(data.plots[0][0].values, [Some(3.), None, Some(4.)]);
        assert_eq!(data.plots[0][0].name, "Kept");
        assert_eq!(
            data.value_format.as_ref().map(NumberFormat::code),
            Some("0.0")
        );
        // A name for a range is followed; a union reads its parts in turn.
        let mut book = self::book();
        book.define_name("North", None, "Sheet1!$B$2:$B$4").unwrap();
        assert_eq!(book.chart_ranges(S, "North").map(|r| r.len()), Some(1));
        assert_eq!(
            book.chart_ranges(S, "(Sheet1!$B$2,Sheet1!$B$4)")
                .map(|r| r.len()),
            Some(2)
        );
        assert_eq!(book.chart_ranges(S, "SUM(A1)"), None);
    }

    #[test]
    fn a_charts_ranges_follow_rows_columns_and_sheet_names() {
        use crate::{Axis, DrawingKind, Follows, LineEdit, Marker};
        let mut book = book();
        let other = book.add_sheet(Some("Other"), None).unwrap();
        let mut chart = chart(columns());
        chart.other_formulas = vec![(9, "Sheet1!$A$1".to_owned())];
        let anchor = crate::Anchor::TwoCell {
            from: Marker::new(5, 0, 1, 0),
            to: Marker::new(9, 0, 12, 0),
            follows: Follows::MoveAndSize,
            size: None,
        };
        // The chart sits on another sheet than its data.
        let id = book
            .add_drawing(other, anchor, DrawingKind::Chart(chart.into()), None)
            .unwrap();
        let values = |book: &Book| {
            let DrawingKind::Chart(chart) = &book.drawing(other, id).unwrap().kind else {
                unreachable!()
            };
            (
                chart.plots[0].series[0]
                    .values
                    .clone()
                    .unwrap()
                    .formula
                    .unwrap(),
                chart.other_formulas[0].1.clone(),
                book.chart_data(other, chart).plots[0][0].values.clone(),
            )
        };
        let before = values(&book);
        assert_eq!(before.0, "Sheet1!$B$2:$B$4");
        let undo = book
            .edit_lines(S, LineEdit::insert(Axis::Rows, 2, 2))
            .unwrap();
        let after = values(&book);
        assert_eq!(after.0, "Sheet1!$B$2:$B$6", "the range grew with its rows");
        assert_eq!(after.2, [Some(10.), None, None, Some(40.), Some(50.)]);
        book.undo_lines(undo);
        assert_eq!(values(&book), before);
        book.edit_lines(S, LineEdit::insert(Axis::Cols, 0, 1))
            .unwrap();
        assert_eq!(values(&book).0, "Sheet1!$C$2:$C$4");
        assert_eq!(values(&book).1, "Sheet1!$B$1");
        assert_eq!(values(&book).2, before.2);
        // An edit on the chart's own sheet leaves ranges elsewhere alone.
        book.edit_lines(other, LineEdit::insert(Axis::Rows, 0, 3))
            .unwrap();
        assert_eq!(values(&book).0, "Sheet1!$C$2:$C$4");
        book.rename_sheet(S, "Q1 data").unwrap();
        assert_eq!(values(&book).0, "'Q1 data'!$C$2:$C$4");
        assert_eq!(values(&book).2, before.2);
    }

    #[test]
    fn axes_take_round_numbers() {
        let auto = AxisOptions::default();
        assert_eq!(nice_scale(10., 50., &auto), (0., 60., 10.));
        assert_eq!(nice_scale(-5., 50., &auto), (-10., 60., 10.));
        assert_eq!(nice_scale(0., 0.83, &auto), (0., 0.9, 0.1));
        // Values in a narrow band do not start at zero.
        assert_eq!(nice_scale(95., 100., &auto), (92., 101., 1.));
        assert_eq!(nice_scale(7., 7., &auto), (0., 8., 1.));
        assert_eq!(nice_scale(f64::INFINITY, 0., &auto), (0., 1.2, 0.2));
        // Numbers at the ends of what a cell holds have an axis too.
        for (lo, hi) in [(-9.99e307, 9.99e307), (1e300, 9.99e307), (0., 6.6e-34)] {
            let (start, end, step) = nice_scale(lo, hi, &auto);
            assert!(start.is_finite() && end.is_finite() && step > 0.);
            assert!((2..=20).contains(&steps((start, end, step)).len()));
            assert!(end >= hi.min(MOST) && start <= lo.max(-MOST));
        }
        let set = AxisOptions {
            min: Some(5.),
            max: Some(45.),
            major_unit: Some(20.),
            ..AxisOptions::default()
        };
        assert_eq!(nice_scale(10., 50., &set), (5., 45., 20.));
        // As many steps as there is room for; asked of Excel 365 with
        // charts of several heights and data.
        let up = |lo, hi, most| axis_scale(lo, hi, &auto, 0.05, most);
        assert_eq!(up(10., 40., 10), (0., 45., 5.));
        assert_eq!(up(10., 40., 8), (0., 50., 10.));
        assert_eq!(up(84., 100., 10), (75., 105., 5.));
        assert_eq!(up(90., 100., 10), (84., 102., 2.));
        assert_eq!(up(-100., -90., 10), (-102., -84., 2.));
        assert_eq!(up(-5., 10., 10), (-6., 12., 2.));
        assert_eq!(up(-3., 3., 10), (-4., 4., 1.));
        assert_eq!(up(5., 5., 10), (0., 6., 1.));
        assert_eq!(up(0., 0., 10), (0., 1., 0.1));
    }

    #[test]
    fn automatic_colours_run_through_the_accents_and_then_vary() {
        assert_eq!(automatic_color(&OFFICE_ACCENTS, 0), 0x4472C4);
        assert_eq!(automatic_color(&OFFICE_ACCENTS, 5), 0x70AD47);
        // The second round is 60% of the first.
        assert_eq!(automatic_color(&OFFICE_ACCENTS, 6), 0x264478);
        assert_ne!(
            automatic_color(&OFFICE_ACCENTS, 12),
            automatic_color(&OFFICE_ACCENTS, 0)
        );
    }

    #[test]
    fn columns_stand_on_the_axis_side_by_side() {
        let book = book();
        let chart = chart(columns());
        let marks = layout(&chart, &book.chart_data(S, &chart), (480., 300.), &measure);
        let north = rects(&marks, 0x4472C4);
        let south = rects(&marks, 0xED7D31);
        assert_eq!((north.len(), south.len()), (3, 3));
        // Taller values make taller columns, all from the same baseline.
        let bottom = |r: &(f32, f32, f32, f32)| r.1 + r.3;
        assert!(north[2].3 > north[1].3 && north[1].3 > north[0].3);
        assert!((bottom(&north[0]) - bottom(&north[2])).abs() < 0.01);
        // A negative value hangs below it.
        assert!((south[1].1 - bottom(&north[0])).abs() < 0.01);
        // The second series stands right of the first, touching it.
        assert!((south[0].0 - (north[0].0 + north[0].2)).abs() < 0.01);
        let texts = texts(&marks);
        for expected in ["Jan", "Feb", "Mar", "North", "South", "0", "60", "-10"] {
            assert!(texts.contains(&expected), "{expected} in {texts:?}");
        }
        // Everything stays inside the box.
        for mark in &marks {
            if let Mark::Rect { x, y, w, h, .. } = mark {
                assert!(*x >= 0. && *y >= 0. && x + w <= 480.01 && y + h <= 300.01);
            }
        }
    }

    #[test]
    fn stacked_and_percent_columns_pile_up() {
        let mut book = book();
        book.set_input(S, "C3".parse().unwrap(), "20").unwrap();
        let mut chart = chart(PlotKind::Bar {
            horizontal: false,
            grouping: Grouping::Stacked,
            gap: 1.5,
            overlap: 1.,
        });
        let marks = layout(&chart, &book.chart_data(S, &chart), (480., 300.), &measure);
        let (north, south) = (rects(&marks, 0x4472C4), rects(&marks, 0xED7D31));
        // The second series sits on the first, in the same column.
        assert!((south[1].0 - north[1].0).abs() < 0.01);
        assert!((south[1].1 + south[1].3 - north[1].1).abs() < 0.01);
        assert!(texts(&marks).contains(&"80"), "the axis covers the totals");

        chart.plots[0].kind = PlotKind::Bar {
            horizontal: false,
            grouping: Grouping::PercentStacked,
            gap: 1.5,
            overlap: 1.,
        };
        let marks = layout(&chart, &book.chart_data(S, &chart), (480., 300.), &measure);
        let (north, south) = (rects(&marks, 0x4472C4), rects(&marks, 0xED7D31));
        let whole: Vec<f32> = north.iter().zip(&south).map(|(n, s)| n.3 + s.3).collect();
        assert!((whole[0] - whole[1]).abs() < 0.01 && (whole[1] - whole[2]).abs() < 0.01);
        assert!(texts(&marks).contains(&"100%"));
    }

    #[test]
    fn bars_run_sideways_from_the_last_category_up() {
        let book = book();
        let chart = chart(PlotKind::Bar {
            horizontal: true,
            grouping: Grouping::Standard,
            gap: 1.,
            overlap: 0.,
        });
        let marks = layout(&chart, &book.chart_data(S, &chart), (480., 300.), &measure);
        let north = rects(&marks, 0x4472C4);
        assert!(north[2].2 > north[0].2, "longer for larger values");
        assert!(
            north[0].1 > north[2].1,
            "the first category is at the bottom"
        );
        assert!((north[0].0 - north[2].0).abs() < 0.01, "from one baseline");
    }

    #[test]
    fn lines_areas_and_scatter_points_follow_their_values() {
        let book = book();
        let mut chart = chart(PlotKind::Line {
            grouping: Grouping::Standard,
            markers: true,
        });
        let marks = layout(&chart, &book.chart_data(S, &chart), (480., 300.), &measure);
        let lines: Vec<&Vec<(f32, f32)>> = marks
            .iter()
            .filter_map(|m| match m {
                Mark::Line { points, color, .. } if *color == 0x4472C4 && !is_key(points) => {
                    Some(points)
                }
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), 1);
        let line = lines[0];
        assert_eq!(line.len(), 3);
        assert!(line[0].0 < line[1].0 && line[1].0 < line[2].0);
        assert!(
            line[0].1 > line[1].1 && line[1].1 > line[2].1,
            "rising values rise"
        );
        let dots = marks
            .iter()
            .filter(|m| matches!(m, Mark::Polygon { fill: 0x4472C4, .. }))
            .count();
        assert_eq!(dots, 4, "three points and the key in the legend");

        // A gap in the values breaks the line.
        let mut gappy = book.clone();
        gappy.set_input(S, "B3".parse().unwrap(), "").unwrap();
        let marks = layout(&chart, &gappy.chart_data(S, &chart), (480., 300.), &measure);
        assert!(
            !marks.iter().any(
                |m| matches!(m, Mark::Line { color: 0x4472C4, points, .. } if points.len() > 1 && !is_key(points))
            )
        );

        chart.plots[0].kind = PlotKind::Area {
            grouping: Grouping::Standard,
        };
        let marks = layout(&chart, &book.chart_data(S, &chart), (480., 300.), &measure);
        let area = marks.iter().find_map(|m| match m {
            Mark::Polygon {
                points,
                fill: 0x4472C4,
            } => Some(points),
            _ => None,
        });
        assert_eq!(area.map(Vec::len), Some(6), "three points and their feet");

        chart.plots[0].kind = PlotKind::Scatter {
            lines: false,
            markers: true,
        };
        // x from column B, y from column C.
        chart.plots[0].series = vec![Series {
            categories: source("Sheet1!$B$2:$B$4"),
            values: source("Sheet1!$C$2:$C$4"),
            ..Series::default()
        }];
        let marks = layout(&chart, &book.chart_data(S, &chart), (480., 300.), &measure);
        let centres: Vec<f32> = marks
            .iter()
            .filter_map(|m| match m {
                Mark::Polygon { points, .. } => {
                    Some(points.iter().map(|p| p.0).sum::<f32>() / points.len() as f32)
                }
                _ => None,
            })
            .collect();
        // The key in the legend comes first.
        assert_eq!(centres.len(), 4);
        let centres = &centres[1..];
        // x = 10, 40, 50: the gaps are three to one.
        let ratio = (centres[1] - centres[0]) / (centres[2] - centres[1]);
        assert!((ratio - 3.).abs() < 0.01, "{centres:?}");
        assert!(
            !marks
                .iter()
                .any(|m| matches!(m, Mark::Line { width, .. } if *width > 2.))
        );
    }

    #[test]
    fn a_pie_shares_the_circle_by_value() {
        let book = book();
        let mut chart = chart(PlotKind::Pie {
            hole: 0.,
            first_angle: 0.,
        });
        chart.plots[0].series.truncate(1);
        chart.plots[0].vary_colors = true;
        let marks = layout(&chart, &book.chart_data(S, &chart), (400., 300.), &measure);
        let slices: Vec<(&Vec<(f32, f32)>, u32)> = marks
            .iter()
            .filter_map(|m| match m {
                Mark::Polygon { points, fill } => Some((points, *fill)),
                _ => None,
            })
            .collect();
        assert_eq!(slices.len(), 3);
        assert_eq!(
            slices.iter().map(|s| s.1).collect::<Vec<_>>(),
            [0x4472C4, 0xED7D31, 0xA5A5A5]
        );
        // Shoelace areas are in proportion to 10 : 40 : 50.
        let area = |points: &Vec<(f32, f32)>| -> f32 {
            let n = points.len();
            (0..n)
                .map(|i| {
                    let (a, b) = (points[i], points[(i + 1) % n]);
                    a.0 * b.1 - b.0 * a.1
                })
                .sum::<f32>()
                .abs()
                / 2.
        };
        let areas: Vec<f32> = slices.iter().map(|s| area(s.0)).collect();
        assert!((areas[1] / areas[0] - 4.).abs() < 0.1, "{areas:?}");
        assert!((areas[2] / areas[0] - 5.).abs() < 0.1, "{areas:?}");
        // The legend names the slices and the title the series.
        let texts = texts(&marks);
        assert!(
            texts.contains(&"Jan") && texts.contains(&"North"),
            "{texts:?}"
        );
    }

    /// Labels that fit no slice stand round the pie clear of one another,
    /// those moved away with a line to their slice.
    #[test]
    fn a_pies_small_slices_have_labels_kept_apart() {
        let mut book = Book::new();
        for (row, v) in [50, 30, 10, 2, 2, 1, 1, 1].iter().enumerate() {
            let at = |col| crate::CellRef::new(row as u32, col);
            book.set_input(S, at(0), &format!("Item number {row}"))
                .unwrap();
            book.set_input(S, at(1), &v.to_string()).unwrap();
        }
        let range = CellRange::new("A1".parse().unwrap(), "B8".parse().unwrap());
        let mut chart = book.chart_from_range(S, range, ChartType::Pie).unwrap();
        chart.legend = None;
        chart.plots[0].series[0].detail.labels = Some(DataLabels {
            category: true,
            position: Some(LabelPos::BestFit),
            ..labelled(false)
        });
        let marks = layout(&chart, &book.chart_data(S, &chart), (480., 288.), &measure);
        let small: Vec<(&str, f32, f32, Align)> = placed_texts(&marks)
            .into_iter()
            .filter(|t| ["3", "4", "5", "6", "7"].iter().any(|n| t.0.ends_with(n)))
            .collect();
        assert_eq!(small.len(), 5);
        for (i, a) in small.iter().enumerate() {
            for b in &small[i + 1..] {
                let wide = measure(a.0, LABEL_SIZE, Face::PLAIN);
                let apart = (a.1 - b.1).abs() >= wide || (a.2 - b.2).abs() >= LABEL_SIZE * LINE;
                assert!(apart, "{a:?} on {b:?}");
            }
        }
        let leaders = marks.iter().filter(
            |m| matches!(m, Mark::Line { points, color: 0xA6A6A6, .. } if points.len() == 2),
        );
        assert!(leaders.count() >= 2);
    }

    #[test]
    fn titles_beside_the_plot_are_turned_and_in_its_middle() {
        // As Excel draws them on a chart of 480 by 288 points.
        let book = book();
        let mut chart = chart(columns());
        chart.value_axis.title = Some(Source::text("Values here"));
        chart.category_axis.title = Some(Source::text("Items along"));
        let placed = |chart: &Chart| {
            let data = book.chart_data(S, chart);
            let marks = layout(chart, &data, (640., 384.), &measure);
            let turned = marks.iter().find_map(|m| match m {
                Mark::Turned {
                    x,
                    y,
                    text,
                    degrees,
                    ..
                } => Some((*x, *y, text.clone(), *degrees)),
                _ => None,
            });
            let columns = rects(&marks, 0x4472C4);
            (turned, columns[0].0)
        };
        let (title, with) = placed(&chart);
        let (x, y, text, degrees) = title.unwrap();
        assert_eq!((text.as_str(), degrees), ("Values here", -90.));
        assert!((x - 26.2).abs() < 1.5, "{x}");
        assert!(y > 120. && y < 200., "{y}");
        chart.value_axis.title = None;
        let (none, without) = placed(&chart);
        assert!(none.is_none());
        assert!(with - without > 20., "{with} {without}");
        // Level where the file has it so.
        chart.value_axis.title = Some(Source::text("Values here"));
        let mut look = chart.look().clone();
        look.axes[1].title.turn = Some(0.);
        chart.painted = look::Painted::new(look);
        assert!(placed(&chart).0.is_none());
    }

    /// A series is painted as its file says until its colour changes.
    #[test]
    fn a_look_holds_while_the_colour_it_was_read_with_does() {
        use look::{Look, Paint, Painted, SeriesLook, Shade, Surface};
        let book = book();
        let mut chart = chart(columns());
        let fade = vec![(0., Shade::solid(0x4472C4)), (1., Shade::solid(0xFFFFFF))];
        chart.painted = Painted::new(Look {
            area: Surface::solid(0x262626),
            series: vec![SeriesLook {
                index: 0,
                point: None,
                color: Some(0x4472C4),
                body: Surface {
                    fill: Paint::Linear {
                        angle: 90.,
                        stops: fade,
                    },
                    ..Surface::NONE
                },
                marker: None,
                labels: None,
            }],
            ..Look::default()
        });
        let drawn =
            |chart: &Chart| layout(chart, &book.chart_data(S, chart), (480., 300.), &measure);
        let fills = |marks: &[Mark]| {
            marks
                .iter()
                .filter(|m| matches!(m, Mark::Rect { fill: Some(_), .. }))
                .count()
        };
        let marks = drawn(&chart);
        assert!(matches!(
            marks[0],
            Mark::Rect {
                fill: Some(0x262626),
                ..
            }
        ));
        let graded = fills(&marks);
        assert!(graded > 40, "{graded}");
        chart.plots[0].series[0].fill = Some(0x00FF00);
        let marks = drawn(&chart);
        assert_eq!(rects(&marks, 0x00FF00).len(), 3);
        assert!(fills(&marks) < 20);
        // How a chart is painted makes it no other chart.
        let plain = Chart {
            painted: Painted::default(),
            ..chart.clone()
        };
        assert_eq!(plain, chart);
    }

    #[test]
    fn what_cannot_be_drawn_says_so() {
        let chart = chart(PlotKind::Other("radarChart".to_owned()));
        let marks = layout(&chart, &ChartData::default(), (300., 200.), &measure);
        assert!(texts(&marks).iter().any(|t| t.contains("radarChart")));
        assert_eq!(
            layout(&chart, &ChartData::default(), (10., 10.), &measure).len(),
            1
        );
    }

    /// Text marks as (text, x, y, align).
    fn placed_texts(marks: &[Mark]) -> Vec<(&str, f32, f32, Align)> {
        marks
            .iter()
            .filter_map(|m| match m {
                Mark::Text {
                    text, x, y, align, ..
                } => Some((text.as_str(), *x, *y, *align)),
                _ => None,
            })
            .collect()
    }

    fn text_at<'a>(marks: &'a [Mark], wanted: &str) -> Vec<(&'a str, f32, f32, Align)> {
        placed_texts(marks)
            .into_iter()
            .filter(|t| t.0 == wanted)
            .collect()
    }

    /// The pixel row of value `v` on a vertical value axis, from where the
    /// axis labels `low` and `high` (for values `lo` and `hi`) sit.
    fn row_of(marks: &[Mark], (low, lo): (&str, f64), (high, hi): (&str, f64), v: f64) -> f32 {
        let middle = |t: &str| text_at(marks, t)[0].2 + LABEL_SIZE * LINE / 2.;
        let (a, z) = (middle(low), middle(high));
        a + (z - a) * ((v - lo) / (hi - lo)) as f32
    }

    fn labelled(values: bool) -> DataLabels {
        DataLabels {
            value: values,
            ..DataLabels::default()
        }
    }

    #[test]
    fn data_labels_sit_by_their_points_as_excel_puts_them() {
        let book = book();
        let mut chart = chart(columns());
        // North: values outside the ends; South: category and value
        // inside them.
        chart.plots[0].series[0].detail.labels = Some(labelled(true));
        chart.plots[0].series[1].detail.labels = Some(DataLabels {
            category: true,
            position: Some(LabelPos::InsideEnd),
            ..labelled(true)
        });
        let marks = layout(&chart, &book.chart_data(S, &chart), (480., 300.), &measure);
        let north = rects(&marks, 0x4472C4);
        let south = rects(&marks, 0xED7D31);
        // 50 is on the axis too: the label is the one over March's column.
        let fifty = text_at(&marks, "50");
        let label = fifty.iter().find(|t| t.3 == Align::Center).unwrap();
        assert!((label.1 - (north[2].0 + north[2].2 / 2.)).abs() < 0.01);
        assert!(
            label.2 + LABEL_SIZE * LINE <= north[2].1,
            "above the column"
        );
        let jan = text_at(&marks, "Jan, 30")[0];
        assert!(jan.2 > south[0].1, "inside the top of the column");
        // A negative value's end is its bottom.
        let feb = text_at(&marks, "Feb, -5")[0];
        assert!((feb.2 + LABEL_SIZE * LINE - (south[1].1 + south[1].3 - 3.)).abs() < 0.01);

        // A position columns cannot have falls back to their default; a
        // line's labels go right of the point unless told otherwise.
        chart.plots[0].series[1].detail.labels = None;
        chart.plots[0].series[0].detail.labels = Some(DataLabels {
            series: true,
            position: Some(LabelPos::Above),
            ..labelled(true)
        });
        let marks = layout(&chart, &book.chart_data(S, &chart), (480., 300.), &measure);
        let label = text_at(&marks, "North, 40")[0];
        let north = rects(&marks, 0x4472C4);
        assert!(label.2 + LABEL_SIZE * LINE <= north[1].1, "outside the end");
        chart.plots[0].kind = PlotKind::Line {
            grouping: Grouping::Standard,
            markers: false,
        };
        let marks = layout(&chart, &book.chart_data(S, &chart), (480., 300.), &measure);
        let line = marks
            .iter()
            .find_map(|m| match m {
                Mark::Line { points, color, .. } if *color == 0x4472C4 && !is_key(points) => {
                    Some(points.clone())
                }
                _ => None,
            })
            .unwrap();
        let label = text_at(&marks, "North, 40")[0];
        assert_eq!(label.3, Align::Center);
        assert!((label.1 - line[1].0).abs() < 0.01);
        assert!(label.2 + LABEL_SIZE * LINE < line[1].1, "above the point");
        chart.plots[0].series[0].detail.labels = Some(DataLabels {
            hidden: vec![0],
            ..labelled(true)
        });
        let marks = layout(&chart, &book.chart_data(S, &chart), (480., 300.), &measure);
        let label = text_at(&marks, "40")
            .into_iter()
            .find(|t| t.3 == Align::Start)
            .unwrap();
        assert!(label.1 > line[1].0, "right of the point");
        assert!(
            !text_at(&marks, "10").iter().any(|t| t.3 == Align::Start),
            "a deleted label"
        );
    }

    #[test]
    fn a_pies_labels_give_each_slice_its_share() {
        let mut book = book();
        // 10, 40, 50: shares of 10%, 40% and 50%; the cells show 0.0.
        let range = CellRange::new("B2".parse().unwrap(), "B4".parse().unwrap());
        book.set_format(S, range, NumberFormat::new("0.0"));
        let mut chart = chart(PlotKind::Pie {
            hole: 0.,
            first_angle: 0.,
        });
        chart.plots[0].series.truncate(1);
        chart.plots[0].vary_colors = true;
        chart.plots[0].series[0].detail.labels = Some(DataLabels {
            category: true,
            percent: true,
            ..DataLabels::default()
        });
        let marks = layout(&chart, &book.chart_data(S, &chart), (400., 300.), &measure);
        // Category and share on lines of their own, as Excel's pie has.
        let mar = text_at(&marks, "Mar");
        let half = text_at(&marks, "50%")[0];
        let mar = mar
            .iter()
            .find(|t| (t.2 - (half.2 - LABEL_SIZE * LINE)).abs() < 0.01);
        assert!(mar.is_some(), "Mar over 50%");
        assert!(!text_at(&marks, "10%").is_empty() && !text_at(&marks, "40%").is_empty());
        // Values follow the cells' format; a separator of the file's own.
        chart.plots[0].series[0].detail.labels = Some(DataLabels {
            separator: Some("; ".to_owned()),
            ..labelled(true)
        });
        chart.plots[0].series[0]
            .detail
            .labels
            .as_mut()
            .unwrap()
            .category = true;
        let marks = layout(&chart, &book.chart_data(S, &chart), (400., 300.), &measure);
        let label = text_at(&marks, "Feb; 40.0")[0];
        // Best fit: inside the slice, which runs from 36° to 180°.
        let slice = marks
            .iter()
            .find_map(|m| match m {
                Mark::Polygon { points, fill } if *fill == 0xED7D31 => Some(points.clone()),
                _ => None,
            })
            .unwrap();
        let (cx, cy) = *slice.last().unwrap();
        let (dx, dy) = (label.1 - cx, label.2 + LABEL_SIZE * LINE / 2. - cy);
        let angle = dx.atan2(-dy).to_degrees();
        assert!((36. ..180.).contains(&angle), "{angle}");
    }

    #[test]
    fn trendlines_run_through_their_fit_and_join_the_legend() {
        let book = book();
        let mut chart = chart(columns());
        let north = &mut chart.plots[0].series[0];
        north.detail.trendlines = vec![Trendline {
            equation: true,
            r_squared: true,
            ..Trendline::default()
        }];
        // Kept but not counted (a kind that drops them): not drawn.
        let marks = layout(&chart, &book.chart_data(S, &chart), (480., 300.), &measure);
        assert!(text_at(&marks, "Linear (North)").is_empty());
        chart.plots[0].series[0].extras.trendlines = 1;
        let marks = layout(&chart, &book.chart_data(S, &chart), (480., 300.), &measure);
        // 10, 40, 50 at x = 1, 2, 3: y = 20x - 6.6667.
        // The trendline, not its key in the legend.
        let line: Vec<(f32, f32)> = marks
            .iter()
            .filter_map(|m| match m {
                Mark::Line { points, color, .. } if *color == 0x4472C4 && !is_key(points) => {
                    Some(points.clone())
                }
                _ => None,
            })
            .min_by(|a, b| a[0].0.total_cmp(&b[0].0))
            .unwrap();
        let north = rects(&marks, 0x4472C4);
        let south = rects(&marks, 0xED7D31);
        // From the middle of January's category to March's.
        let middle = |i: usize| (north[i].0 + south[i].0 + south[i].2) / 2.;
        assert!((line[0].0 - middle(0)).abs() < 0.01);
        assert!((line[1].0 - middle(2)).abs() < 0.01);
        let row = |v| row_of(&marks, ("0", 0.), ("60", 60.), v);
        assert!((line[0].1 - row(40. / 3.)).abs() < 0.01);
        assert!((line[1].1 - row(160. / 3.)).abs() < 0.01);
        assert_eq!(text_at(&marks, "Linear (North)").len(), 1);
        let shown = texts(&marks);
        assert!(shown.contains(&"y = 20x - 6.6667"), "{shown:?}");
        assert!(shown.contains(&"R² = 0.9231"), "{shown:?}");

        // A dotted line, cut into dashes; one forecast forward, which the
        // axis takes in: 20·4 - 6.67 = 73.3, so it runs to 80.
        let trend = &mut chart.plots[0].series[0].detail.trendlines[0];
        trend.dashed = true;
        trend.forward = 1.;
        let marks = layout(&chart, &book.chart_data(S, &chart), (480., 300.), &measure);
        let dashes = marks
            .iter()
            .filter(|m| {
                matches!(
                    m,
                    Mark::Line {
                        color: 0x4472C4,
                        ..
                    }
                )
            })
            .count();
        assert!(dashes > 20, "{dashes}");
        assert!(texts(&marks).contains(&"80"));
    }

    #[test]
    fn error_bars_reach_their_amounts_and_the_axis_takes_them_in() {
        let book = book();
        let mut chart = chart(columns());
        let bars = |amount| ErrorBars {
            along_x: false,
            plus: true,
            minus: true,
            amount,
            no_end_cap: false,
            color: None,
            width: None,
        };
        chart.plots[0].series[0].detail.error_bars = vec![bars(ErrorAmount::Fixed(15.))];
        chart.plots[0].series[0].extras.error_bars = 1;
        let marks = layout(&chart, &book.chart_data(S, &chart), (480., 300.), &measure);
        let lines: Vec<Vec<(f32, f32)>> = marks
            .iter()
            .filter_map(|m| match m {
                Mark::Line { points, color, .. } if *color == 0x595959 && !is_key(points) => {
                    Some(points.clone())
                }
                _ => None,
            })
            .collect();
        // A bar and two caps a point.
        assert_eq!(lines.len(), 9);
        // 50 + 15 = 65 needs an axis to 70.
        assert!(texts(&marks).contains(&"70"));
        let row = |v| row_of(&marks, ("0", 0.), ("70", 70.), v);
        let north = rects(&marks, 0x4472C4);
        let march = &lines[6];
        assert!((march[0].0 - (north[2].0 + north[2].2 / 2.)).abs() < 0.01);
        assert!((march[0].1 - row(35.)).abs() < 0.01 && (march[1].1 - row(65.)).abs() < 0.01);

        // Read from cells, by the formula kept under its slot; plus only,
        // no caps.
        chart.plots[0].series[0].detail.error_bars = vec![ErrorBars {
            minus: false,
            no_end_cap: true,
            ..bars(ErrorAmount::Custom {
                plus: Some(Source {
                    formula: Some("Sheet1!$A$9".to_owned()),
                    slot: Some(7),
                    ..Source::default()
                }),
                minus: None,
            })
        }];
        chart.other_formulas = vec![(7, "Sheet1!$C$2:$C$4".to_owned())];
        let data = book.chart_data(S, &chart);
        assert_eq!(
            data.plots[0][0].errors[0].1,
            [Some(30.), Some(-5.), Some(20.)]
        );
        let marks = layout(&chart, &data, (480., 300.), &measure);
        let lines: Vec<Vec<(f32, f32)>> = marks
            .iter()
            .filter_map(|m| match m {
                Mark::Line { points, color, .. } if *color == 0x595959 && !is_key(points) => {
                    Some(points.clone())
                }
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), 3);
        let row = |v| row_of(&marks, ("0", 0.), ("80", 80.), v);
        assert!((lines[2][1].1 - row(70.)).abs() < 0.01, "50 + 20");
        assert!((lines[1][1].1 - row(35.)).abs() < 0.01, "40 - 5");
    }

    #[test]
    fn a_secondary_axis_has_its_own_scale_on_the_far_side() {
        let mut book = book();
        for (row, v) in [(1, "0.1"), (2, "0.3"), (3, "0.2")] {
            book.set_input(S, crate::CellRef::new(row, 3), v).unwrap();
        }
        let mut chart = chart(columns());
        chart.plots[0].series.truncate(1);
        chart.plots.push(Plot {
            kind: PlotKind::Line {
                grouping: Grouping::Standard,
                markers: false,
            },
            series: vec![series(1, 'D')],
            vary_colors: false,
            secondary: true,
            lines: Default::default(),
        });
        chart.plots[1].series[0].detail.labels = Some(labelled(true));
        let marks = layout(&chart, &book.chart_data(S, &chart), (480., 300.), &measure);
        // The primary axis is the columns' alone, 0 to 60; the secondary
        // runs 0 to 0.35 on the right.
        assert!(!text_at(&marks, "60").is_empty());
        let top = text_at(&marks, "0.35")[0];
        assert_eq!(top.3, Align::Start);
        let ten = text_at(&marks, "10")[0];
        assert!(top.1 > ten.1 + 250., "{top:?} right of {ten:?}");
        let line: Vec<(f32, f32)> = marks
            .iter()
            .find_map(|m| match m {
                Mark::Line { points, color, .. } if *color == 0xED7D31 && !is_key(points) => {
                    Some(points.clone())
                }
                _ => None,
            })
            .unwrap();
        let row = |v| row_of(&marks, ("0", 0.), ("0.35", 0.35), v);
        assert!((line[1].1 - row(0.3)).abs() < 0.01);
        // Its labels sit by its own points.
        let label = text_at(&marks, "0.3")
            .into_iter()
            .find(|t| t.1 < top.1)
            .unwrap();
        assert!((label.2 + LABEL_SIZE * LINE / 2. - line[1].1).abs() < 0.01);

        // A scale the file sets.
        chart.secondary_value_axis.min = Some(0.1);
        chart.secondary_value_axis.max = Some(0.4);
        let marks = layout(&chart, &book.chart_data(S, &chart), (480., 300.), &measure);
        let axis = text_at(&marks, "0.4")[0].1;
        let starts: Vec<&str> = placed_texts(&marks)
            .into_iter()
            .filter(|t| t.3 == Align::Start && (t.1 - axis).abs() < 0.01)
            .map(|t| t.0)
            .collect();
        assert_eq!(starts.first(), Some(&"0.1"));
        assert_eq!(starts.last(), Some(&"0.4"));
    }

    /// Rows from A1 charted as `form`, laid out in 480 by 300.
    fn drawn(rows: &[&str], form: ChartForm) -> Vec<Mark> {
        let mut book = Book::new();
        let mut end = crate::CellRef::new(0, 0);
        for (r, row) in rows.iter().enumerate() {
            for (c, text) in row.split(' ').enumerate() {
                end = crate::CellRef::new(r as u32, c as u32);
                book.set_input(S, end, text).unwrap();
            }
        }
        let range = CellRange::new(crate::CellRef::new(0, 0), end);
        let chart = book.chart_from_range(S, range, form).unwrap();
        layout(&chart, &book.chart_data(S, &chart), (480., 300.), &measure)
    }

    fn polygons(marks: &[Mark]) -> Vec<(&[(f32, f32)], u32)> {
        marks
            .iter()
            .filter_map(|m| match m {
                Mark::Polygon { points, fill } => Some((points.as_slice(), *fill)),
                _ => None,
            })
            .collect()
    }

    /// The width of a shape.
    fn across(points: &[(f32, f32)]) -> f32 {
        let xs = || points.iter().map(|p| p.0);
        xs().fold(f32::MIN, f32::max) - xs().fold(f32::MAX, f32::min)
    }

    #[test]
    fn a_scatter_chart_axis_covers_its_x_values() {
        let marks = drawn(&["X Y", "100 1", "150 4", "190 2"], ChartForm::Scatter);
        let texts = texts(&marks);
        assert!(texts.contains(&"200") && texts.contains(&"0"), "{texts:?}");
        // The points stand apart, inside the chart.
        let dots = polygons(&marks);
        assert_eq!(dots.len(), 3);
        assert!(dots.iter().all(|(p, _)| p[0].0 < 480.));
        assert!(dots[1].0[0].0 - dots[0].0[0].0 > 60.);
    }

    #[test]
    fn a_bubble_is_as_large_in_area_as_its_size() {
        let marks = drawn(
            &["W H S", "1 10 4", "2 40 16", "3 25 -9", "4 35 1"],
            ChartForm::Bubble,
        );
        // Largest first, a size below zero left out.
        let bubbles: Vec<f32> = polygons(&marks).iter().map(|(p, _)| across(p)).collect();
        assert_eq!(bubbles.len(), 3);
        assert!((bubbles[0] / bubbles[1] - 2.).abs() < 0.01, "{bubbles:?}");
        assert!((bubbles[0] / bubbles[2] - 4.).abs() < 0.01, "{bubbles:?}");
        // Every bubble is whole, inside the plot.
        for (points, _) in polygons(&marks) {
            assert!(points.iter().all(|p| p.0 > 0. && p.0 < 480. && p.1 < 300.));
        }
    }

    #[test]
    fn a_radar_goes_round_from_the_top() {
        let rows = ["M N", "Jan 40", "Feb 20", "Mar 40", "Apr 0"];
        let marks = drawn(&rows, ChartForm::Radar);
        // Its axis ends at the largest value, no room left above it.
        let shown = texts(&marks);
        for label in ["0", "40", "Jan", "Feb", "Mar", "Apr"] {
            assert!(shown.contains(&label), "{label}: {shown:?}");
        }
        assert!(!shown.contains(&"50"));
        let color = automatic_color(&OFFICE_ACCENTS, 0);
        let line = marks
            .iter()
            .find_map(|m| match m {
                Mark::Line {
                    points, color: c, ..
                } if *c == color => Some(points),
                _ => None,
            })
            .unwrap();
        // Closed: back to where it started.
        assert_eq!((line.len(), line[0]), (5, line[4]));
        let middle = (line[0].1 + line[2].1) / 2.;
        assert!(line[0].1 < middle && (line[0].0 - line[2].0).abs() < 0.01);
        // Feb is halfway out to the right; Apr is at the middle.
        assert!((line[1].0 - line[0].0 - (middle - line[0].1) / 2.).abs() < 0.1);
        assert!((line[3].0 - line[0].0).abs() < 0.01 && (line[3].1 - middle).abs() < 0.01);
        // Filled, it is one shape.
        assert_eq!(polygons(&drawn(&rows, ChartForm::FilledRadar)).len(), 1);
    }

    #[test]
    fn stock_charts_draw_the_day_from_high_to_low() {
        let rows = [
            "Day Open High Low Close",
            "Mon 20 30 12 24",
            "Tue 24 35 18 22",
            "Wed 22 33 19 28",
            "Thu 28 31 25 27",
            "Fri 27 40 22 33",
        ];
        let marks = drawn(&rows, ChartForm::OpenHighLowClose);
        // Closing above the opening price is white, below it dark.
        let bars: Vec<(f32, f32, u32)> = marks
            .iter()
            .filter_map(|m| match m {
                Mark::Rect {
                    y,
                    h,
                    fill: Some(fill),
                    stroke: Some(_),
                    x,
                    ..
                } if *x > 0. => Some((*y, *h, *fill)),
                _ => None,
            })
            .collect();
        assert_eq!([bars[0].2, bars[1].2], [0xFFFFFF, 0x595959]);
        assert!((bars[0].1 / bars[1].1 - 2.).abs() < 0.05, "4 against 2");
        let ranges: Vec<f32> = marks
            .iter()
            .filter_map(|m| match m {
                Mark::Line { points, color, .. } if *color == 0x404040 && !is_key(points) => {
                    Some((points[0].1 - points[1].1).abs())
                }
                _ => None,
            })
            .collect();
        assert_eq!(ranges.len(), 5);
        assert!((ranges[0] / ranges[1] - 18. / 17.).abs() < 0.01);
        // The series draw nothing of their own, so have no key.
        assert!(polygons(&marks).is_empty());
        assert!(texts(&marks).contains(&"High"));
    }

    #[test]
    fn a_contour_is_coloured_in_bands_named_in_its_legend() {
        let rows = ["M N S", "Jan 10 30", "Feb 40 25", "Mar 25 15"];
        let marks = drawn(&rows, ChartForm::Contour);
        let shown = texts(&marks);
        for label in ["0-10", "10-20", "30-40", "Jan", "Mar", "N", "S"] {
            assert!(shown.contains(&label), "{label}: {shown:?}");
        }
        // The lowest corner is in the band above it, the highest in the
        // last, and all of the plot is covered.
        let fills: Vec<u32> = polygons(&marks).iter().map(|p| p.1).collect();
        assert!(fills.contains(&OFFICE_ACCENTS[1]) && fills.contains(&OFFICE_ACCENTS[3]));
        // Only lines, in the bands' colours, when it is a wireframe.
        let marks = drawn(&rows, ChartForm::WireframeContour);
        assert!(polygons(&marks).is_empty());
        assert!(
            marks
                .iter()
                .any(|m| matches!(m, Mark::Line { color, .. } if *color == OFFICE_ACCENTS[2]))
        );
    }

    #[test]
    fn a_line_plot_draws_its_drop_lines_high_low_lines_and_bars() {
        let mut chart = chart(PlotKind::Line {
            grouping: Grouping::Standard,
            markers: false,
        });
        let book = book();
        let count =
            |chart: &Chart| layout(chart, &book.chart_data(S, chart), (480., 300.), &measure).len();
        let plain = count(&chart);
        chart.plots[0].lines.drop = true;
        assert_eq!(count(&chart), plain + 3);
        chart.plots[0].lines.high_low = true;
        assert_eq!(count(&chart), plain + 6);
        chart.plots[0].lines.up_down = Some(UpDownBars::default());
        assert_eq!(count(&chart), plain + 9);
        // Columns have none of them.
        chart.plots[0].kind = columns();
        let with = count(&chart);
        chart.plots[0].lines = PlotLines::default();
        assert_eq!(count(&chart), with);
    }
}
