//! Making and changing charts: a chart built from a block of cells the
//! way Excel infers its series, and the edits the chart dialog makes
//! (kind, title, legend, a series' ranges).
//!
//! An edit that only changes formulas keeps the chart's plots as they
//! are, so a save can write the new ranges into the file's chart part in
//! place. Changing the kind rebuilds the plots from the series, which a
//! save writes afresh, carrying over what the file had that zcel does not
//! draw; see `Chart::same_plots` and `Chart::set_type`.

use super::{AxisOptions, Chart, Grouping, LegendPos, Plot, PlotKind, Series, Source};
use crate::formula::quote_sheet_name;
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
}

impl ChartType {
    pub const ALL: [Self; 6] = [
        Self::Column,
        Self::Bar,
        Self::Line,
        Self::Pie,
        Self::Scatter,
        Self::Area,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Column => "Column",
            Self::Bar => "Bar",
            Self::Line => "Line",
            Self::Pie => "Pie",
            Self::Scatter => "Scatter",
            Self::Area => "Area",
        }
    }

    /// The plot a new chart of this kind has, with Excel's defaults.
    pub fn plot_kind(self) -> PlotKind {
        match self {
            Self::Column | Self::Bar => PlotKind::Bar {
                horizontal: self == Self::Bar,
                grouping: Grouping::Standard,
                gap: 2.19,
            },
            Self::Line => PlotKind::Line {
                grouping: Grouping::Standard,
                markers: false,
            },
            Self::Pie => PlotKind::Pie {
                hole: 0.,
                first_angle: 0.,
            },
            Self::Scatter => PlotKind::Scatter {
                lines: false,
                markers: true,
            },
            Self::Area => PlotKind::Area {
                grouping: Grouping::Standard,
            },
        }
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
            PlotKind::Other(_) => return None,
        })
    }
}

/// One of the three things a series reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeriesPart {
    Name,
    /// Category labels, or a scatter series' x values.
    Categories,
    Values,
}

/// What can go wrong setting a series' range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChartInputError {
    /// Values and categories must name cells.
    NotARange,
    /// There is no such series.
    NoSeries,
}

impl std::fmt::Display for ChartInputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotARange => "Type a range of cells, like =Sheet1!$B$2:$B$5",
            Self::NoSeries => "The chart has no such series",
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
    /// The kind of the chart's first plot.
    pub fn chart_type(&self) -> Option<ChartType> {
        ChartType::of(&self.plots.first()?.kind)
    }

    /// Every series of every plot, in order.
    pub fn all_series(&self) -> impl Iterator<Item = &Series> {
        self.plots.iter().flat_map(|p| &p.series)
    }

    fn nth_series_mut(&mut self, n: usize) -> Option<&mut Series> {
        self.plots.iter_mut().flat_map(|p| &mut p.series).nth(n)
    }

    /// Makes the chart a plot of `kind` holding all its series, and a
    /// second one of that kind for the series on a secondary axis. Formats
    /// the old kind implied (a scatter's missing lines, markers) go. Data
    /// labels, trendlines and error bars stay where `kind` can have them,
    /// as Excel keeps them: a pie has no trendlines, error bars or axes,
    /// and only a scatter chart has error bars along x. Unlike Excel, which
    /// moves every series onto the primary axis, a secondary axis stays.
    /// [`Chart::type_warning`] says what is lost.
    pub fn set_type(&mut self, kind: ChartType) {
        let one_each = |secondary: bool| {
            self.plots
                .iter()
                .filter(|p| p.secondary == secondary)
                .count()
                <= 1
        };
        if !self.plots.is_empty()
            && self
                .plots
                .iter()
                .all(|p| ChartType::of(&p.kind) == Some(kind))
            && one_each(false)
            && one_each(true)
        {
            return;
        }
        let pie = kind == ChartType::Pie;
        let flat: Vec<bool> = self
            .plots
            .iter()
            .flat_map(|p| p.series.iter().map(|_| p.secondary))
            .collect();
        // The formulas outside the series follow the cells still if every
        // element holding one stays, in the order it was.
        let keeps_formulas = !pie && self.lost_by_type(kind).is_empty() && flat.is_sorted();
        let (mut primary, mut secondary) = (Vec::new(), Vec::new());
        for plot in self.plots.drain(..) {
            for mut s in plot.series {
                s.no_line = kind == ChartType::Scatter;
                s.markers = (kind == ChartType::Line).then_some(false);
                s.point_fills.clear();
                if pie {
                    s.extras.trendlines = 0;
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
            kind: kind.plot_kind(),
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
    }

    /// What the chart has that a chart of `kind` cannot, and changing to
    /// it takes away.
    pub fn lost_by_type(&self, kind: ChartType) -> Vec<&'static str> {
        let extras = || self.all_series().map(|s| s.extras);
        let mut lost = Vec::new();
        if kind == ChartType::Pie {
            if extras().any(|e| e.trendlines > 0) {
                lost.push("trendlines");
            }
            if extras().any(|e| e.error_bars > 0 || e.x_error_bars > 0) {
                lost.push("error bars");
            }
            if self.plots.iter().any(|p| p.secondary) {
                lost.push("a secondary axis");
            }
        } else if kind != ChartType::Scatter && extras().any(|e| e.x_error_bars > 0) {
            lost.push("horizontal error bars");
        }
        lost
    }

    /// A warning to show before the chart becomes a chart of `kind`, if
    /// that takes something away.
    pub fn type_warning(&self, kind: ChartType) -> Option<String> {
        let lost = self.lost_by_type(kind);
        let (last, rest) = lost.split_last()?;
        let list = if rest.is_empty() {
            (*last).to_owned()
        } else {
            format!("{} or {last}", rest.join(", "))
        };
        Some(format!(
            "A {} chart cannot have {list}: they are removed on OK.",
            kind.name().to_lowercase()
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
            (SeriesPart::Name | SeriesPart::Categories, _) if input.is_empty() => None,
            // A bare reference for a range is taken as one.
            (SeriesPart::Categories | SeriesPart::Values, None) if !input.is_empty() => {
                Some(Source::reading(input))
            }
            _ => return Err(ChartInputError::NotARange),
        };
        let series = self.nth_series_mut(n).ok_or(ChartInputError::NoSeries)?;
        let slot = match part {
            SeriesPart::Name => &mut series.name,
            SeriesPart::Categories => &mut series.categories,
            SeriesPart::Values => &mut series.values,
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
    }

    /// Whether two charts have the same plots, series by series, in all
    /// but the formulas they read: what decides whether a save can patch a
    /// chart part's formulas or must write its plots afresh.
    pub fn same_plots(&self, other: &Self) -> bool {
        let shape = |s: &Series| {
            let has = |s: &Option<Source>| s.as_ref().map(|s| s.formula.is_some());
            (
                s.index,
                has(&s.name),
                has(&s.categories),
                has(&s.values),
                s.fill,
                s.line,
                s.no_line,
                s.line_width,
                s.markers,
                s.point_fills.clone(),
            )
        };
        self.plots.len() == other.plots.len()
            && self.plots.iter().zip(&other.plots).all(|(a, b)| {
                a.kind == b.kind
                    && a.vary_colors == b.vary_colors
                    && a.secondary == b.secondary
                    && a.series.len() == b.series.len()
                    && a.series.iter().zip(&b.series).all(|(x, y)| {
                        shape(x) == shape(y)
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
                || (self.category_axis == other.category_axis
                    && self.value_axis == other.value_axis))
    }
}

impl Book {
    /// Whether `formula` names cells a chart series can read.
    pub fn chart_formula_reads_cells(&self, sheet: SheetId, formula: &str) -> bool {
        self.chart_ranges(sheet, formula)
            .is_some_and(|ranges| !ranges.is_empty())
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

    /// A chart of `kind` drawing the cells of `range` on `sheet`, with its
    /// series found as Excel finds them: a first row of text holds the
    /// series' names and a first column of text (or dates) their
    /// categories, a blank top-left cell making both labels; series run
    /// down the columns unless there are more columns than rows. A single
    /// cell stands for the block of data around it. `None` when there is
    /// nothing to draw.
    pub fn chart_from_range(
        &self,
        sheet: SheetId,
        range: CellRange,
        kind: ChartType,
    ) -> Option<Chart> {
        let range = if range.is_single() {
            self.current_region(sheet, range.start)
        } else {
            range
        };
        // A whole row or column stops where the sheet's cells do.
        let used = self.used_range(sheet)?;
        let range = CellRange::new(
            range.start,
            CellRef::new(
                range.end.row.min(used.end.row).max(range.start.row),
                range.end.col.min(used.end.col).max(range.start.col),
            ),
        );
        let (top, left) = (range.start.row, range.start.col);
        let (rows, cols) = (range.end.row - top + 1, range.end.col - left + 1);
        let value = |row: u32, col: u32| self.get(sheet, CellRef::new(row, col));
        let blank = |row: u32, col: u32| match value(row, col) {
            None => true,
            Some(CellValue::Text(t)) => t.is_empty(),
            _ => false,
        };
        // A label is text, or nothing; a date counts as one down the
        // first column.
        let label = |row: u32, col: u32, dates: bool| match value(row, col) {
            None | Some(CellValue::Text(_)) => true,
            Some(CellValue::Number(_)) => {
                dates
                    && self
                        .format_at(sheet, CellRef::new(row, col))
                        .is_some_and(crate::NumberFormat::is_date)
            }
            _ => false,
        };
        let corner_blank = rows > 1 && cols > 1 && blank(top, left);
        let header_row = corner_blank
            || (rows > 1
                && (left + u32::from(cols > 1)..=range.end.col).all(|c| label(top, c, false))
                && (left..=range.end.col).any(|c| !blank(top, c)));
        let first = top + u32::from(header_row);
        let label_col = corner_blank
            || (cols > 1
                && first <= range.end.row
                && (first..=range.end.row).all(|r| label(r, left, true))
                && (first..=range.end.row).any(|r| !blank(r, left)));
        let data = CellRange::new(CellRef::new(first, left + u32::from(label_col)), range.end);
        if data.start.row > data.end.row || data.start.col > data.end.col {
            return None;
        }
        let numbers = (data.start.row..=data.end.row).any(|r| {
            (data.start.col..=data.end.col)
                .any(|c| matches!(value(r, c), Some(CellValue::Number(_))))
        });
        if !numbers {
            return None;
        }
        let (data_rows, data_cols) = (
            data.end.row - data.start.row + 1,
            data.end.col - data.start.col + 1,
        );
        let by_rows = data_cols > data_rows;
        let at = |r: CellRange| {
            format!(
                "{}!{}",
                quote_sheet_name(self.sheet_name(sheet)),
                absolute_range(r)
            )
        };
        // Lines across the data: columns, or rows when series run along
        // them.
        let lines: Vec<u32> = if by_rows {
            (data.start.row..=data.end.row).collect()
        } else {
            (data.start.col..=data.end.col).collect()
        };
        let line_range = |line: u32| {
            if by_rows {
                CellRange::new(
                    CellRef::new(line, data.start.col),
                    CellRef::new(line, data.end.col),
                )
            } else {
                CellRange::new(
                    CellRef::new(data.start.row, line),
                    CellRef::new(data.end.row, line),
                )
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
            has.then(|| {
                if by_rows {
                    CellRange::new(
                        CellRef::new(top, data.start.col),
                        CellRef::new(top, data.end.col),
                    )
                } else {
                    CellRange::new(
                        CellRef::new(data.start.row, left),
                        CellRef::new(data.end.row, left),
                    )
                }
            })
        };
        let mut lines = lines.as_slice();
        // A scatter chart takes its x values from the first line of
        // numbers when there are no labels and more than one line.
        if kind == ChartType::Scatter && categories.is_none() && lines.len() > 1 {
            categories = Some(line_range(lines[0]));
            lines = &lines[1..];
        }
        let series: Vec<Series> = lines
            .iter()
            .enumerate()
            .map(|(i, &line)| Series {
                index: i as u32,
                name: name_cell(line).map(|c| Source::reading(at(CellRange::single(c)))),
                categories: categories.map(|r| Source::reading(at(r))),
                values: Some(Source::reading(at(line_range(line)))),
                no_line: kind == ChartType::Scatter,
                // Excel's line chart has no markers.
                markers: (kind == ChartType::Line).then_some(false),
                ..Series::default()
            })
            .collect();
        let several = series.len() > 1;
        let gridlines = AxisOptions {
            gridlines: true,
            ..AxisOptions::default()
        };
        Some(Chart {
            plots: vec![Plot {
                kind: kind.plot_kind(),
                series,
                vary_colors: kind == ChartType::Pie,
                secondary: false,
            }],
            // Excel 2013 on: a legend below when there is more than one
            // thing to tell apart.
            legend: (several || kind == ChartType::Pie).then_some(LegendPos::Bottom),
            value_axis: gridlines,
            accents: self.chart_accents(),
            ..Chart::default()
        })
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
                s(None, Some("Sheet1!$A$1:$A$3"), "Sheet1!$B$1:$B$3"),
                s(None, Some("Sheet1!$A$1:$A$3"), "Sheet1!$C$1:$C$3"),
            ]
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
                },
                Plot {
                    kind: ChartType::Line.plot_kind(),
                    series: vec![Series {
                        index: 1,
                        ..Series::default()
                    }],
                    vary_colors: false,
                    secondary: true,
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
}
