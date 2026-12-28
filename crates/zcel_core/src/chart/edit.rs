//! Making and changing charts: a chart built from a block of cells the
//! way Excel infers its series, and the edits the chart dialog makes
//! (kind, title, legend, series added, removed and given ranges, colours,
//! line widths and markers, and the axes' titles, scales and formats).
//!
//! An edit that keeps the kind keeps the chart's plots as they are, so a
//! save can patch the file's chart part in place: new ranges in their
//! formulas, a series taken out or put in, a colour or an axis changed
//! where it is. Changing the kind rebuilds the plots from the series,
//! which a save writes afresh, carrying over what the file had that zcel
//! does not draw; see `Chart::same_plots` and `Chart::set_type`.

use super::look::Painted;
use super::{
    AxisOptions, Blanks, Chart, ChartChoice, ChartForm, Crossing, Extended, Grouping, LegendPos,
    Plot, PlotKind, Series, Source, palette,
};
use crate::formula::{self, Expr, quote_sheet_name};
use crate::print::absolute_range;
use crate::{Book, CellRange, CellRef, CellValue, SheetId};

/// The kinds of chart zcel makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChartType {
    /// Clustered columns.
    Column,
    /// Clustered bars.
    Bar,
    Line,
    Pie,
    Scatter,
    Area,
    Bubble,
    Stock,
    /// Contours, as seen from above.
    Surface,
    Radar,
    Treemap,
    Sunburst,
    /// Histograms and Pareto charts.
    Histogram,
    BoxWhisker,
    Waterfall,
    Funnel,
}

impl ChartType {
    pub const ALL: [Self; 16] = [
        Self::Column,
        Self::Bar,
        Self::Line,
        Self::Pie,
        Self::Scatter,
        Self::Area,
        Self::Bubble,
        Self::Stock,
        Self::Surface,
        Self::Radar,
        Self::Treemap,
        Self::Sunburst,
        Self::Histogram,
        Self::BoxWhisker,
        Self::Waterfall,
        Self::Funnel,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Column => "Column",
            Self::Bar => "Bar",
            Self::Line => "Line",
            Self::Pie => "Pie",
            Self::Scatter => "Scatter",
            Self::Area => "Area",
            Self::Bubble => "Bubble",
            Self::Stock => "Stock",
            Self::Surface => "Surface",
            Self::Radar => "Radar",
            Self::Treemap => "Treemap",
            Self::Sunburst => "Sunburst",
            Self::Histogram => "Histogram",
            Self::BoxWhisker => "Box & Whisker",
            Self::Waterfall => "Waterfall",
            Self::Funnel => "Funnel",
        }
    }

    /// The plot a new chart of this kind has, with Excel's defaults.
    pub fn plot_kind(self) -> PlotKind {
        ChartForm::from(self).plot_kind()
    }

    /// The kind a plot is, as near as this list comes.
    pub fn of(kind: &PlotKind) -> Option<Self> {
        Some(match kind {
            PlotKind::Bar {
                horizontal: false, ..
            } => Self::Column,
            PlotKind::Bar {
                horizontal: true, ..
            } => Self::Bar,
            PlotKind::Line { .. } => Self::Line,
            PlotKind::Pie { .. } => Self::Pie,
            PlotKind::Scatter { .. } => Self::Scatter,
            PlotKind::Area { .. } => Self::Area,
            PlotKind::Bubble { .. } => Self::Bubble,
            PlotKind::Stock => Self::Stock,
            PlotKind::Surface { .. } => Self::Surface,
            PlotKind::Radar { .. } => Self::Radar,
            PlotKind::Extended(kind) => match kind {
                Extended::Waterfall { .. } => Self::Waterfall,
                Extended::Funnel => Self::Funnel,
                Extended::Histogram { .. } => Self::Histogram,
                Extended::BoxWhisker(_) => Self::BoxWhisker,
                Extended::Treemap { .. } => Self::Treemap,
                Extended::Sunburst => Self::Sunburst,
            },
            PlotKind::Other(_) => return None,
        })
    }
}

/// One of the things a series reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeriesPart {
    Name,
    /// Category labels, or a scatter series' x values.
    Categories,
    Values,
    /// The sizes of a bubble series' bubbles.
    Sizes,
}

/// One of the chart's axes the dialog edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisPart {
    /// Along the categories, or a scatter chart's x values.
    Category,
    Value,
    /// The value axis of the plots on the secondary axes.
    SecondaryValue,
    /// Their category (or x) axis.
    SecondaryCategory,
}

impl AxisPart {
    /// The other axis of its pair.
    fn crossed_by(self) -> Self {
        match self {
            Self::Category => Self::Value,
            Self::Value => Self::Category,
            Self::SecondaryValue => Self::SecondaryCategory,
            Self::SecondaryCategory => Self::SecondaryValue,
        }
    }
}

/// What the chart dialog edits of an axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisField {
    Title,
    Min,
    Max,
    /// The step between labels.
    MajorUnit,
    /// The number format of the labels; empty follows the data's.
    Format,
    /// The base of a logarithmic axis; empty for a plain one.
    LogBase,
    /// Where the other axis of the pair crosses it: `min`, `max` or a
    /// number; empty for zero.
    Crossed,
}

/// What can go wrong setting a series' range or an axis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChartInputError {
    /// Values and categories must name cells.
    NotARange,
    /// There is no such series.
    NoSeries,
    /// An axis bound or unit must be a number.
    NotANumber,
    /// The unit between an axis' labels must be more than zero.
    NotPositive,
    /// An axis must start below where it ends.
    MinNotBelowMax,
    /// The base of a logarithmic axis is from 2 to 1000, as in Excel.
    NotABase,
    /// A logarithmic axis has no zero.
    NotAboveZero,
    /// Where an axis is crossed is `min`, `max` or a number.
    NotACrossing,
    /// A setting of 3-D Rotation is a number from one to another.
    NotWithin(i32, i32),
}

impl std::fmt::Display for ChartInputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotWithin(from, to) => return write!(f, "Type a number from {from} to {to}"),
            Self::NotARange => "Type a range of cells, like =Sheet1!$B$2:$B$5",
            Self::NoSeries => "The chart has no such series",
            Self::NotANumber => "Type a number, or leave it empty for automatic",
            Self::NotPositive => "The unit must be more than zero",
            Self::MinNotBelowMax => "The minimum must be less than the maximum",
            Self::NotABase => "The base must be from 2 to 1000",
            Self::NotAboveZero => "The bounds of a logarithmic axis must be more than zero",
            Self::NotACrossing => "Type a number, min or max, or leave it empty for automatic",
        })
    }
}

impl Source {
    /// A source reading `formula` (no leading `=`).
    pub fn reading(formula: impl Into<String>) -> Self {
        Self {
            formula: Some(formula.into()),
            ..Self::default()
        }
    }

    /// Text written in the chart.
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            cached: vec![Some(super::Datum::Text(text.into()))],
            ..Self::default()
        }
    }

    /// The source as the chart dialog shows it: `=` and the formula, or
    /// the text written in the chart.
    pub fn input(&self) -> String {
        if let Some(f) = &self.formula {
            return format!("={f}");
        }
        self.cached
            .iter()
            .flatten()
            .map(|d| match d {
                super::Datum::Text(t) => t.clone(),
                super::Datum::Number(n) => crate::format_general(*n),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

impl Chart {
    /// The kind of the chart, or of its first plot when it is of several.
    pub fn chart_type(&self) -> Option<ChartType> {
        match self.form() {
            Some(form) => Some(form.chart_type()),
            None => ChartType::of(&self.plots.first()?.kind),
        }
    }

    /// Every series of every plot, in order.
    pub fn all_series(&self) -> impl Iterator<Item = &Series> {
        self.plots.iter().flat_map(|p| &p.series)
    }

    fn nth_series_mut(&mut self, n: usize) -> Option<&mut Series> {
        self.plots.iter_mut().flat_map(|p| &mut p.series).nth(n)
    }

    /// Makes the chart one of `kind`, in the first form of its gallery that
    /// can draw its series,
    /// unless it is one already, in whatever form (see
    /// [`Chart::set_form`]).
    pub fn set_type(&mut self, kind: ChartType) {
        let one_each = |secondary: bool| {
            self.plots
                .iter()
                .filter(|p| p.secondary == secondary)
                .count()
                <= 1
        };
        let of_kind = self.form().map(ChartForm::chart_type) == Some(kind)
            || self
                .plots
                .iter()
                .all(|p| ChartType::of(&p.kind) == Some(kind));
        if !self.plots.is_empty() && of_kind && one_each(false) && one_each(true) {
            return;
        }
        self.set_form(ChartForm::for_count(kind, self.all_series().count()));
    }

    /// What the chart has that a chart of `form` cannot, and changing to
    /// it takes away.
    pub fn lost_by_type(&self, form: impl Into<ChartForm>) -> Vec<&'static str> {
        let form = form.into();
        let kind = form.chart_type();
        let extras = || self.all_series().map(|s| s.extras);
        let mut lost = Vec::new();
        if !form.has_trendlines() && extras().any(|e| e.trendlines > 0) {
            lost.push("trendlines");
        }
        if !form.has_error_bars() {
            if extras().any(|e| e.error_bars > 0 || e.x_error_bars > 0) {
                lost.push("error bars");
            }
            if self.plots.iter().any(|p| p.secondary) && self.chart_type() != Some(ChartType::Stock)
            {
                lost.push("a secondary axis");
            }
        } else if !kind.plot_kind().has_x_values() && extras().any(|e| e.x_error_bars > 0) {
            lost.push("horizontal error bars");
        }
        if kind == ChartType::Surface && extras().any(|e| e.labels) {
            lost.push("data labels");
        }
        lost
    }

    /// A warning to show before the chart becomes a chart of `form`, if
    /// that takes something away.
    pub fn type_warning(&self, form: impl Into<ChartForm>) -> Option<String> {
        let form = form.into();
        let lost = self.lost_by_type(form);
        let (last, rest) = lost.split_last()?;
        let list = if rest.is_empty() {
            (*last).to_owned()
        } else {
            format!("{} or {last}", rest.join(", "))
        };
        // Named for its form where that is what cannot have them.
        let name = match form.grouping() {
            Grouping::Standard => form.chart_type().name(),
            _ => form.name(),
        };
        Some(format!(
            "A {} chart cannot have {list}: they are removed on OK.",
            name.to_lowercase()
        ))
    }

    /// Sets the title from what was typed: empty for none, `=` and a
    /// reference to read it from a cell, else the text itself.
    pub fn set_title(&mut self, input: &str) {
        let input = input.trim();
        self.title = if input.is_empty() {
            None
        } else if let Some(formula) = input.strip_prefix('=') {
            Some(Source::reading(formula.trim()))
        } else {
            Some(Source::text(input))
        };
        // With no title of its own, none is shown in its place.
        self.auto_title_deleted = self.title.is_none();
    }

    /// The title as the chart dialog shows it.
    pub fn title_input(&self) -> String {
        self.title.as_ref().map(Source::input).unwrap_or_default()
    }

    /// Sets what the `n`th series reads for `part` from what was typed:
    /// `=` and a reference, or for a name plain text; empty takes the
    /// name or categories away (values must name cells).
    pub fn set_series_input(
        &mut self,
        n: usize,
        part: SeriesPart,
        input: &str,
    ) -> Result<(), ChartInputError> {
        let input = input.trim();
        let formula = input.strip_prefix('=').map(str::trim);
        let source = match (part, formula) {
            (_, Some(f)) if !f.is_empty() => Some(Source::reading(f)),
            (SeriesPart::Name, None) if !input.is_empty() => Some(Source::text(input)),
            (SeriesPart::Name | SeriesPart::Categories | SeriesPart::Sizes, _)
                if input.is_empty() =>
            {
                None
            }
            // A bare reference for a range is taken as one.
            (SeriesPart::Categories | SeriesPart::Values | SeriesPart::Sizes, None)
                if !input.is_empty() =>
            {
                Some(Source::reading(input))
            }
            _ => return Err(ChartInputError::NotARange),
        };
        self.keeping_title(|chart| {
            let series = chart.nth_series_mut(n).ok_or(ChartInputError::NoSeries)?;
            let slot = match part {
                SeriesPart::Name => &mut series.name,
                SeriesPart::Categories => &mut series.categories,
                SeriesPart::Values => &mut series.values,
                SeriesPart::Sizes => &mut series.sizes,
            };
            // A changed formula keeps its place in the file.
            let keep = slot.as_ref().and_then(|s| s.slot);
            *slot = source.map(|mut s| {
                if s.formula.is_some() {
                    s.slot = keep;
                }
                s
            });
            Ok(())
        })
    }

    /// Whether two charts have the same plots, series by series, in all
    /// but the formulas they read: what decides whether a save can patch a
    /// chart part's formulas or must write its plots afresh.
    pub fn same_plots(&self, other: &Self) -> bool {
        let shape = |s: &Series, varies: bool, lined: bool| {
            let has = |s: &Option<Source>| s.as_ref().map(|s| s.formula.is_some());
            // Slices Excel writes out in the palette's colours are none
            // of their own either, nor is a bar in the colour of its
            // series.
            let theirs = s.fill.or(s.line);
            let theirs = theirs.unwrap_or_else(|| self.automatic_color(s.index));
            let count = s.values.as_ref().map_or(0, |v| v.cached.len() as u32).max(
                s.point_fills
                    .iter()
                    .map(|(i, _)| i.saturating_add(1))
                    .max()
                    .unwrap_or(0),
            );
            let points: Vec<(u32, u32)> = s
                .point_fills
                .iter()
                .copied()
                .filter(|(i, c)| {
                    *c != match varies {
                        true => self.automatic_point_tone(*i, count).rgb(&self.accents),
                        false => theirs,
                    }
                })
                .collect();
            // A colour that is the series' automatic one is no colour of
            // its own: Excel writes its accents out on every series.
            let auto = self.automatic_color(s.index);
            let own = |c: Option<u32>| c.filter(|c| *c != auto);
            (
                s.index,
                has(&s.name),
                has(&s.categories),
                // Sizes written in the chart are Excel's for bubbles all
                // alike.
                (has(&s.values), has(&s.sizes) == Some(true)),
                own(s.fill),
                own(s.drawn_line(lined)),
                lined && s.no_line,
                s.line_width,
                s.markers,
                s.smooth,
                points,
            )
        };
        let varies = |p: &Plot| {
            matches!(p.kind, PlotKind::Pie { .. }) || (p.vary_colors && p.series.len() == 1)
        };
        // Turning a chart keeps its plots; giving it depth does not.
        let depth = |c: &Self| c.view.map(|v| v.in_depth);
        self.data_table == other.data_table
            && depth(self) == depth(other)
            && self.plots.len() == other.plots.len()
            && self.plots.iter().zip(&other.plots).all(|(a, b)| {
                a.kind == b.kind
                    && a.vary_colors == b.vary_colors
                    && a.secondary == b.secondary
                    && a.lines.same_as(&b.lines)
                    && a.series.len() == b.series.len()
                    && a.series.iter().zip(&b.series).all(|(x, y)| {
                        shape(x, varies(a), self.is_lined(a))
                            == shape(y, varies(b), other.is_lined(b))
                            // Text written in the chart is no formula to
                            // patch.
                            && [(&x.name, &y.name), (&x.categories, &y.categories), (&x.values, &y.values)]
                                .iter()
                                .all(|(p, q)| match (p, q) {
                                    (Some(p), Some(q)) if p.formula.is_none() => p.cached == q.cached,
                                    _ => true,
                                })
                    })
            })
            // A pie has no axes in the file to compare.
            && (self.plots.iter().all(|p| matches!(p.kind, PlotKind::Pie { .. }))
                || self
                    .axes()
                    .iter()
                    .zip(other.axes())
                    .all(|(a, b)| a.same_as(b)))
    }
}

impl Series {
    /// The colour of its line where one is drawn, `lined` for a line or a
    /// scatter series: that of one turned off is not in its file.
    pub fn drawn_line(&self, lined: bool) -> Option<u32> {
        self.line.filter(|_| !(lined && self.no_line))
    }
}

impl Chart {
    /// Whether the chart has axes to edit: all but pies, treemaps and
    /// sunbursts (and kinds zcel does not draw).
    pub fn has_axes(&self) -> bool {
        self.plots.iter().any(|p| match &p.kind {
            PlotKind::Pie { .. } | PlotKind::Other(_) => false,
            PlotKind::Extended(kind) => kind.has_category_axis(),
            _ => true,
        })
    }

    /// Whether the chart has plots on the secondary axes, whose value
    /// axis can be edited.
    pub fn has_secondary_axis(&self) -> bool {
        self.has_axes() && self.plots.iter().any(|p| p.secondary)
    }

    pub fn axis(&self, axis: AxisPart) -> &AxisOptions {
        match axis {
            AxisPart::Category => &self.category_axis,
            AxisPart::Value => &self.value_axis,
            AxisPart::SecondaryValue => &self.secondary_value_axis,
            AxisPart::SecondaryCategory => &self.secondary_category_axis,
        }
    }

    pub fn axis_mut(&mut self, axis: AxisPart) -> &mut AxisOptions {
        match axis {
            AxisPart::Category => &mut self.category_axis,
            AxisPart::Value => &mut self.value_axis,
            AxisPart::SecondaryValue => &mut self.secondary_value_axis,
            AxisPart::SecondaryCategory => &mut self.secondary_category_axis,
        }
    }

    /// What the chart dialog shows for `field` of `axis`: empty for
    /// automatic (or no title).
    pub fn axis_input(&self, axis: AxisPart, field: AxisField) -> String {
        let opts = self.axis(axis);
        let number = |n: Option<f64>| n.map(crate::format_general).unwrap_or_default();
        match field {
            AxisField::Title => opts.title.as_ref().map(Source::input).unwrap_or_default(),
            AxisField::Min => number(opts.min),
            AxisField::Max => number(opts.max),
            AxisField::MajorUnit => number(opts.major_unit),
            AxisField::Format => opts.format.clone().unwrap_or_default(),
            AxisField::LogBase => number(opts.log),
            AxisField::Crossed => match self.axis(axis.crossed_by()).crosses {
                Crossing::Auto => String::new(),
                Crossing::Min => "min".to_owned(),
                Crossing::Max => "max".to_owned(),
                Crossing::At(v) => crate::format_general(v),
            },
        }
    }

    /// Sets `field` of `axis` from what was typed; empty takes the title
    /// away, or makes a bound, the unit or the format automatic.
    pub fn set_axis_input(
        &mut self,
        axis: AxisPart,
        field: AxisField,
        input: &str,
    ) -> Result<(), ChartInputError> {
        let input = input.trim();
        let text = (!input.is_empty()).then(|| input.to_owned());
        let number = || -> Result<Option<f64>, ChartInputError> {
            if input.is_empty() {
                return Ok(None);
            }
            input
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .map(Some)
                .ok_or(ChartInputError::NotANumber)
        };
        if field == AxisField::Crossed {
            self.axis_mut(axis.crossed_by()).crosses = match input.to_lowercase().as_str() {
                "" => Crossing::Auto,
                "min" => Crossing::Min,
                "max" => Crossing::Max,
                _ => number()
                    .ok()
                    .flatten()
                    .map(Crossing::At)
                    .ok_or(ChartInputError::NotACrossing)?,
            };
            return Ok(());
        }
        let opts = self.axis_mut(axis);
        match field {
            // `=` and a reference reads the title from a cell, as the
            // chart's title does; a formula keeps its place in the file.
            AxisField::Title => {
                let keep = opts.title.as_ref().and_then(|t| t.slot);
                opts.title = text.map(|t| match t.strip_prefix('=') {
                    Some(f) => Source {
                        slot: keep,
                        ..Source::reading(f.trim())
                    },
                    None => Source::text(t),
                });
            }
            AxisField::Format => opts.format = text,
            AxisField::Min => opts.min = number()?,
            AxisField::Max => opts.max = number()?,
            AxisField::MajorUnit => {
                let unit = number()?;
                if unit.is_some_and(|u| u <= 0.) {
                    return Err(ChartInputError::NotPositive);
                }
                opts.major_unit = unit;
            }
            AxisField::LogBase => {
                let base = number()?;
                if base.is_some_and(|b| !(2. ..=1000.).contains(&b)) {
                    return Err(ChartInputError::NotABase);
                }
                opts.log = base;
            }
            // Of the other axis, above.
            AxisField::Crossed => {}
        }
        if opts.log.is_some() && [opts.min, opts.max].iter().flatten().any(|v| *v <= 0.) {
            return Err(ChartInputError::NotAboveZero);
        }
        if let (Some(min), Some(max)) = (opts.min, opts.max)
            && min >= max
        {
            return Err(ChartInputError::MinNotBelowMax);
        }
        Ok(())
    }

    /// Adds a series to the chart's first plot, after its others, and
    /// returns where it is among all the chart's series. Like Excel's, it
    /// takes the lowest index no series has (which picks its automatic
    /// colour) and the look of the series before it, and reads the same
    /// categories; what it reads is left to set.
    pub fn add_series(&mut self) -> usize {
        self.keeping_title(|chart| chart.keeping_entries(Self::put_series))
    }

    fn put_series(&mut self) -> usize {
        // In a monochromatic palette the others take new shades.
        if self.palette_counts_series() {
            self.forget_automatic_colors();
        }
        let taken: Vec<u32> = self.all_series().map(|s| s.index).collect();
        let index = (0..).find(|i| !taken.contains(i)).unwrap_or_default();
        if self.plots.is_empty() {
            self.plots
                .push(Plot::new(ChartType::Column.plot_kind(), Vec::new()));
        }
        let plot = &mut self.plots[0];
        let series = match plot.series.last() {
            Some(last) => Series {
                index,
                categories: last.categories.clone().map(|mut c| {
                    c.slot = None;
                    c
                }),
                no_line: last.no_line,
                line_width: last.line_width,
                markers: last.markers,
                smooth: last.smooth,
                ..Series::default()
            },
            None => Series {
                index,
                no_line: matches!(plot.kind, PlotKind::Scatter { lines: false, .. }),
                ..Series::default()
            },
        };
        plot.series.push(series);
        plot.series.len() - 1
    }

    /// Takes the `n`th series out of the chart; a plot left with none goes
    /// too, unless it is the last. The others keep their indexes, and so
    /// their colours, as in Excel. `false` if there is no such series.
    pub fn remove_series(&mut self, n: usize) -> bool {
        self.keeping_title(|chart| chart.keeping_entries(|chart| chart.take_series(n)))
    }

    fn take_series(&mut self, n: usize) -> bool {
        // Excel leaves the others their shades.
        if self.palette_counts_series() && n < self.all_series().count() {
            self.pin_automatic_colors();
        }
        let mut at = n;
        for p in 0..self.plots.len() {
            let count = self.plots[p].series.len();
            if at < count {
                let gone = self.plots[p].series.remove(at).index;
                self.forget_series(gone);
                if self.plots[p].series.is_empty() && self.plots.len() > 1 {
                    self.plots.remove(p);
                }
                return true;
            }
            at -= count;
        }
        false
    }

    /// Forgets what was set by hand on the series of `index` and how it
    /// was painted: a series added later can take its index, and is
    /// another.
    fn forget_series(&mut self, index: u32) {
        self.formats
            .retain(|(part, _)| part.series() != Some(index));
        self.places.retain(|(part, _)| part.series() != Some(index));
        if self.look().series.iter().any(|l| l.index == index) {
            let mut look = self.look().clone();
            look.series.retain(|l| l.index != index);
            self.painted = Painted::new(look);
        }
    }

    /// The plot the `n`th series is in.
    fn plot_of(&self, n: usize) -> Option<&Plot> {
        let mut at = n;
        for plot in &self.plots {
            if at < plot.series.len() {
                return Some(plot);
            }
            at -= plot.series.len();
        }
        None
    }

    /// Whether the `n`th series is a line or a scatter series (or a
    /// radar's), which has a line width and markers to set.
    pub fn series_is_lined(&self, n: usize) -> bool {
        self.plot_of(n).is_some_and(|p| self.is_lined(p))
    }

    /// The colour of the `n`th series as drawn: its own, or its automatic
    /// one.
    pub fn series_color(&self, n: usize) -> Option<u32> {
        let lined = self.series_is_lined(n);
        let s = self.all_series().nth(n)?;
        let own = if lined && !s.no_line {
            s.line.or(s.fill)
        } else {
            s.fill.or(s.line)
        };
        Some(own.unwrap_or_else(|| self.automatic_color(s.index)))
    }

    /// Whether the `n`th series has a colour of its own, other than its
    /// automatic one.
    pub fn series_has_color(&self, n: usize) -> bool {
        self.all_series().nth(n).is_some_and(|s| {
            let auto = self.automatic_color(s.index);
            [s.fill, s.line].iter().flatten().any(|c| *c != auto)
        })
    }

    /// Gives the `n`th series a colour of its own, or with `None` its
    /// automatic one: the fill of bars, areas and slices, the line of a
    /// line or a scatter series, or the markers of a scatter series that
    /// has no line (whose colour Excel keeps in the fill).
    pub fn set_series_color(&mut self, n: usize, color: Option<u32>) -> bool {
        let lined = self.series_is_lined(n);
        let Some(s) = self.nth_series_mut(n) else {
            return false;
        };
        match color {
            None => (s.fill, s.line) = (None, None),
            Some(_) if lined && !s.no_line => s.line = color,
            Some(_) => s.fill = color,
        }
        true
    }

    /// Sets the line width, in points, of the `n`th series, a line or
    /// scatter series; `None` for the automatic width.
    pub fn set_series_line_width(&mut self, n: usize, width: Option<f32>) -> bool {
        let lined = self.series_is_lined(n);
        match self.nth_series_mut(n) {
            Some(s) if lined => {
                s.line_width = width;
                true
            }
            _ => false,
        }
    }

    /// Marks the points of the `n`th series, a line or scatter series, or
    /// stops marking them.
    pub fn set_series_markers(&mut self, n: usize, markers: bool) -> bool {
        let lined = self.series_is_lined(n);
        match self.nth_series_mut(n) {
            Some(s) if lined => {
                s.markers = Some(markers);
                true
            }
            _ => false,
        }
    }

    /// Whether the `n`th series marks its points, as drawn.
    pub fn series_markers(&self, n: usize) -> bool {
        let default = match self.plot_of(n).map(|p| &p.kind) {
            Some(
                PlotKind::Line { markers, .. }
                | PlotKind::Scatter { markers, .. }
                | PlotKind::Radar { markers, .. },
            ) => *markers,
            Some(PlotKind::Stock) => true,
            _ => return false,
        };
        self.all_series()
            .nth(n)
            .and_then(|s| s.markers)
            .unwrap_or(default)
    }

    /// Whether the points of the `n`th series can each have a colour of
    /// their own: a bar's, a column's or a slice's.
    pub fn series_has_point_colors(&self, n: usize) -> bool {
        self.plot_of(n).is_some_and(|p| match &p.kind {
            PlotKind::Bar { .. } | PlotKind::Pie { .. } => true,
            // A box is its series'.
            PlotKind::Extended(kind) => !matches!(kind, Extended::BoxWhisker(_)),
            _ => false,
        })
    }

    /// Whether the `n`th series' points take a colour each, as a pie's
    /// slices do.
    pub fn series_varies(&self, n: usize) -> bool {
        let count = self.plot_of(n).map_or(0, |p| p.series.len());
        self.plot_of(n).is_some_and(|p| {
            matches!(p.kind, PlotKind::Pie { .. }) || (p.vary_colors && count == 1)
        })
    }

    /// The colour point `point` (of `count`) of the `n`th series is drawn
    /// in: its own, or the one it takes from the series or the palette.
    pub fn point_color(&self, n: usize, point: u32, count: u32) -> Option<u32> {
        let s = self.all_series().nth(n)?;
        if let Some(c) = super::of_point(&s.point_fills, point) {
            return Some(*c);
        }
        if self.series_varies(n) {
            return Some(self.automatic_point_tone(point, count).rgb(&self.accents));
        }
        self.series_color(n)
    }

    /// Whether point `point` (of `count`) of the `n`th series has a colour
    /// of its own, other than the one it would take.
    pub fn point_has_color(&self, n: usize, point: u32, count: u32) -> bool {
        let Some(s) = self.all_series().nth(n) else {
            return false;
        };
        let Some(own) = super::of_point(&s.point_fills, point) else {
            return false;
        };
        let taken = if self.series_varies(n) {
            self.automatic_point_tone(point, count).rgb(&self.accents)
        } else {
            self.series_color(n).unwrap_or_default()
        };
        *own != taken
    }

    /// Gives point `point` of the `n`th series a colour of its own (a
    /// `dPt`), or with `None` the one it takes. Only bars, columns and
    /// slices have them. `false` if the point cannot.
    pub fn set_point_color(&mut self, n: usize, point: u32, color: Option<u32>) -> bool {
        if !self.series_has_point_colors(n) {
            return false;
        }
        let Some(s) = self.nth_series_mut(n) else {
            return false;
        };
        s.point_fills.retain(|(i, _)| *i != point);
        if let Some(color) = color {
            let at = s.point_fills.partition_point(|(i, _)| *i < point);
            s.point_fills.insert(at, (point, color));
        }
        true
    }

    /// Colours that are what the palette gives now, as Excel writes them
    /// out on every series and slice, are made automatic again, to follow
    /// the palette or the series about them as those change.
    fn forget_automatic_colors(&mut self) {
        let autos: Vec<u32> = self
            .all_series()
            .map(|s| self.automatic_color(s.index))
            .collect();
        let varies: Vec<bool> = (0..autos.len()).map(|n| self.series_varies(n)).collect();
        // The points in a colour the palette does not give them.
        let own: Vec<Vec<(u32, u32)>> = self
            .all_series()
            .map(|s| {
                let ends = s.point_fills.iter().map(|(i, _)| i.saturating_add(1));
                let count = ends.max().unwrap_or(0);
                let taken = |i| self.automatic_point_tone(i, count).rgb(&self.accents);
                let mut fills = s.point_fills.clone();
                fills.retain(|&(i, c)| taken(i) != c);
                fills
            })
            .collect();
        for (n, s) in self
            .plots
            .iter_mut()
            .flat_map(|p| &mut p.series)
            .enumerate()
        {
            let auto = autos[n];
            if s.fill == Some(auto) {
                s.fill = None;
            }
            if s.line == Some(auto) {
                s.line = None;
            }
            if varies[n] {
                s.point_fills.clone_from(&own[n]);
            }
        }
    }

    /// Gives every series without a colour of its own the one it is drawn
    /// in now, so that it keeps it as the series about it change.
    fn pin_automatic_colors(&mut self) {
        let lined: Vec<bool> = (0..self.all_series().count())
            .map(|n| self.series_is_lined(n))
            .collect();
        let autos: Vec<u32> = self
            .all_series()
            .map(|s| self.automatic_color(s.index))
            .collect();
        for (n, s) in self
            .plots
            .iter_mut()
            .flat_map(|p| &mut p.series)
            .enumerate()
        {
            if s.fill.is_some() || s.line.is_some() {
                continue;
            }
            if lined[n] && !s.no_line {
                s.line = Some(autos[n]);
            } else {
                s.fill = Some(autos[n]);
            }
        }
    }

    /// Changes the chart's palette (Change Colors), as Excel's does: the
    /// series and slices that had the old palette's colours take the new
    /// one's, and those with colours of their own keep them.
    pub fn set_palette(&mut self, id: u32) {
        if !palette::is_palette(id) || id == self.palette {
            return;
        }
        self.forget_automatic_colors();
        self.palette = id;
    }

    /// Whether the palette spreads one colour over the series there are,
    /// so that their number changes each one's.
    fn palette_counts_series(&self) -> bool {
        palette::method(self.palette) != palette::Method::Cycle
    }
}

/// How a block of cells is read, where that is not left to what is in it.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Reading {
    /// The first column names the points, though it holds numbers.
    pub(super) labels: bool,
    /// Whether the series run along the rows.
    pub(super) by_rows: Option<bool>,
}

impl Book {
    /// Whether `formula` names cells a chart series can read.
    pub fn chart_formula_reads_cells(&self, sheet: SheetId, formula: &str) -> bool {
        self.chart_ranges(sheet, formula)
            .is_some_and(|ranges| !ranges.is_empty())
    }

    /// `formula`, typed on `sheet`, with the sheet of what it names, as a
    /// chart's formulas have it: Excel follows the cells of no other. The
    /// cells for a name; `None` for one that reads none.
    pub fn chart_formula_in_full(&self, sheet: SheetId, formula: &str) -> Option<String> {
        let ranges = self.chart_ranges(sheet, formula)?;
        if !self.chart_formula_is_bare(formula) && !ranges.is_empty() {
            return Some(formula.to_owned());
        }
        let ranges: Vec<String> = ranges
            .into_iter()
            .map(|(sheet, range)| {
                let sheet = quote_sheet_name(self.sheet_name(sheet));
                format!("{sheet}!{}", absolute_range(range))
            })
            .collect();
        match ranges.as_slice() {
            [] => None,
            [one] => Some(one.clone()),
            _ => Some(format!("({})", ranges.join(","))),
        }
    }

    /// [`Self::chart_formula_in_full`] for what a series or a title reads,
    /// which may be a name: that stays one, with the sheet it was typed on.
    pub fn chart_reference_in_full(&self, sheet: SheetId, formula: &str) -> Option<String> {
        let full = self.chart_formula_in_full(sheet, formula)?;
        let named = self.parsed_chart_formula(formula);
        Some(match named {
            Some(Expr::Name(name)) => {
                format!("{}!{name}", quote_sheet_name(self.sheet_name(sheet)))
            }
            _ => full,
        })
    }

    fn parsed_chart_formula(&self, formula: &str) -> Option<Expr> {
        let text = formula.trim().trim_start_matches('=');
        formula::parse_with(text, &|n| self.worksheet_by_name(n)).ok()
    }

    /// Whether some of a chart formula is without its sheet.
    fn chart_formula_is_bare(&self, formula: &str) -> bool {
        fn bare(expr: &Expr) -> bool {
            match expr {
                Expr::Ref(_) | Expr::Range(_) | Expr::Name(_) => true,
                Expr::Union(parts) => parts.iter().any(bare),
                _ => false,
            }
        }
        self.parsed_chart_formula(formula).is_some_and(|e| bare(&e))
    }

    /// Whether a chart formula reads cells along one row.
    pub fn chart_formula_is_row(&self, sheet: SheetId, formula: &str) -> bool {
        let ranges = self.chart_ranges(sheet, formula).unwrap_or_default();
        matches!(ranges.as_slice(), [(_, r)] if r.rows() == 1 && r.cols() > 1)
    }

    /// How many cells the ranges of a chart formula hold; 0 for one that
    /// reads no cells.
    pub fn chart_formula_cell_count(&self, sheet: SheetId, formula: &str) -> u64 {
        self.chart_ranges(sheet, formula)
            .unwrap_or_default()
            .iter()
            .map(|(_, r)| u64::from(r.rows()) * u64::from(r.cols()))
            .sum()
    }

    /// How many of the first columns of `area` hold words, or nothing,
    /// under their headings: the levels of a hierarchy.
    pub(super) fn leading_words(&self, sheet: SheetId, area: CellRange) -> u32 {
        let Some(used) = self.used_range(sheet) else {
            return 0;
        };
        let last = area.end.row.min(used.end.row);
        let first = area.start.row + u32::from(area.start.row < last);
        (area.start.col..=area.end.col.min(used.end.col))
            .take_while(|&col| {
                (first..=last).all(|row| {
                    let value = self.get(sheet, CellRef::new(row, col));
                    matches!(value, None | Some(CellValue::Text(_)))
                })
            })
            .count() as u32
    }

    /// A chart of `choice` drawing the cells of `range` on `sheet`, with its
    /// series found as Excel finds them: a first row of text holds the
    /// series' names and a first column of text (or dates) their
    /// categories, a blank top-left cell making both labels; series run
    /// down the columns where there are more rows than columns. A single
    /// cell stands for the block of data around it. `None` when there is
    /// nothing to draw.
    pub fn chart_from_range(
        &self,
        sheet: SheetId,
        range: CellRange,
        choice: impl Into<ChartChoice>,
    ) -> Option<Chart> {
        let range = if range.is_single() {
            self.current_region(sheet, range.start)
        } else {
            range
        };
        self.chart_from_areas(sheet, &[range], choice)
    }

    /// [`Book::chart_from_range`] for the areas of a selection, which
    /// Excel charts as the block they make once the rows and columns
    /// between them are closed up (`A1:A5,C1:C5` gives column C drawn
    /// over the labels in A), whatever order they were selected in.
    /// `None` also when the areas make no such block, or when a series
    /// would read cells that are apart: Excel then writes a reference of
    /// several areas into the series, which zcel's charts do not read.
    pub fn chart_from_areas(
        &self,
        sheet: SheetId,
        areas: &[CellRange],
        choice: impl Into<ChartChoice>,
    ) -> Option<Chart> {
        self.chart_reading(sheet, areas, choice, Reading::default())
    }

    /// [`Book::chart_from_areas`], told more of how the cells are read.
    pub(super) fn chart_reading(
        &self,
        sheet: SheetId,
        areas: &[CellRange],
        choice: impl Into<ChartChoice>,
        reading: Reading,
    ) -> Option<Chart> {
        let choice = choice.into();
        // A combination starts as columns, which its series are then
        // given forms from.
        let form = match choice {
            ChartChoice::Form(form) => form,
            ChartChoice::Combo(_) => ChartForm::ClusteredColumn,
        };
        let kind = form.chart_type();
        // The columns of words before the last one are the outer levels
        // of a treemap or a sunburst; the other kinds of 2016 take them
        // too.
        let mut outer = None;
        let inner: Vec<CellRange>;
        let mut areas = areas;
        if let &[area] = areas
            && form.is_extended()
        {
            let levels = self.leading_words(sheet, area);
            if levels > 1 {
                outer = Some(area.start.col);
                let start = CellRef::new(area.start.row, area.start.col + levels - 1);
                inner = vec![CellRange::new(start, area.end)];
                areas = &inner;
            }
        }
        // A whole row or column stops where the sheet's cells do.
        let used = self.used_range(sheet)?;
        let areas: Vec<CellRange> = areas
            .iter()
            .map(|range| {
                CellRange::new(
                    range.start,
                    CellRef::new(
                        range.end.row.min(used.end.row).max(range.start.row),
                        range.end.col.min(used.end.col).max(range.start.col),
                    ),
                )
            })
            .collect();
        // The spans of rows and of columns the areas cover: every pairing
        // of one with another has to be an area, each once.
        let spans = |of: &dyn Fn(&CellRange) -> (u32, u32)| {
            let mut spans: Vec<(u32, u32)> = areas.iter().map(of).collect();
            spans.sort_unstable();
            spans.dedup();
            let apart = spans.windows(2).all(|w| w[0].1 < w[1].0);
            apart.then_some(spans)
        };
        let row_spans = spans(&|a| (a.start.row, a.end.row))?;
        let col_spans = spans(&|a| (a.start.col, a.end.col))?;
        let mut distinct = areas.clone();
        distinct.sort_unstable_by_key(|a| (a.start.row, a.start.col, a.end.row, a.end.col));
        distinct.dedup();
        if distinct.len() != areas.len() || row_spans.len() * col_spans.len() != areas.len() {
            return None;
        }
        // The block's rows and columns, as the sheet numbers them.
        let lines_of = |spans: &[(u32, u32)]| -> Vec<u32> {
            spans.iter().flat_map(|&(from, to)| from..=to).collect()
        };
        let (row_lines, col_lines) = (lines_of(&row_spans), lines_of(&col_spans));
        let (top, left) = (*row_lines.first()?, *col_lines.first()?);
        let (rows, cols) = (row_lines.len(), col_lines.len());
        let value =
            |row: usize, col: usize| self.get(sheet, CellRef::new(row_lines[row], col_lines[col]));
        let blank = |row: usize, col: usize| match value(row, col) {
            None => true,
            Some(CellValue::Text(t)) => t.is_empty(),
            _ => false,
        };
        // A label is text, or nothing; a date counts as one down the
        // first column.
        let label = |row: usize, col: usize, dates: bool| match value(row, col) {
            None | Some(CellValue::Text(_)) => true,
            Some(CellValue::Number(_)) => {
                dates
                    && self
                        .format_at(sheet, CellRef::new(row_lines[row], col_lines[col]))
                        .is_some_and(crate::NumberFormat::is_date)
            }
            _ => false,
        };
        let corner_blank = rows > 1 && cols > 1 && blank(0, 0);
        let header_row = corner_blank
            || (rows > 1
                && (usize::from(cols > 1)..cols).all(|c| label(0, c, false))
                && (0..cols).any(|c| !blank(0, c)));
        let first = usize::from(header_row);
        let label_col = corner_blank
            || (cols > 1
                && first < rows
                && (reading.labels
                    || ((first..rows).all(|r| label(r, 0, true))
                        && (first..rows).any(|r| !blank(r, 0)))));
        let first_col = usize::from(label_col);
        if first >= rows || first_col >= cols {
            return None;
        }
        let numbers = (first..rows)
            .any(|r| (first_col..cols).any(|c| matches!(value(r, c), Some(CellValue::Number(_)))));
        if !numbers {
            return None;
        }
        let (data_rows, data_cols) = (&row_lines[first..], &col_lines[first_col..]);
        // As many of both run along the rows too, but for a value alone
        // under its heading, and for bubbles whose x values are a column.
        let ties = label_col || (kind != ChartType::Bubble && data_cols.len() > 1);
        let by_rows = reading.by_rows.unwrap_or(
            data_cols.len() > data_rows.len() || (data_cols.len() == data_rows.len() && ties),
        );
        let at = |r: CellRange| {
            format!(
                "{}!{}",
                quote_sheet_name(self.sheet_name(sheet)),
                absolute_range(r)
            )
        };
        // Lines across the data: columns, or rows when series run along
        // them. What a series reads along its line has to be one run of
        // cells.
        let (lines, along) = if by_rows {
            (data_rows, data_cols)
        } else {
            (data_cols, data_rows)
        };
        let (from, to) = (*along.first()?, *along.last()?);
        if (to - from) as usize + 1 != along.len() {
            return None;
        }
        let line_range = |line: u32| {
            if by_rows {
                CellRange::new(CellRef::new(line, from), CellRef::new(line, to))
            } else {
                CellRange::new(CellRef::new(from, line), CellRef::new(to, line))
            }
        };
        let name_cell = |line: u32| {
            let has = if by_rows { label_col } else { header_row };
            has.then(|| {
                if by_rows {
                    CellRef::new(line, left)
                } else {
                    CellRef::new(top, line)
                }
            })
        };
        let mut categories = {
            let has = if by_rows { header_row } else { label_col };
            has.then(|| line_range(if by_rows { top } else { left }))
        };
        let mut lines = lines;
        // A scatter or bubble chart takes its x values from the first line
        // of numbers when there are no labels and more than one line.
        let xy = form.plot_kind().has_x_values();
        if xy && categories.is_none() && lines.len() > 1 {
            categories = Some(line_range(lines[0]));
            lines = &lines[1..];
        }
        // Bubbles take the lines in pairs, values and then their sizes; a
        // last one alone has bubbles all alike.
        let each = if kind == ChartType::Bubble { 2 } else { 1 };
        let series: Vec<Series> = lines
            .chunks(each)
            .enumerate()
            .map(|(i, pair)| {
                let line = pair[0];
                let mut series = Series {
                    index: i as u32,
                    name: name_cell(line).map(|c| Source::reading(at(CellRange::single(c)))),
                    categories: categories.map(|r| Source::reading(at(r))),
                    values: Some(Source::reading(at(line_range(line)))),
                    sizes: pair.get(1).map(|l| Source::reading(at(line_range(*l)))),
                    ..Series::default()
                };
                form.dress(&mut series);
                series
            })
            .collect();
        if form.refusal(series.len()).is_some() {
            return None;
        }
        let several = series.len() > 1;
        let gridlines = AxisOptions {
            gridlines: true,
            ..AxisOptions::default()
        };
        let mut chart = Chart {
            plots: form.plots(series),
            view: form.view(),
            // Excel 2013 on: a legend below when there is more than one
            // thing to tell apart, above on a radar chart.
            legend: (several || kind == ChartType::Pie).then_some(if kind == ChartType::Radar {
                LegendPos::Top
            } else {
                LegendPos::Bottom
            }),
            // A scatter chart's x axis has gridlines too, as Excel's style
            // for it gives them, and a stock chart's prices beside its
            // volume.
            secondary_value_axis: AxisOptions {
                gridlines: form.has_volume(),
                ..AxisOptions::facing()
            },
            category_axis: if xy {
                gridlines.clone()
            } else {
                AxisOptions::default()
            },
            value_axis: gridlines,
            accents: self.chart_accents(),
            grounds: self.chart_grounds(),
            ..Chart::default()
        };
        if let ChartChoice::Combo(_) = choice {
            // It takes two to combine.
            if !several {
                return None;
            }
            chart.set_choice(choice);
        }
        if form.is_extended() {
            chart.legend = None;
            chart.settle_extended(form);
        }
        // Excel's new area, surface and stacked line charts take blank cells
        // as zero, its others leave gaps.
        if chart.plots.iter().all(|p| match p.kind {
            PlotKind::Area { .. } | PlotKind::Surface { .. } => true,
            PlotKind::Line { grouping, .. } => grouping != Grouping::Standard,
            _ => false,
        }) {
            chart.blanks = Blanks::Zero;
        }
        // The name of the only series is the title by itself.
        chart.title_itself();
        if let Some(from) = outer
            && let Some(cats) = chart.plots[0].series.first_mut()
            && let Some(cats) = cats.categories.as_mut()
            && let Some([(of, range)]) = cats
                .formula
                .as_deref()
                .and_then(|f| self.chart_ranges(sheet, f))
                .as_deref()
        {
            let start = CellRef::new(range.start.row, from);
            let whole = CellRange::new(start, range.end);
            cats.formula = Some(format!(
                "{}!{}",
                quote_sheet_name(self.sheet_name(*of)),
                absolute_range(whole)
            ));
        }
        // The style Excel's new chart of the kind has.
        chart.style = chart.first_style();
        Some(chart)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{Datum, SeriesExtras};

    const S: SheetId = SheetId(0);

    fn book(cells: &[(&str, &str)]) -> Book {
        let mut book = Book::new();
        for (at, text) in cells {
            book.set_input(S, at.parse().unwrap(), text).unwrap();
        }
        book
    }

    fn range(text: &str) -> CellRange {
        let (a, b) = text.split_once(':').unwrap();
        CellRange::new(a.parse().unwrap(), b.parse().unwrap())
    }

    /// Each series as (name, categories, values) formulas.
    fn series(chart: &Chart) -> Vec<(Option<String>, Option<String>, String)> {
        chart
            .all_series()
            .map(|s| {
                let f = |s: &Option<Source>| s.as_ref().and_then(|s| s.formula.clone());
                (f(&s.name), f(&s.categories), f(&s.values).unwrap())
            })
            .collect()
    }

    fn s(
        name: Option<&str>,
        cats: Option<&str>,
        values: &str,
    ) -> (Option<String>, Option<String>, String) {
        (
            name.map(Into::into),
            cats.map(Into::into),
            values.to_owned(),
        )
    }

    #[test]
    fn headers_name_series_and_the_first_column_holds_categories() {
        let book = book(&[
            ("A1", "Month"),
            ("B1", "North"),
            ("C1", "South"),
            ("A2", "Jan"),
            ("B2", "1"),
            ("C2", "2"),
            ("A3", "Feb"),
            ("B3", "3"),
            ("C3", "4"),
            ("A4", "Mar"),
            ("B4", "5"),
            ("C4", "6"),
        ]);
        let chart = book
            .chart_from_range(S, range("A1:C4"), ChartType::Column)
            .unwrap();
        assert_eq!(
            series(&chart),
            [
                s(
                    Some("Sheet1!$B$1"),
                    Some("Sheet1!$A$2:$A$4"),
                    "Sheet1!$B$2:$B$4"
                ),
                s(
                    Some("Sheet1!$C$1"),
                    Some("Sheet1!$A$2:$A$4"),
                    "Sheet1!$C$2:$C$4"
                ),
            ]
        );
        assert_eq!(chart.legend, Some(LegendPos::Bottom));
        assert_eq!(chart.chart_type(), Some(ChartType::Column));
        assert!(chart.value_axis.gridlines);
        // One cell stands for the block around it.
        assert_eq!(
            book.chart_from_range(S, range("B3:B3"), ChartType::Column),
            Some(chart)
        );
        // Just numbers: no names, no categories, one series.
        let numbers = book
            .chart_from_range(S, range("B2:B4"), ChartType::Line)
            .unwrap();
        assert_eq!(series(&numbers), [s(None, None, "Sheet1!$B$2:$B$4")]);
        assert_eq!(numbers.legend, None, "nothing to tell apart");
        assert!(
            book.chart_from_range(S, range("A1:A4"), ChartType::Line)
                .is_none(),
            "no numbers"
        );
    }

    #[test]
    fn several_areas_chart_as_the_block_they_close_up_into() {
        // The series Excel made (`Shapes.AddChart2` with the areas
        // selected) of months in A2:A5 under a blank corner, three
        // headed columns of numbers beside them.
        let mut cells: Vec<(String, String)> = vec![
            ("B1".into(), "East".into()),
            ("C1".into(), "West".into()),
            ("D1".into(), "North".into()),
        ];
        for (i, month) in ["Jan", "Feb", "Mar", "Apr"].iter().enumerate() {
            let row = i + 2;
            cells.push((format!("A{row}"), (*month).into()));
            for (j, col) in ["B", "C", "D"].iter().enumerate() {
                cells.push((format!("{col}{row}"), (row * 10 + j + 2).to_string()));
            }
        }
        let cells: Vec<(&str, &str)> = cells
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        let book = book(&cells);
        let of = |areas: &str| {
            let areas: Vec<CellRange> = areas.split(',').map(range).collect();
            book.chart_from_areas(S, &areas, ChartType::Column)
                .map(|chart| series(&chart))
        };
        let cats = Some("Sheet1!$A$2:$A$5");
        let west = s(Some("Sheet1!$C$1"), cats, "Sheet1!$C$2:$C$5");
        assert_eq!(of("A1:A5,C1:C5"), Some(vec![west.clone()]));
        assert_eq!(of("C1:C5,A1:A5"), Some(vec![west.clone()]), "in any order");
        assert_eq!(
            of("A1:D1,A3:D3"),
            Some(vec![s(
                Some("Sheet1!$A$3"),
                Some("Sheet1!$B$1:$D$1"),
                "Sheet1!$B$3:$D$3"
            )])
        );
        assert_eq!(
            of("B1:B5,D1:D5"),
            Some(vec![
                s(Some("Sheet1!$B$1"), None, "Sheet1!$B$2:$B$5"),
                s(Some("Sheet1!$D$1"), None, "Sheet1!$D$2:$D$5"),
            ])
        );
        assert_eq!(
            of("A1:A5,C1:D5"),
            Some(vec![
                west.clone(),
                s(Some("Sheet1!$D$1"), cats, "Sheet1!$D$2:$D$5"),
            ])
        );
        assert_eq!(
            of("B2:B5,D2:D5"),
            Some(vec![
                s(None, None, "Sheet1!$B$2:$B$5"),
                s(None, None, "Sheet1!$D$2:$D$5"),
            ])
        );
        assert_eq!(
            of("A1:A5,D1:D5,B1:B5"),
            Some(vec![
                s(Some("Sheet1!$B$1"), cats, "Sheet1!$B$2:$B$5"),
                s(Some("Sheet1!$D$1"), cats, "Sheet1!$D$2:$D$5"),
            ])
        );
        assert_eq!(
            of("A2:A5,C2:C5"),
            Some(vec![s(None, cats, "Sheet1!$C$2:$C$5")])
        );
        // Excel reads cells that are apart into one series here, and
        // charts areas that make no block in ways of its own; zcel
        // makes no chart of either.
        assert_eq!(of("A1:A3,C1:C3,A5:A5,C5:C5"), None);
        assert_eq!(of("A1:B2,D4:D5"), None);
        assert_eq!(of("A1:A5,C2:C5"), None);
        assert_eq!(of("B2:B5,B2:B5"), None);
    }

    #[test]
    fn wide_data_runs_its_series_along_rows() {
        let book = book(&[
            ("B1", "Q1"),
            ("C1", "Q2"),
            ("D1", "Q3"),
            ("A2", "Sales"),
            ("B2", "1"),
            ("C2", "2"),
            ("D2", "3"),
            ("A3", "Costs"),
            ("B3", "4"),
            ("C3", "5"),
            ("D3", "6"),
        ]);
        let chart = book
            .chart_from_range(S, range("A1:D3"), ChartType::Bar)
            .unwrap();
        assert_eq!(
            series(&chart),
            [
                s(
                    Some("Sheet1!$A$2"),
                    Some("Sheet1!$B$1:$D$1"),
                    "Sheet1!$B$2:$D$2"
                ),
                s(
                    Some("Sheet1!$A$3"),
                    Some("Sheet1!$B$1:$D$1"),
                    "Sheet1!$B$3:$D$3"
                ),
            ]
        );
        assert!(matches!(
            chart.plots[0].kind,
            PlotKind::Bar {
                horizontal: true,
                ..
            }
        ));
    }

    #[test]
    fn numbers_in_the_first_row_are_data_and_scatter_takes_x_from_the_first_column() {
        let mut book = book(&[
            ("A1", "1"),
            ("B1", "10"),
            ("C1", "11"),
            ("A2", "2"),
            ("B2", "20"),
            ("C2", "21"),
            ("A3", "3"),
            ("B3", "30"),
            ("C3", "31"),
        ]);
        let scatter = book
            .chart_from_range(S, range("A1:C3"), ChartType::Scatter)
            .unwrap();
        assert_eq!(
            series(&scatter),
            [
                s(None, Some("Sheet1!$A$1:$C$1"), "Sheet1!$A$2:$C$2"),
                s(None, Some("Sheet1!$A$1:$C$1"), "Sheet1!$A$3:$C$3"),
            ],
            "as many rows as columns run along the rows, as in Excel"
        );
        let scatter = book
            .chart_from_range(S, range("A1:B3"), ChartType::Scatter)
            .unwrap();
        assert_eq!(
            series(&scatter),
            [s(None, Some("Sheet1!$A$1:$A$3"), "Sheet1!$B$1:$B$3")]
        );
        assert!(scatter.all_series().all(|s| s.no_line));
        let columns = book
            .chart_from_range(S, range("A1:C3"), ChartType::Column)
            .unwrap();
        assert_eq!(columns.all_series().count(), 3, "the first column too");
        // Sheet names that need it are quoted.
        book.rename_sheet(S, "My data").unwrap();
        let quoted = book
            .chart_from_range(S, range("B1:B3"), ChartType::Pie)
            .unwrap();
        assert_eq!(series(&quoted), [s(None, None, "'My data'!$B$1:$B$3")]);
        assert!(quoted.plots[0].vary_colors);
        assert_eq!(quoted.legend, Some(LegendPos::Bottom));
    }

    #[test]
    fn the_kind_title_and_series_change() {
        let book = book(&[("A1", "x"), ("B1", "y"), ("A2", "a"), ("B2", "1")]);
        let mut chart = book
            .chart_from_range(S, range("A1:B2"), ChartType::Column)
            .unwrap();
        let before = chart.clone();
        chart.set_type(ChartType::Column);
        assert_eq!(chart, before, "nothing to change");
        chart.set_type(ChartType::Scatter);
        assert!(!chart.same_plots(&before));
        assert!(chart.all_series().all(|s| s.no_line));
        chart.set_type(ChartType::Line);
        assert!(chart.all_series().all(|s| !s.no_line));
        assert_eq!(chart.chart_type(), Some(ChartType::Line));

        chart.set_title("Sales & costs");
        assert_eq!(
            chart.title.as_ref().unwrap().cached,
            [Some(Datum::Text("Sales & costs".into()))]
        );
        assert_eq!(chart.title_input(), "Sales & costs");
        assert!(!chart.auto_title_deleted);
        chart.set_title("=Sheet1!$A$1");
        assert_eq!(chart.title_input(), "=Sheet1!$A$1");
        chart.set_title("  ");
        assert_eq!(chart.title, None);
        assert!(chart.auto_title_deleted);

        let line = chart.clone();
        chart
            .set_series_input(0, SeriesPart::Values, "=Sheet1!$B$2:$B$9")
            .unwrap();
        assert!(chart.same_plots(&line), "only a formula moved");
        chart
            .set_series_input(0, SeriesPart::Name, "Revenue")
            .unwrap();
        assert!(!chart.same_plots(&line), "a name written in the chart");
        chart
            .set_series_input(0, SeriesPart::Categories, "")
            .unwrap();
        assert_eq!(chart.plots[0].series[0].categories, None);
        assert_eq!(
            chart.set_series_input(0, SeriesPart::Values, ""),
            Err(ChartInputError::NotARange)
        );
        assert_eq!(
            chart.set_series_input(5, SeriesPart::Values, "=A1"),
            Err(ChartInputError::NoSeries)
        );
        assert!(book.chart_formula_reads_cells(S, "Sheet1!$B$2:$B$9"));
        assert!(!book.chart_formula_reads_cells(S, "SUM(1,2)"));
        let full = |typed: &str| book.chart_formula_in_full(S, typed);
        assert_eq!(full("B2:B9").as_deref(), Some("Sheet1!$B$2:$B$9"));
        assert_eq!(full("Sheet1!B2").as_deref(), Some("Sheet1!B2"));
        assert_eq!(
            full("(A1,B2:B9)").as_deref(),
            Some("(Sheet1!$A$1,Sheet1!$B$2:$B$9)")
        );
        assert_eq!(
            full("(Sheet1!$A$1,B2)").as_deref(),
            Some("(Sheet1!$A$1,Sheet1!$B$2)")
        );
        assert_eq!(full("SUM(1,2)"), None);
        // A series that reads a name goes on reading it.
        let mut book = book;
        book.define_name("Vals", None, "Sheet1!$B$2:$B$9").unwrap();
        let named = |typed: &str| book.chart_reference_in_full(S, typed);
        assert_eq!(named("Vals").as_deref(), Some("Sheet1!Vals"));
        assert_eq!(named("B2").as_deref(), Some("Sheet1!$B$2"));
        assert!(book.chart_formula_reads_cells(S, "Sheet1!Vals"));
    }

    /// What was typed on a sheet goes on being read when that has another
    /// name, whole columns and names as well as cells.
    #[test]
    fn what_was_typed_without_a_sheet_goes_along_with_it() {
        let mut book = Book::new();
        for (row, text) in ["1", "2", "3"].into_iter().enumerate() {
            book.set_input(S, CellRef::new(row as u32, 1), text)
                .unwrap();
        }
        book.define_name("Vals", None, "Sheet1!$B$1:$B$3").unwrap();
        book.define_name("Own", Some(S), "Sheet1!$B$1:$B$3")
            .unwrap();
        for (typed, before, after) in [
            ("b1:b3", "Sheet1!$B$1:$B$3", "'My data'!$B$1:$B$3"),
            ("B:B", "Sheet1!$B:$B", "'My data'!$B:$B"),
            ("1:2", "Sheet1!$1:$2", "'My data'!$1:$2"),
            ("Vals", "Sheet1!Vals", "'My data'!Vals"),
            ("Own", "Sheet1!Own", "'My data'!Own"),
        ] {
            let mut book = book.clone();
            let full = book.chart_reference_in_full(S, typed);
            assert_eq!(full.as_deref(), Some(before));
            let range = CellRange::new(CellRef::new(0, 1), CellRef::new(2, 1));
            let mut chart = book.chart_from_range(S, range, ChartType::Line).unwrap();
            let formula = format!("={before}");
            chart
                .set_series_input(0, SeriesPart::Values, &formula)
                .unwrap();
            let anchor = crate::Anchor::OneCell {
                from: crate::Marker::new(3, 0, 1, 0),
                size: (3_000_000, 2_000_000),
            };
            let kind = crate::DrawingKind::Chart(std::sync::Arc::new(chart));
            book.add_drawing(S, anchor, kind, None).unwrap();
            book.rename_sheet(S, "My data").unwrap();
            let crate::DrawingKind::Chart(chart) = &book.drawings(S).next().unwrap().kind else {
                panic!("no chart");
            };
            let read = chart.plots[0].series[0].values.as_ref().unwrap();
            assert_eq!(read.formula.as_deref(), Some(after));
            assert!(book.chart_formula_reads_cells(S, after), "{after}");
        }
    }

    /// A column chart with a line on a secondary axis, the first series
    /// labelled, with a trendline and error bars both ways.
    fn combination() -> Chart {
        let extras = SeriesExtras {
            labels: true,
            trendlines: 1,
            error_bars: 1,
            x_error_bars: 1,
        };
        Chart {
            plots: vec![
                Plot {
                    kind: ChartType::Column.plot_kind(),
                    series: vec![
                        Series {
                            extras,
                            ..Series::default()
                        },
                        Series {
                            index: 2,
                            ..Series::default()
                        },
                    ],
                    vary_colors: false,
                    secondary: false,
                    lines: Default::default(),
                },
                Plot {
                    kind: ChartType::Line.plot_kind(),
                    series: vec![Series {
                        index: 1,
                        ..Series::default()
                    }],
                    vary_colors: false,
                    secondary: true,
                    lines: Default::default(),
                },
            ],
            other_formulas: vec![(4, "Sheet1!$D$1".into())],
            ..Chart::default()
        }
    }

    #[test]
    fn a_combination_becomes_one_plot_per_axis() {
        let mut chart = combination();
        chart.set_type(ChartType::Line);
        let kinds: Vec<_> = chart
            .plots
            .iter()
            .map(|p| (p.kind.clone(), p.secondary))
            .collect();
        let line = ChartType::Line.plot_kind();
        assert_eq!(kinds, [(line.clone(), false), (line, true)]);
        let indexes: Vec<u32> = chart.all_series().map(|s| s.index).collect();
        assert_eq!(indexes, [0, 2, 1]);
        let first = chart.plots[0].series[0].extras;
        assert!(first.labels);
        assert_eq!(
            (first.trendlines, first.error_bars, first.x_error_bars),
            (1, 1, 0)
        );
        // The horizontal error bars went with the formulas they may have.
        assert!(chart.other_formulas.is_empty());
        assert_eq!(chart.legend, None);
        // Again, nothing changes.
        let again = chart.clone();
        chart.set_type(ChartType::Line);
        assert_eq!(chart, again);
        // A kind that loses nothing keeps the formulas outside the series.
        let mut scatter = combination();
        scatter.plots[0].series.truncate(1);
        scatter.set_type(ChartType::Scatter);
        assert_eq!(scatter.other_formulas.len(), 1);
        assert_eq!(scatter.plots[0].series[0].extras.x_error_bars, 1);
    }

    #[test]
    fn a_pie_takes_everything_into_one_plot_after_a_warning() {
        let mut chart = combination();
        assert_eq!(
            chart.type_warning(ChartType::Pie).as_deref(),
            Some(
                "A pie chart cannot have trendlines, error bars or a secondary axis: they are removed on OK."
            )
        );
        assert_eq!(
            chart.type_warning(ChartType::Bar).as_deref(),
            Some("A bar chart cannot have horizontal error bars: they are removed on OK.")
        );
        assert_eq!(chart.type_warning(ChartType::Scatter), None);
        chart.set_type(ChartType::Pie);
        assert_eq!(chart.plots.len(), 1);
        assert!(!chart.plots[0].secondary);
        assert_eq!(chart.plots[0].series.len(), 3);
        let first = chart.plots[0].series[0].extras;
        assert_eq!(
            first,
            SeriesExtras {
                labels: true,
                ..SeriesExtras::default()
            }
        );
        assert!(chart.other_formulas.is_empty());
        assert_eq!(chart.legend, Some(LegendPos::Right));
        assert_eq!(chart.type_warning(ChartType::Column), None);
    }

    fn two_series() -> (Book, Chart) {
        let book = book(&[
            ("A1", "Month"),
            ("B1", "North"),
            ("C1", "South"),
            ("A2", "Jan"),
            ("B2", "1"),
            ("C2", "2"),
            ("A3", "Feb"),
            ("B3", "3"),
            ("C3", "4"),
        ]);
        let chart = book
            .chart_from_range(S, range("A1:C3"), ChartType::Line)
            .unwrap();
        // Two rows and two columns make series of the rows.
        let chart = book.chart_switched(S, &chart).unwrap();
        (book, chart)
    }

    #[test]
    fn series_are_added_and_removed_as_in_excel() {
        let (_, mut chart) = two_series();
        chart.plots[0].series[1].line_width = Some(2.25);
        let before = chart.clone();
        // Excel's NewSeries: the lowest index free, the look of the one before,
        // and here the chart's categories too.
        let n = chart.add_series();
        assert_eq!(n, 2);
        let added = &chart.plots[0].series[2];
        assert_eq!(added.index, 2);
        assert_eq!(added.line_width, Some(2.25));
        assert_eq!(added.markers, Some(false));
        assert_eq!(added.values, None);
        assert_eq!(
            added.categories.as_ref().unwrap().formula.as_deref(),
            Some("Sheet1!$A$2:$A$3")
        );
        assert!(!chart.same_plots(&before));
        chart
            .set_series_input(2, SeriesPart::Values, "=Sheet1!$C$2:$C$3")
            .unwrap();
        // Deleting the first keeps the others' indexes, so their colours.
        assert!(chart.remove_series(0));
        let indexes: Vec<u32> = chart.all_series().map(|s| s.index).collect();
        assert_eq!(indexes, [1, 2]);
        assert!(!chart.remove_series(5));
        // The next one added takes the lowest index free, as in Excel.
        assert_eq!(chart.add_series(), 2);
        assert_eq!(chart.plots[0].series[2].index, 0);

        // A plot left empty goes, unless it is the only one.
        let mut combo = combination();
        assert!(combo.remove_series(2));
        assert_eq!(combo.plots.len(), 1);
        assert!(combo.remove_series(0) && combo.remove_series(0));
        assert_eq!(combo.plots.len(), 1);
        assert_eq!(combo.add_series(), 0);
        assert_eq!(combo.plots[0].series[0].index, 0);
    }

    #[test]
    fn colours_widths_and_markers_go_where_the_kind_draws_them() {
        let (_, mut chart) = two_series();
        let accents = chart.accents;
        let accent = |i: usize| accents[i];
        assert_eq!(chart.series_color(1), Some(accent(1)));
        assert!(!chart.series_has_color(1));
        let before = chart.clone();
        // A line's colour is its line's.
        assert!(chart.set_series_color(1, Some(0xFF0000)));
        assert_eq!(chart.plots[0].series[1].line, Some(0xFF0000));
        assert_eq!(chart.plots[0].series[1].fill, None);
        assert_eq!(chart.series_color(1), Some(0xFF0000));
        assert!(chart.series_has_color(1));
        assert!(!chart.same_plots(&before));
        assert!(chart.set_series_line_width(1, Some(4.)));
        assert!(!chart.series_markers(1));
        assert!(chart.set_series_markers(1, true));
        assert!(chart.series_markers(1));
        chart.set_series_color(1, None);
        assert_eq!(chart.series_color(1), Some(accent(1)));

        // A column's is its fill, and it has no line width or markers.
        chart.set_type(ChartType::Column);
        assert!(chart.set_series_color(0, Some(0x00FF00)));
        assert_eq!(chart.plots[0].series[0].fill, Some(0x00FF00));
        assert!(!chart.set_series_line_width(0, Some(1.)));
        assert!(!chart.set_series_markers(0, true));
        // Scatter points with no line take the fill.
        chart.set_type(ChartType::Scatter);
        chart.set_series_color(0, Some(0x0000FF));
        assert_eq!(chart.plots[0].series[0].fill, Some(0x0000FF));
        assert_eq!(chart.series_color(0), Some(0x0000FF));

        // An accent written out on a series is no colour of its own.
        let mut excel = before.clone();
        excel.plots[0].series[0].line = Some(accent(0));
        assert!(excel.same_plots(&before));
    }

    #[test]
    fn axes_take_titles_bounds_units_and_formats() {
        let (_, mut chart) = two_series();
        assert!(chart.has_axes());
        let before = chart.clone();
        let (v, c) = (AxisPart::Value, AxisPart::Category);
        chart
            .set_axis_input(v, AxisField::Title, " Amount ")
            .unwrap();
        chart.set_axis_input(v, AxisField::Min, "-10").unwrap();
        chart.set_axis_input(v, AxisField::Max, "50").unwrap();
        chart.set_axis_input(v, AxisField::MajorUnit, "10").unwrap();
        chart.set_axis_input(v, AxisField::Format, "0.0").unwrap();
        chart.set_axis_input(c, AxisField::Title, "Month").unwrap();
        let axis = &chart.value_axis;
        assert_eq!(
            axis.title.as_ref().map(|t| t.input()).as_deref(),
            Some("Amount")
        );
        assert_eq!(
            (axis.min, axis.max, axis.major_unit),
            (Some(-10.), Some(50.), Some(10.))
        );
        assert_eq!(axis.format.as_deref(), Some("0.0"));
        assert_eq!(chart.axis_input(v, AxisField::Min), "-10");
        assert_eq!(chart.axis_input(c, AxisField::Title), "Month");
        assert!(!chart.same_plots(&before));
        assert_eq!(
            chart.set_axis_input(v, AxisField::Min, "ten"),
            Err(ChartInputError::NotANumber)
        );
        assert_eq!(
            chart.set_axis_input(v, AxisField::MajorUnit, "0"),
            Err(ChartInputError::NotPositive)
        );
        assert_eq!(
            chart.set_axis_input(v, AxisField::Min, "50"),
            Err(ChartInputError::MinNotBelowMax)
        );
        // Empty is automatic again.
        for field in [AxisField::Min, AxisField::Max, AxisField::Format] {
            chart.set_axis_input(v, field, "").unwrap();
        }
        assert_eq!(
            (chart.value_axis.min, chart.value_axis.format.clone()),
            (None, None)
        );
        chart.set_type(ChartType::Pie);
        assert!(!chart.has_axes());
    }

    /// Three column series, the first two with the colours Excel writes
    /// out (their accents), the third a colour of its own.
    fn three_columns() -> Chart {
        let series = |index: u32, fill: u32| Series {
            index,
            fill: Some(fill),
            values: Some(Source::reading(format!(
                "Sheet1!$B${}:$D${}",
                index + 1,
                index + 1
            ))),
            ..Series::default()
        };
        Chart {
            plots: vec![Plot {
                kind: ChartType::Column.plot_kind(),
                series: vec![
                    series(0, crate::chart::OFFICE_ACCENTS[0]),
                    series(1, crate::chart::OFFICE_ACCENTS[1]),
                    series(2, 0xFF0000),
                ],
                vary_colors: false,
                secondary: false,
                lines: Default::default(),
            }],
            ..Chart::default()
        }
    }

    #[test]
    fn a_new_palette_recolours_the_series_without_colours_of_their_own() {
        let mut chart = three_columns();
        chart.set_palette(14);
        assert_eq!(chart.palette, 14);
        let accent = crate::chart::OFFICE_ACCENTS[0];
        let shades: Vec<u32> = (0..3).map(|n| chart.series_color(n).unwrap()).collect();
        assert_eq!(
            shades,
            [
                palette::changed(accent, None, None, Some(65_000), None),
                accent,
                0xFF0000
            ]
        );
        assert!(!chart.series_has_color(0) && chart.series_has_color(2));
        // Colorful Palette 2: the accents 1, 3 and 5 by index.
        chart.set_palette(11);
        assert_eq!(chart.series_color(1), Some(crate::chart::OFFICE_ACCENTS[2]));
        assert_eq!(chart.series_color(2), Some(0xFF0000));
        // Not a palette of Excel's: nothing changes.
        chart.set_palette(9);
        assert_eq!(chart.palette, 11);
    }

    #[test]
    fn a_monochromatic_palette_reshades_the_others_for_a_new_series_but_not_for_one_gone() {
        let mut chart = three_columns();
        chart.set_palette(14);
        let shade = |chart: &Chart, n: usize| {
            let index = chart.all_series().nth(n).unwrap().index;
            let t = chart.automatic_tone(index);
            (t.shade, t.tint)
        };
        assert_eq!(shade(&chart, 0), (Some(65_000), None));
        // Four now: Excel writes them all again, the red one kept.
        let n = chart.add_series();
        assert_eq!(n, 3);
        assert_eq!(shade(&chart, 0), (Some(58_000), None));
        assert_eq!(shade(&chart, 3), (None, Some(58_000)));
        assert_eq!(chart.series_color(2), Some(0xFF0000));
        let before: Vec<u32> = (0..4).map(|n| chart.series_color(n).unwrap()).collect();
        // One deleted, the others keep their shades, as in Excel.
        assert!(chart.remove_series(1));
        let after: Vec<u32> = (0..3).map(|n| chart.series_color(n).unwrap()).collect();
        assert_eq!(after, [before[0], before[2], before[3]]);
    }

    /// A file can number its series and points as it likes.
    #[test]
    fn a_point_and_a_series_numbered_past_every_other_are_only_that() {
        let mut chart = three_columns();
        chart.plots[0].series.truncate(1);
        chart.plots[0].vary_colors = true;
        for palette in [2, 14] {
            chart.palette = palette;
            let series = &mut chart.plots[0].series[0];
            series.index = u32::MAX;
            series.name = None;
            series.point_fills = vec![(0, 0x123456), (u32::MAX, 0x654321)];
            assert!(chart.same_plots(&chart.clone()));
            chart.forget_automatic_colors();
            assert_eq!(chart.plots[0].series[0].point_fills.len(), 2);
            chart.automatic_point_tone(u32::MAX, u32::MAX);
            chart.automatic_point_tone(u32::MAX, 3);
        }
        let book = crate::Book::new();
        let data = book.chart_data(book.first_sheet(), &chart);
        assert_eq!(data.plots[0][0].name, "Series4294967296");
    }

    #[test]
    fn bars_and_slices_take_colours_of_their_own_and_give_them_back() {
        let mut chart = three_columns();
        assert!(chart.series_has_point_colors(0));
        assert!(chart.set_point_color(0, 1, Some(0x00B050)));
        assert_eq!(chart.point_color(0, 1, 3), Some(0x00B050));
        assert!(chart.point_has_color(0, 1, 3));
        // The others take the series' colour.
        assert_eq!(chart.point_color(0, 0, 3), chart.series_color(0));
        assert!(!chart.same_plots(&three_columns()));
        assert!(chart.set_point_color(0, 1, None));
        assert!(chart.same_plots(&three_columns()));

        // A pie's slices vary through the palette; Excel writes them all
        // out, which is no colour of their own.
        chart.set_type(ChartType::Pie);
        let accents = crate::chart::OFFICE_ACCENTS;
        chart.plots[0].series[0].point_fills = vec![(0, accents[0]), (1, accents[1])];
        assert!(!chart.point_has_color(0, 1, 2));
        chart.set_point_color(0, 1, Some(0x00B050));
        chart.set_palette(11);
        // The slice coloured keeps it; the other takes the palette's.
        assert_eq!(chart.point_color(0, 1, 2), Some(0x00B050));
        assert_eq!(chart.point_color(0, 0, 2), Some(accents[0]));
        assert_eq!(chart.plots[0].series[0].point_fills, [(1, 0x00B050)]);
        // Lines have none.
        chart.set_type(ChartType::Line);
        assert!(!chart.set_point_color(0, 0, Some(1)));
    }

    #[test]
    fn axis_titles_read_from_cells_show_the_cells_and_stay_references() {
        let book = book(&[
            ("A1", "Month"),
            ("B1", "North"),
            ("A2", "Jan"),
            ("B2", "1"),
            ("D1", "Units"),
        ]);
        let mut chart = book
            .chart_from_range(S, range("A1:B2"), ChartType::Column)
            .unwrap();
        let v = AxisPart::Value;
        chart.value_axis.title = Some(Source {
            slot: Some(4),
            cached: vec![Some(Datum::Text("Old".into()))],
            ..Source::reading("Sheet1!$D$1")
        });
        assert_eq!(chart.axis_input(v, AxisField::Title), "=Sheet1!$D$1");
        // Drawn with what the cell holds now.
        assert_eq!(
            book.chart_data(S, &chart).axis_titles[1].as_deref(),
            Some("Units")
        );
        // Another cell typed keeps its place in the file; text replaces it.
        chart
            .set_axis_input(v, AxisField::Title, "=Sheet1!$A$1")
            .unwrap();
        let title = chart.value_axis.title.clone().unwrap();
        assert_eq!(
            (title.formula.as_deref(), title.slot),
            (Some("Sheet1!$A$1"), Some(4))
        );
        assert!(chart.formulas().contains(&(4, "Sheet1!$A$1")));
        // It caches #REF! when its cells are lost.
        let moved = chart
            .with_formulas(&|f| f.replace("Sheet1!$A$1", "#REF!"))
            .unwrap();
        let lost = moved.value_axis.title.unwrap();
        assert_eq!(lost.cached, [Some(Datum::Text("#REF!".into()))]);
        chart.set_axis_input(v, AxisField::Title, "Amount").unwrap();
        assert_eq!(chart.axis_input(v, AxisField::Title), "Amount");
        assert!(chart.value_axis.title.as_ref().unwrap().formula.is_none());
    }

    #[test]
    fn the_secondary_value_axis_is_edited_as_the_primary_one() {
        let mut chart = combination();
        assert!(chart.has_secondary_axis());
        let s = AxisPart::SecondaryValue;
        chart.set_axis_input(s, AxisField::Max, "40").unwrap();
        chart.set_axis_input(s, AxisField::Format, "0.0").unwrap();
        chart.set_axis_input(s, AxisField::Title, "West").unwrap();
        assert_eq!(chart.secondary_value_axis.max, Some(40.));
        assert_eq!(chart.axis_input(s, AxisField::Format), "0.0");
        assert_eq!(chart.axis_input(s, AxisField::Title), "West");
        assert_eq!(
            chart.set_axis_input(s, AxisField::Min, "50"),
            Err(ChartInputError::MinNotBelowMax)
        );
        assert!(!chart.same_plots(&combination()));
        chart.set_type(ChartType::Pie);
        assert!(!chart.has_secondary_axis());
    }

    /// A sheet of `rows` from A1, and the range they fill.
    fn sheet(rows: &[&str]) -> (Book, CellRange) {
        let mut book = Book::new();
        let mut end = CellRef::new(0, 0);
        for (r, row) in rows.iter().enumerate() {
            for (c, text) in row.split(' ').enumerate() {
                let at = CellRef::new(r as u32, c as u32);
                book.set_input(S, at, text).unwrap();
                end = CellRef::new(end.row.max(at.row), end.col.max(at.col));
            }
        }
        (book, CellRange::new(CellRef::new(0, 0), end))
    }

    const PRICES: [&str; 7] = [
        "Day Volume Open High Low Close",
        "Mon 100 20 30 12 24",
        "Tue 140 24 35 18 22",
        "Wed 90 22 40 20 38",
        "Thu 95 38 41 30 33",
        "Fri 120 33 36 28 30",
        "Sat 80 30 39 29 35",
    ];

    /// As Excel 365 makes them (`AddChart2` over the same cells).
    #[test]
    fn bubbles_take_x_values_then_pairs_of_values_and_sizes() {
        let sizes = |chart: &Chart| -> Vec<Option<String>> {
            chart
                .all_series()
                .map(|s| s.sizes.as_ref().and_then(|s| s.formula.clone()))
                .collect()
        };
        let (book, all) = sheet(&["W H S T", "1 10 5 7", "2 40 9 8", "3 25 2 9", "4 35 6 3"]);
        let chart = book
            .chart_from_range(S, all, ChartType::Bubble)
            .expect("bubbles");
        assert_eq!(chart.form(), Some(ChartForm::Bubble));
        let x = Some("Sheet1!$A$2:$A$5".to_owned());
        assert_eq!(
            series(&chart),
            [
                (
                    Some("Sheet1!$B$1".into()),
                    x.clone(),
                    "Sheet1!$B$2:$B$5".into()
                ),
                (Some("Sheet1!$D$1".into()), x, "Sheet1!$D$2:$D$5".into()),
            ]
        );
        // The last has no column of sizes left: its bubbles are alike.
        assert_eq!(sizes(&chart), [Some("Sheet1!$C$2:$C$5".into()), None]);
        assert!(chart.category_axis.gridlines);
        // As another kind the sizes go, and with them their formulas.
        let mut line = chart.clone();
        line.set_type(ChartType::Line);
        assert_eq!(sizes(&line), [None, None]);
        assert!(!line.same_plots(&chart));
    }

    #[test]
    fn a_stock_chart_takes_its_series_in_number_and_order() {
        let (book, all) = sheet(&PRICES);
        let make = |from: &str, form: ChartForm| {
            let range = CellRange::new(from.parse().unwrap(), all.end);
            book.chart_from_range(S, range, form)
        };
        // Volume as columns, the prices on the secondary axes.
        let chart = make("A1", ChartForm::VolumeOpenHighLowClose).unwrap();
        assert_eq!(chart.form(), Some(ChartForm::VolumeOpenHighLowClose));
        assert_eq!(chart.chart_type(), Some(ChartType::Stock));
        assert!(!chart.is_combo());
        assert_eq!(chart.first_style(), Some(322));
        let [volume, prices] = chart.plots.as_slice() else {
            panic!("two plots")
        };
        assert!(matches!(volume.kind, PlotKind::Bar { .. }) && !volume.secondary);
        assert_eq!((volume.series.len(), prices.series.len()), (1, 4));
        assert!(prices.secondary && prices.lines.high_low);
        assert!(prices.lines.up_down.is_some());
        assert!(prices.series.iter().all(|s| s.no_line));
        // Any other number of series is refused, and says what it wants.
        for form in [ChartForm::OpenHighLowClose, ChartForm::VolumeHighLowClose] {
            assert!(make("A1", form).is_none(), "{form:?}");
            assert!(form.refusal(5).unwrap().contains("in this order"));
        }
        // Without the volume; its columns then go for good with the kind.
        let mut close = make("D1", ChartForm::HighLowClose).unwrap();
        assert_eq!(close.form(), Some(ChartForm::HighLowClose));
        assert_eq!(close.all_series().last().unwrap().markers, Some(true));
        close.set_form(ChartForm::OpenHighLowClose);
        assert_eq!(close.form(), Some(ChartForm::HighLowClose), "three series");

        // To another kind and back: every series on the primary axes.
        let mut changed = chart.clone();
        changed.set_type(ChartType::Line);
        assert_eq!(changed.plots.len(), 1);
        assert!(!changed.plots[0].secondary);
        assert_eq!(changed.plots[0].lines, Default::default());
        assert!(changed.all_series().all(|s| !s.no_line));
        changed.set_type(ChartType::Stock);
        assert_eq!(changed.form(), chart.form());
        assert!(changed.same_plots(&chart));
    }

    #[test]
    fn radars_and_surfaces_have_a_series_for_each_line() {
        let (book, all) = sheet(&["M N S", "Jan 1 2", "Feb 3 4", "Mar 5 1"]);
        for form in [
            ChartForm::Radar,
            ChartForm::RadarMarkers,
            ChartForm::FilledRadar,
        ] {
            let chart = book.chart_from_range(S, all, form).unwrap();
            assert_eq!(chart.form(), Some(form));
            assert_eq!(chart.legend, Some(LegendPos::Top));
            assert_eq!(chart.all_series().count(), 2);
        }
        for form in [ChartForm::Contour, ChartForm::WireframeContour] {
            let chart = book.chart_from_range(S, all, form).unwrap();
            assert_eq!((chart.form(), chart.style), (Some(form), None));
            // A surface lies between two series or more.
            let one = CellRange::new(CellRef::new(0, 0), CellRef::new(3, 1));
            assert!(book.chart_from_range(S, one, form).is_none());
        }
    }

    #[test]
    fn a_kind_without_them_loses_error_bars_and_labels() {
        let (book, all) = sheet(&["M N S", "Jan 1 2", "Feb 3 4", "Mar 5 1"]);
        let mut chart = book.chart_from_range(S, all, ChartType::Column).unwrap();
        chart.plots[0].series[0].extras = SeriesExtras {
            labels: true,
            trendlines: 1,
            error_bars: 1,
            x_error_bars: 0,
        };
        assert_eq!(
            chart.lost_by_type(ChartForm::Radar),
            ["trendlines", "error bars"]
        );
        assert_eq!(
            chart.lost_by_type(ChartForm::Contour),
            ["trendlines", "error bars", "data labels"]
        );
        assert!(chart.lost_by_type(ChartForm::Bubble).is_empty());
        chart.set_type(ChartType::Radar);
        let extras = chart.plots[0].series[0].extras;
        assert_eq!((extras.trendlines, extras.error_bars), (0, 0));
        assert!(extras.labels);
    }
}
