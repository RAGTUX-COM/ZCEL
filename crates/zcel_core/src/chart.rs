//! Charts: what a chart part describes, the data its series read from the
//! book, and the chart laid out as plain marks (rectangles, lines,
//! polygons and text) that anything can paint: the window, a printed page.
//!
//! The common kinds are drawn: column and bar (clustered, stacked,
//! percent), line, area, pie and doughnut, and scatter. A chart of another
//! kind is laid out as a frame saying so.

mod edit;

pub use edit::{AxisField, AxisPart, ChartInputError, ChartType, SeriesPart};

use crate::formula::{self, Expr};
use crate::{Book, CellRange, CellValue, NumberFormat, SheetId, format_general};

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
    /// categories as a share of a bar's width.
    Bar {
        horizontal: bool,
        grouping: Grouping,
        gap: f32,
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
    /// A kind zcel does not draw, by its element's name.
    Other(String),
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
    /// The fill, as `0xRRGGBB`, when the file sets one.
    pub fill: Option<u32>,
    /// The line colour, when the file sets one.
    pub line: Option<u32>,
    /// The line is turned off.
    pub no_line: bool,
    /// Line width in points.
    pub line_width: Option<f32>,
    /// Whether points are marked, when the series says.
    pub markers: Option<bool>,
    /// Fills of single points, by index (pie slices, mostly).
    pub point_fills: Vec<(u32, u32)>,
    /// What the file gives the series that zcel keeps without drawing.
    pub extras: SeriesExtras,
}

/// The data labels, trendlines and error bars a series has in its file.
/// zcel does not draw them; a save keeps them, across a change of kind
/// too wherever the new kind can have them.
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
    /// axis), which zcel keeps but does not draw.
    pub secondary: bool,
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
    pub title: Option<String>,
    pub deleted: bool,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub major_unit: Option<f64>,
    pub gridlines: bool,
    /// The number format of its labels, unless they follow the data's.
    pub format: Option<String>,
    /// The axis runs the other way (`orientation="maxMin"`).
    pub reversed: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Chart {
    /// The title written in the chart, or the formula it is read from.
    pub title: Option<Source>,
    /// No title is shown when the chart has none of its own.
    pub auto_title_deleted: bool,
    pub plots: Vec<Plot>,
    pub legend: Option<LegendPos>,
    pub category_axis: AxisOptions,
    pub value_axis: AxisOptions,
    /// The theme's six accent colours, which series take in turn.
    pub accents: [u32; 6],
    /// Rows and columns that are hidden are left out.
    pub visible_only: bool,
    /// The part's formulas that no source above holds (an axis title read
    /// from a cell, error bars...), by slot: they follow the cells too.
    pub other_formulas: Vec<(u32, String)>,
}

impl Chart {
    /// Every source of the chart.
    fn sources_mut(&mut self) -> impl Iterator<Item = &mut Source> {
        self.title
            .iter_mut()
            .chain(
                self.plots
                    .iter_mut()
                    .flat_map(|p| &mut p.series)
                    .flat_map(|s| {
                        s.name
                            .iter_mut()
                            .chain(s.categories.iter_mut())
                            .chain(s.values.iter_mut())
                    }),
            )
    }

    /// The chart with each of its formulas put through `rewrite`, or
    /// `None` if that changes none of them.
    pub fn with_formulas(&self, rewrite: &dyn Fn(&str) -> String) -> Option<Self> {
        let mut chart = self.clone();
        let mut changed = false;
        let mut apply = |formula: &mut String| {
            let new = rewrite(formula);
            if new != *formula {
                *formula = new;
                changed = true;
            }
        };
        chart
            .sources_mut()
            .filter_map(|s| s.formula.as_mut())
            .for_each(&mut apply);
        chart.other_formulas.iter_mut().for_each(|(_, f)| apply(f));
        changed.then_some(chart)
    }

    /// The chart's formulas that have a place in the file, by slot.
    pub fn formulas(&self) -> Vec<(u32, &str)> {
        let series = self.plots.iter().flat_map(|p| &p.series).flat_map(|s| {
            s.name
                .iter()
                .chain(s.categories.iter())
                .chain(s.values.iter())
        });
        self.title
            .iter()
            .chain(series)
            .filter_map(|s| Some((s.slot?, s.formula.as_deref()?)))
            .chain(self.other_formulas.iter().map(|(i, f)| (*i, f.as_str())))
            .collect()
    }
}

impl Default for Chart {
    fn default() -> Self {
        Self {
            title: None,
            auto_title_deleted: false,
            plots: Vec::new(),
            legend: None,
            category_axis: AxisOptions::default(),
            value_axis: AxisOptions::default(),
            accents: OFFICE_ACCENTS,
            visible_only: true,
            other_formulas: Vec::new(),
        }
    }
}

/// The accent colours of the Office theme.
pub const OFFICE_ACCENTS: [u32; 6] = [0x4472C4, 0xED7D31, 0xA5A5A5, 0xFFC000, 0x5B9BD5, 0x70AD47];

/// The accent colours of the theme zcel writes into a file of its own
/// (Office 2007's), which charts in a book not loaded from one take.
pub const OFFICE_2007_ACCENTS: [u32; 6] =
    [0x4F81BD, 0xC0504D, 0x9BBB59, 0x8064A2, 0x4BACC6, 0xF79646];

/// A series with the data it reads, as of now.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SeriesData {
    pub name: String,
    pub categories: Vec<String>,
    /// The categories as numbers, for scatter plots.
    pub xs: Vec<Option<f64>>,
    pub values: Vec<Option<f64>>,
}

/// What a chart's series read, plot by plot and series by series.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChartData {
    pub title: Option<String>,
    pub plots: Vec<Vec<SeriesData>>,
    /// The number format of the first value cell, for the value axis.
    pub value_format: Option<NumberFormat>,
}

impl Book {
    /// The cells a chart formula names, in reading order: a range, several
    /// in parentheses, or a defined name for either.
    fn chart_ranges(&self, sheet: SheetId, text: &str) -> Option<Vec<(SheetId, CellRange)>> {
        let text = text.trim().trim_start_matches('=');
        let expr = formula::parse_with(text, &|n| self.sheet_by_name(n)).ok()?;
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
        let ranges = source
            .formula
            .as_deref()
            .and_then(|f| self.chart_ranges(sheet, f));
        let Some(ranges) = ranges else {
            let items = source
                .cached
                .iter()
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
                    let at = crate::CellRef::new(row, col);
                    let number = match self.get(s, at) {
                        Some(CellValue::Number(n)) => Some(*n),
                        _ => None,
                    };
                    if format.is_none() && number.is_some() {
                        format = self.format_at(s, at).cloned();
                    }
                    items.push((number, self.display(s, at).unwrap_or_default()));
                }
            }
        }
        (items, format)
    }

    /// The data of a chart on `sheet`, read from the cells as they are.
    pub fn chart_data(&self, sheet: SheetId, chart: &Chart) -> ChartData {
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
                        let (cats, _) = series.categories.as_ref().map_or_else(
                            || (Vec::new(), None),
                            |s| self.chart_source(sheet, s, chart.visible_only),
                        );
                        let (values, format) = series.values.as_ref().map_or_else(
                            || (Vec::new(), None),
                            |s| self.chart_source(sheet, s, chart.visible_only),
                        );
                        if value_format.is_none() {
                            value_format = format;
                        }
                        SeriesData {
                            name: series
                                .name
                                .as_ref()
                                .map(text)
                                .filter(|n| !n.is_empty())
                                .unwrap_or_else(|| format!("Series{}", series.index + 1)),
                            xs: cats.iter().map(|(n, _)| *n).collect(),
                            categories: cats.into_iter().map(|(_, t)| t).collect(),
                            values: values.into_iter().map(|(n, _)| n).collect(),
                        }
                    })
                    .collect()
            })
            .collect();
        ChartData {
            title: chart.title.as_ref().map(text).filter(|t| !t.is_empty()),
            plots,
            value_format,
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
        bold: bool,
        color: u32,
        align: Align,
    },
}

const BACKGROUND: u32 = 0xFFFFFF;
const FRAME: u32 = 0xD9D9D9;
const TEXT: u32 = 0x595959;
const GRID: u32 = 0xD9D9D9;
const AXIS: u32 = 0xBFBFBF;
const TITLE_SIZE: f32 = 18.;
const LABEL_SIZE: f32 = 12.;
/// Height of a line of text as a multiple of its size.
const LINE: f32 = 1.3;

/// The automatic colour of the `index`th series or point: the accents in
/// turn, then darker and lighter rounds of them, as Excel varies them.
pub fn automatic_color(accents: &[u32; 6], index: u32) -> u32 {
    let base = accents[(index % 6) as usize];
    let (scale, lift) = match (index / 6) % 6 {
        0 => (1., 0.),
        1 => (0.6, 0.),
        2 => (0.8, 0.2),
        3 => (0.8, 0.),
        4 => (0.6, 0.4),
        _ => (0.5, 0.),
    };
    let channel = |shift: u32| {
        let c = ((base >> shift) & 0xff) as f32;
        ((c * scale + 255. * lift).round().clamp(0., 255.) as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

/// Round numbers for an axis covering `lo..=hi`: where it starts, where
/// it ends and the step between labels. Starts at zero unless the values
/// sit in a narrow band well away from it, as Excel's automatic axis does.
pub fn nice_scale(lo: f64, hi: f64, opts: &AxisOptions) -> (f64, f64, f64) {
    let (mut lo, mut hi) = if lo.is_finite() && hi.is_finite() && lo <= hi {
        (lo, hi)
    } else {
        (0., 1.)
    };
    if lo == hi {
        if lo == 0. {
            hi = 1.;
        } else if lo > 0. {
            lo = 0.;
        } else {
            hi = 0.;
        }
    }
    // Zero is in view unless the values vary by less than a sixth of
    // their size.
    let narrow = (hi - lo) < hi.abs().max(lo.abs()) / 6.;
    if lo > 0. && !narrow {
        lo = 0.;
    }
    if hi < 0. && !narrow {
        hi = 0.;
    }
    let span = hi - lo;
    let step = opts.major_unit.filter(|u| *u > 0.).unwrap_or_else(|| {
        let raw = span / 7.;
        let power = 10f64.powf(raw.log10().floor());
        let unit = raw / power;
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
    });
    // Room above the largest value, as Excel leaves, then out to a step.
    let top = if hi > 0. { hi + span * 0.05 } else { hi };
    let bottom = if lo < 0. { lo - span * 0.05 } else { lo };
    // Whole steps, clear of the dust multiplying leaves.
    let clean = |v: f64| (v * 1e12).round() / 1e12;
    let start = opts
        .min
        .unwrap_or_else(|| clean((bottom / step).floor() * step));
    let mut end = opts
        .max
        .unwrap_or_else(|| clean((top / step).ceil() * step));
    if end <= start {
        end = start + step;
    }
    (start, end, step)
}

/// Lays a chart out in a box `w` by `h` pixels. `measure` gives the width
/// of text at a size, bold or not.
pub fn layout(
    chart: &Chart,
    data: &ChartData,
    (w, h): (f32, f32),
    measure: &dyn Fn(&str, f32, bool) -> f32,
) -> Vec<Mark> {
    let mut marks = vec![Mark::Rect {
        x: 0.,
        y: 0.,
        w,
        h,
        fill: Some(BACKGROUND),
        stroke: Some((FRAME, 1.)),
    }];
    if w < 24. || h < 24. {
        return marks;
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
        marks.push(Mark::Text {
            x: w / 2.,
            y: h / 2. - LABEL_SIZE * LINE / 2.,
            text: what,
            size: LABEL_SIZE,
            bold: false,
            color: TEXT,
            align: Align::Center,
        });
        return marks;
    }
    let series_count: usize = data.plots.iter().map(Vec::len).sum();
    let is_pie = matches!(chart.plots[0].kind, PlotKind::Pie { .. });
    let pad = 8.;
    let (mut left, mut top, mut right, mut bottom) = (pad, pad, w - pad, h - pad);

    // The title: the chart's own, or the only series' name.
    let title = data.title.clone().or_else(|| {
        (!chart.auto_title_deleted && series_count == 1)
            .then(|| data.plots.iter().flatten().next().map(|s| s.name.clone()))
            .flatten()
    });
    if let Some(title) = title {
        marks.push(Mark::Text {
            x: w / 2.,
            y: top + 2.,
            text: title,
            size: TITLE_SIZE,
            bold: false,
            color: TEXT,
            align: Align::Center,
        });
        top += TITLE_SIZE * LINE + 8.;
    }

    // The legend: a key per series, or per slice of a pie (or of a single
    // series told to vary its colours).
    let by_point = is_pie || (chart.plots[0].vary_colors && series_count == 1);
    let entries: Vec<(String, u32)> = if by_point {
        let (plot, series) = (&chart.plots[0], data.plots[0].first());
        series.map_or_else(Vec::new, |s| {
            (0..s.values.len())
                .map(|i| {
                    let label = s
                        .categories
                        .get(i)
                        .filter(|c| !c.is_empty())
                        .cloned()
                        .unwrap_or_else(|| (i + 1).to_string());
                    (label, point_color(chart, &plot.series[0], i as u32, true))
                })
                .collect()
        })
    } else {
        chart
            .plots
            .iter()
            .zip(&data.plots)
            .flat_map(|(plot, series)| {
                plot.series
                    .iter()
                    .zip(series)
                    .map(|(s, d)| (d.name.clone(), series_color(chart, plot, s)))
            })
            .collect()
    };
    if let Some(pos) = chart.legend
        && !entries.is_empty()
    {
        let key = 8.;
        let widths: Vec<f32> = entries
            .iter()
            .map(|(label, _)| key + 5. + measure(label, LABEL_SIZE, false))
            .collect();
        let line = LABEL_SIZE * LINE + 4.;
        let draw = |marks: &mut Vec<Mark>, x: f32, y: f32, (label, color): &(String, u32)| {
            marks.push(Mark::Rect {
                x,
                y: y + (LABEL_SIZE * LINE - key) / 2.,
                w: key,
                h: key,
                fill: Some(*color),
                stroke: None,
            });
            marks.push(Mark::Text {
                x: x + key + 5.,
                y,
                text: label.clone(),
                size: LABEL_SIZE,
                bold: false,
                color: TEXT,
                align: Align::Start,
            });
        };
        match pos {
            LegendPos::Right | LegendPos::Left => {
                let widest = widths.iter().copied().fold(0., f32::max).min(w * 0.4);
                let shown = (((bottom - top) / line).floor() as usize).min(entries.len());
                let block = shown as f32 * line;
                let x = if pos == LegendPos::Right {
                    right -= widest + 12.;
                    right + 12.
                } else {
                    left += widest + 12.;
                    left - widest - 12.
                };
                let y = top + (bottom - top - block) / 2.;
                for (i, entry) in entries.iter().take(shown).enumerate() {
                    draw(&mut marks, x, y + i as f32 * line, entry);
                }
            }
            LegendPos::Top | LegendPos::Bottom => {
                // As many as fit on a line, centred.
                let gap = 16.;
                let mut shown = 0;
                let mut total = 0.;
                for width in &widths {
                    let more = width + if shown > 0 { gap } else { 0. };
                    if total + more > right - left {
                        break;
                    }
                    total += more;
                    shown += 1;
                }
                let y = if pos == LegendPos::Top {
                    top += line + 4.;
                    top - line - 4.
                } else {
                    bottom -= line + 4.;
                    bottom + 4.
                };
                let mut x = left + (right - left - total) / 2.;
                for (entry, width) in entries.iter().zip(&widths).take(shown) {
                    draw(&mut marks, x, y, entry);
                    x += width + gap;
                }
            }
        }
    }
    if right - left < 16. || bottom - top < 16. {
        return marks;
    }
    if is_pie {
        pie(chart, data, (left, top, right, bottom), &mut marks);
    } else {
        cartesian(chart, data, (left, top, right, bottom), measure, &mut marks);
    }
    marks
}

/// The colour of a series: the file's, or its automatic one.
fn series_color(chart: &Chart, plot: &Plot, series: &Series) -> u32 {
    let lined = matches!(plot.kind, PlotKind::Line { .. } | PlotKind::Scatter { .. });
    let explicit = if lined {
        series.line.or(series.fill)
    } else {
        series.fill.or(series.line)
    };
    explicit.unwrap_or_else(|| automatic_color(&chart.accents, series.index))
}

/// The colour of one point of a series whose points vary (`vary`), or
/// that sets a fill for this point.
fn point_color(chart: &Chart, series: &Series, point: u32, vary: bool) -> u32 {
    series
        .point_fills
        .iter()
        .find(|(i, _)| *i == point)
        .map(|(_, c)| *c)
        .or(if vary {
            Some(automatic_color(&chart.accents, point))
        } else {
            series.fill
        })
        .unwrap_or_else(|| automatic_color(&chart.accents, series.index))
}

fn pie(chart: &Chart, data: &ChartData, (l, t, r, b): (f32, f32, f32, f32), marks: &mut Vec<Mark>) {
    let PlotKind::Pie { hole, first_angle } = chart.plots[0].kind else {
        return;
    };
    let Some(series) = data.plots[0].first() else {
        return;
    };
    let values: Vec<f64> = series
        .values
        .iter()
        .map(|v| v.unwrap_or(0.).abs())
        .collect();
    let total: f64 = values.iter().sum();
    if total <= 0. {
        return;
    }
    let (cx, cy) = ((l + r) / 2., (t + b) / 2.);
    let radius = ((r - l).min(b - t) / 2. - 2.).max(4.);
    let inner = radius * hole.clamp(0., 0.95);
    // Angles run clockwise from the top.
    let at = |angle: f64, radius: f32| {
        (
            cx + radius * angle.sin() as f32,
            cy - radius * angle.cos() as f32,
        )
    };
    let mut start = f64::from(first_angle).to_radians();
    for (i, value) in values.iter().enumerate() {
        let sweep = value / total * std::f64::consts::TAU;
        if sweep <= 0. {
            continue;
        }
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
            points.push((cx, cy));
        }
        marks.push(Mark::Polygon {
            points,
            fill: point_color(chart, &chart.plots[0].series[0], i as u32, true),
        });
        // A white line between slices, as Excel draws.
        if values.len() > 1 {
            marks.push(Mark::Line {
                points: vec![at(start, inner), at(start, radius)],
                color: BACKGROUND,
                width: 1.5,
            });
        }
        start += sweep;
    }
}

/// Bars, lines, areas and scatter points over a category (or x) axis and
/// a value axis.
fn cartesian(
    chart: &Chart,
    data: &ChartData,
    (mut l, t, r, mut b): (f32, f32, f32, f32),
    measure: &dyn Fn(&str, f32, bool) -> f32,
    marks: &mut Vec<Mark>,
) {
    let scatter = matches!(chart.plots[0].kind, PlotKind::Scatter { .. });
    let horizontal = matches!(
        chart.plots[0].kind,
        PlotKind::Bar {
            horizontal: true,
            ..
        }
    );
    let percent = chart.plots.iter().any(|p| {
        matches!(
            p.kind,
            PlotKind::Bar {
                grouping: Grouping::PercentStacked,
                ..
            } | PlotKind::Line {
                grouping: Grouping::PercentStacked,
                ..
            } | PlotKind::Area {
                grouping: Grouping::PercentStacked,
                ..
            }
        )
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

    // Where each value is drawn from and to, plot by plot, series by
    // series, point by point: stacking turns a value into a span.
    let stacked = |kind: &PlotKind| match kind {
        PlotKind::Bar { grouping, .. }
        | PlotKind::Line { grouping, .. }
        | PlotKind::Area { grouping } => *grouping,
        _ => Grouping::Standard,
    };
    let mut spans: Vec<Vec<Vec<Span>>> = Vec::new();
    for (plot, series) in chart.plots.iter().zip(&data.plots) {
        let grouping = stacked(&plot.kind);
        let mut plot_spans: Vec<Vec<Span>> = Vec::new();
        let (mut up, mut down) = (vec![0f64; count], vec![0f64; count]);
        let totals: Vec<f64> = (0..count)
            .map(|i| {
                series
                    .iter()
                    .map(|s| s.values.get(i).copied().flatten().unwrap_or(0.).abs())
                    .sum()
            })
            .collect();
        for s in series {
            plot_spans.push(
                (0..count)
                    .map(|i| {
                        let v = s.values.get(i).copied().flatten();
                        match grouping {
                            Grouping::Standard => v.map(|v| (0., v)),
                            _ => {
                                let mut v = v.unwrap_or(0.);
                                if grouping == Grouping::PercentStacked {
                                    v = if totals[i] > 0. { v / totals[i] } else { 0. };
                                }
                                let base = if v >= 0. { &mut up[i] } else { &mut down[i] };
                                let from = *base;
                                *base += v;
                                Some((from, *base))
                            }
                        }
                    })
                    .collect(),
            );
        }
        spans.push(plot_spans);
    }
    let ends = spans.iter().flatten().flatten().flatten().map(|s| s.1);
    let (lo, hi) = ends.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
        (lo.min(v), hi.max(v))
    });
    let (v0, v1, vstep) = if percent {
        (0., 1., 0.2)
    } else {
        nice_scale(lo, hi, &chart.value_axis)
    };
    let format = chart
        .value_axis
        .format
        .as_deref()
        .filter(|f| !f.eq_ignore_ascii_case("general"))
        .map(NumberFormat::new)
        .or_else(|| data.value_format.clone());
    let label = |v: f64, format: Option<&NumberFormat>| -> String {
        // Clear of the dust that adding steps leaves.
        let v = (v / vstep).round() * vstep;
        if percent {
            return format!("{}%", (v * 100.).round());
        }
        match format {
            Some(f) if !f.is_general() => f.format(v),
            _ => format_general(v),
        }
    };
    let ticks = |start: f64, end: f64, step: f64| -> Vec<f64> {
        let n = ((end - start) / step).round().clamp(1., 200.) as usize;
        (0..=n).map(|i| start + step * i as f64).collect()
    };
    let value_ticks = ticks(v0, v1, vstep);
    let value_labels: Vec<String> = value_ticks
        .iter()
        .map(|v| label(*v, format.as_ref()))
        .collect();

    // A scatter plot's x axis is a second value axis.
    let x_scale = scatter.then(|| {
        let xs = data
            .plots
            .iter()
            .flatten()
            .flat_map(|s| s.xs.iter().flatten().copied());
        let (lo, hi) = xs.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(v), hi.max(v))
        });
        if lo.is_finite() {
            nice_scale(lo, hi, &chart.category_axis)
        } else {
            // No x values: the points are numbered.
            nice_scale(1., count as f64, &chart.category_axis)
        }
    });

    // Room for the axis titles and labels.
    let line = LABEL_SIZE * LINE;
    let value_title = chart.value_axis.title.clone();
    let category_title = chart.category_axis.title.clone();
    let (side_title, foot_title) = if horizontal {
        (category_title, value_title)
    } else {
        (value_title, category_title)
    };
    let mut plot_top = t;
    if let Some(title) = side_title {
        // Set level above the axis: text is not turned on its side.
        marks.push(Mark::Text {
            x: l,
            y: t,
            text: title,
            size: LABEL_SIZE,
            bold: true,
            color: TEXT,
            align: Align::Start,
        });
        plot_top += line + 4.;
    }
    if let Some(title) = foot_title {
        marks.push(Mark::Text {
            x: (l + r) / 2.,
            y: b - line,
            text: title,
            size: LABEL_SIZE,
            bold: true,
            color: TEXT,
            align: Align::Center,
        });
        b -= line + 4.;
    }
    let widest = |labels: &[String]| {
        labels
            .iter()
            .map(|t| measure(t, LABEL_SIZE, false))
            .fold(0., f32::max)
    };
    let (side_labels, foot_deleted, side_deleted) = if horizontal {
        (
            &categories,
            chart.value_axis.deleted,
            chart.category_axis.deleted,
        )
    } else {
        (
            &value_labels,
            chart.category_axis.deleted,
            chart.value_axis.deleted,
        )
    };
    if !side_deleted {
        l += (widest(side_labels) + 8.).min((r - l) * 0.4);
    }
    if !foot_deleted {
        b -= line + 6.;
    }
    let plot_top = plot_top + 6.;
    let r = r - 6.;
    if r - l < 8. || b - plot_top < 8. {
        return;
    }

    // Positions along the two axes.
    let value_reversed = chart.value_axis.reversed;
    let value_at = |v: f64| -> f32 {
        let mut share = ((v - v0) / (v1 - v0)) as f32;
        if value_reversed {
            share = 1. - share;
        }
        if horizontal {
            l + share * (r - l)
        } else {
            b - share * (b - plot_top)
        }
    };
    let band = if horizontal {
        (b - plot_top) / count as f32
    } else {
        (r - l) / count as f32
    };
    let category_reversed = chart.category_axis.reversed != horizontal;
    // Where category `i` starts along its axis. Bars run top to bottom
    // from the last category, as Excel draws them.
    let band_start = |i: usize| -> f32 {
        let i = if category_reversed { count - 1 - i } else { i };
        if horizontal {
            plot_top + band * i as f32
        } else {
            l + band * i as f32
        }
    };
    let x_at = |x: f64| -> f32 {
        let (x0, x1, _) = x_scale.unwrap_or((0., 1., 1.));
        l + ((x - x0) / (x1 - x0)) as f32 * (r - l)
    };

    // Gridlines and value labels.
    for (v, text) in value_ticks.iter().zip(&value_labels) {
        let at = value_at(*v);
        if chart.value_axis.gridlines {
            marks.push(Mark::Line {
                points: if horizontal {
                    vec![(at, plot_top), (at, b)]
                } else {
                    vec![(l, at), (r, at)]
                },
                color: GRID,
                width: 1.,
            });
        }
        if chart.value_axis.deleted {
            continue;
        }
        marks.push(if horizontal {
            Mark::Text {
                x: at,
                y: b + 6.,
                text: text.clone(),
                size: LABEL_SIZE,
                bold: false,
                color: TEXT,
                align: Align::Center,
            }
        } else {
            Mark::Text {
                x: l - 6.,
                y: at - line / 2.,
                text: text.clone(),
                size: LABEL_SIZE,
                bold: false,
                color: TEXT,
                align: Align::End,
            }
        });
    }
    // The category axis sits where the values cross zero.
    let zero = value_at(0f64.clamp(v0, v1));
    if !chart.category_axis.deleted {
        marks.push(Mark::Line {
            points: if horizontal {
                vec![(zero, plot_top), (zero, b)]
            } else {
                vec![(l, zero), (r, zero)]
            },
            color: AXIS,
            width: 1.,
        });
        if let Some((x0, x1, xstep)) = x_scale {
            if chart.category_axis.gridlines {
                for x in ticks(x0, x1, xstep) {
                    marks.push(Mark::Line {
                        points: vec![(x_at(x), plot_top), (x_at(x), b)],
                        color: GRID,
                        width: 1.,
                    });
                }
            }
            for x in ticks(x0, x1, xstep) {
                marks.push(Mark::Text {
                    x: x_at(x),
                    y: b + 6.,
                    text: format_general((x / xstep).round() * xstep),
                    size: LABEL_SIZE,
                    bold: false,
                    color: TEXT,
                    align: Align::Center,
                });
            }
        } else {
            // Every label if they fit, else every second, third...
            let room = if horizontal {
                line
            } else {
                widest(&categories) + 6.
            };
            let every = ((room / band).ceil() as usize).max(1);
            for (i, text) in categories.iter().enumerate().take(count) {
                if i % every != 0 || text.is_empty() {
                    continue;
                }
                let middle = band_start(i) + band / 2.;
                marks.push(if horizontal {
                    Mark::Text {
                        x: l - 6.,
                        y: middle - line / 2.,
                        text: text.clone(),
                        size: LABEL_SIZE,
                        bold: false,
                        color: TEXT,
                        align: Align::End,
                    }
                } else {
                    Mark::Text {
                        x: middle,
                        y: b + 6.,
                        text: text.clone(),
                        size: LABEL_SIZE,
                        bold: false,
                        color: TEXT,
                        align: Align::Center,
                    }
                });
            }
        }
    }

    // The series, areas first so that lines and bars lie over them.
    let order = |kind: &PlotKind| match kind {
        PlotKind::Area { .. } => 0,
        PlotKind::Bar { .. } => 1,
        _ => 2,
    };
    let mut plots: Vec<usize> = (0..chart.plots.len()).collect();
    plots.sort_by_key(|&p| order(&chart.plots[p].kind));
    for p in plots {
        let (plot, series, plot_spans) = (&chart.plots[p], &data.plots[p], &spans[p]);
        match &plot.kind {
            PlotKind::Bar { grouping, gap, .. } => {
                let side_by_side = if *grouping == Grouping::Standard {
                    series.len().max(1)
                } else {
                    1
                };
                let bar = band / (side_by_side as f32 + gap.max(0.));
                let inset = (band - bar * side_by_side as f32) / 2.;
                let vary = plot.vary_colors && series.len() == 1;
                for (n, (s, span)) in plot.series.iter().zip(plot_spans).enumerate() {
                    // Bars in a category run the way the categories do.
                    let slot = if *grouping != Grouping::Standard {
                        0
                    } else if category_reversed {
                        side_by_side - 1 - n
                    } else {
                        n
                    };
                    for (i, span) in span.iter().enumerate() {
                        let Some((from, to)) = span else {
                            continue;
                        };
                        let (a, z) = (value_at(from.clamp(v0, v1)), value_at(to.clamp(v0, v1)));
                        let across = band_start(i) + inset + bar * slot as f32;
                        let fill = Some(point_color(chart, s, i as u32, vary));
                        marks.push(if horizontal {
                            Mark::Rect {
                                x: a.min(z),
                                y: across,
                                w: (a - z).abs(),
                                h: bar,
                                fill,
                                stroke: None,
                            }
                        } else {
                            Mark::Rect {
                                x: across,
                                y: a.min(z),
                                w: bar,
                                h: (a - z).abs(),
                                fill,
                                stroke: None,
                            }
                        });
                    }
                }
            }
            PlotKind::Area { .. } => {
                for (s, span) in plot.series.iter().zip(plot_spans) {
                    // Runs of points, broken where a value is missing.
                    for run in runs(span) {
                        let x = |i: usize| band_start(i) + band / 2.;
                        let mut points: Vec<(f32, f32)> = run
                            .iter()
                            .map(|&(i, (_, to))| (x(i), value_at(to.clamp(v0, v1))))
                            .collect();
                        points.extend(
                            run.iter()
                                .rev()
                                .map(|&(i, (from, _))| (x(i), value_at(from.clamp(v0, v1)))),
                        );
                        marks.push(Mark::Polygon {
                            points,
                            fill: series_color(chart, plot, s),
                        });
                    }
                }
            }
            PlotKind::Line { markers, .. } => {
                for (s, span) in plot.series.iter().zip(plot_spans) {
                    let color = series_color(chart, plot, s);
                    let width = s.line_width.map_or(2.25, |w| w.clamp(0.25, 12.)) * 96. / 72.;
                    let point = |&(i, (_, to)): &(usize, (f64, f64))| {
                        (band_start(i) + band / 2., value_at(to))
                    };
                    for run in runs(span) {
                        let points: Vec<(f32, f32)> = run.iter().map(point).collect();
                        if s.markers.unwrap_or(*markers) {
                            marks.extend(points.iter().map(|p| dot(*p, 3.5, color)));
                        }
                        if !s.no_line && points.len() > 1 {
                            marks.push(Mark::Line {
                                points,
                                color,
                                width,
                            });
                        }
                    }
                }
            }
            PlotKind::Scatter { lines, markers } => {
                for (s, d) in plot.series.iter().zip(series) {
                    let color = series_color(chart, plot, s);
                    let points: Vec<(f32, f32)> = d
                        .values
                        .iter()
                        .enumerate()
                        .filter_map(|(i, y)| {
                            let x = match d.xs.get(i) {
                                Some(x) => (*x)?,
                                None => (i + 1) as f64,
                            };
                            Some((x_at(x), value_at((*y)?)))
                        })
                        .collect();
                    if *lines && !s.no_line && points.len() > 1 {
                        marks.push(Mark::Line {
                            points: points.clone(),
                            color,
                            width: s.line_width.map_or(2.25, |w| w.clamp(0.25, 12.)) * 96. / 72.,
                        });
                    }
                    if s.markers.unwrap_or(*markers) {
                        marks.extend(points.iter().map(|p| dot(*p, 3.5, color)));
                    }
                }
            }
            PlotKind::Pie { .. } | PlotKind::Other(_) => {}
        }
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

/// A round marker.
fn dot((x, y): (f32, f32), radius: f32, fill: u32) -> Mark {
    Mark::Polygon {
        points: (0..12)
            .map(|i| {
                let a = i as f32 / 12. * std::f32::consts::TAU;
                (x + radius * a.cos(), y + radius * a.sin())
            })
            .collect(),
        fill,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: SheetId = SheetId(0);

    fn measure(text: &str, size: f32, _: bool) -> f32 {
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
                } if *fill == color && *w != 8. => Some((*x, *y, *w, *h)),
                _ => None,
            })
            .collect()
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
        // An edit shows; text is no value; a hidden row is left out.
        book.set_input(S, "B3".parse().unwrap(), "45").unwrap();
        book.set_input(S, "C4".parse().unwrap(), "n/a").unwrap();
        book.set_row_hidden(S, 1, true);
        let data = book.chart_data(S, &chart);
        assert_eq!(data.plots[0][0].values, [Some(45.), Some(50.)]);
        assert_eq!(data.plots[0][1].values, [Some(-5.), None]);
        assert_eq!(data.plots[0][0].categories, ["Feb", "Mar"]);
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
        assert_eq!(nice_scale(0., 0.83, &auto), (0., 1., 0.2));
        // Values in a narrow band do not start at zero.
        assert_eq!(nice_scale(95., 100., &auto), (95., 101., 1.));
        assert_eq!(nice_scale(7., 7., &auto), (0., 8., 1.));
        assert_eq!(nice_scale(f64::INFINITY, 0., &auto), (0., 1.2, 0.2));
        let set = AxisOptions {
            min: Some(5.),
            max: Some(45.),
            major_unit: Some(20.),
            ..AxisOptions::default()
        };
        assert_eq!(nice_scale(10., 50., &set), (5., 45., 20.));
    }

    #[test]
    fn automatic_colours_run_through_the_accents_and_then_vary() {
        assert_eq!(automatic_color(&OFFICE_ACCENTS, 0), 0x4472C4);
        assert_eq!(automatic_color(&OFFICE_ACCENTS, 5), 0x70AD47);
        // The second round is 60% of the first.
        assert_eq!(automatic_color(&OFFICE_ACCENTS, 6), 0x294476);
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
                Mark::Line { points, color, .. } if *color == 0x4472C4 => Some(points),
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
        assert_eq!(dots, 3);

        // A gap in the values breaks the line.
        let mut gappy = book.clone();
        gappy.set_input(S, "B3".parse().unwrap(), "").unwrap();
        let marks = layout(&chart, &gappy.chart_data(S, &chart), (480., 300.), &measure);
        assert!(
            !marks.iter().any(
                |m| matches!(m, Mark::Line { color: 0x4472C4, points, .. } if points.len() > 1)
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
        assert_eq!(centres.len(), 3);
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
}
