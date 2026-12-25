//! What is set by hand on one part of a chart: the fill and the outline
//! of Shape Fill and Shape Outline, and the look of its text. The chart
//! keeps what was set ([`Chart::formats`]), which is what a writer puts
//! into that part of its file, and its look ([`Chart::look`]) is changed
//! with it, which is what is drawn.

use super::look::{Lettering, Look, Paint, Painted, SeriesLook, Shade, Stroke, Surface};
use super::{Chart, Part, PlotKind, PlotLines, Series};

/// Pixels to the point.
const PX: f32 = 96. / 72.;

/// How a line is dashed, by the names of Shape Outline's Dashes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dash {
    Solid,
    RoundDot,
    SquareDot,
    Dash,
    DashDot,
    LongDash,
    LongDashDot,
    LongDashDotDot,
}

impl Dash {
    pub const ALL: [Self; 8] = [
        Self::Solid,
        Self::RoundDot,
        Self::SquareDot,
        Self::Dash,
        Self::DashDot,
        Self::LongDash,
        Self::LongDashDot,
        Self::LongDashDotDot,
    ];

    /// DrawingML's name for it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::RoundDot => "sysDot",
            Self::SquareDot => "sysDash",
            Self::Dash => "dash",
            Self::DashDot => "dashDot",
            Self::LongDash => "lgDash",
            Self::LongDashDot => "lgDashDot",
            Self::LongDashDotDot => "lgDashDotDot",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|d| d.name() == name)
    }

    /// A dash and a gap, in widths of the line.
    fn lengths(self) -> Option<(f32, f32)> {
        match self {
            Self::Solid => None,
            Self::RoundDot => Some((1., 1.)),
            Self::SquareDot => Some((3., 1.)),
            Self::LongDash => Some((8., 3.)),
            _ => Some((4., 3.)),
        }
    }
}

/// One thing set on a part.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FormatEdit {
    /// A colour inside it, or no fill.
    Fill(Option<u32>),
    /// The colour of its outline, or no outline.
    Line(Option<u32>),
    /// The outline's weight in points.
    Weight(f32),
    Dash(Dash),
    Bold(bool),
    /// The size of its text in points.
    Size(f32),
    /// The colour of its text.
    Color(u32),
}

/// What is set on a part: nothing of what is `None`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PartFormat {
    /// The part is first put back as the chart's style has it (Reset to
    /// Match Style).
    pub reset: bool,
    pub fill: Option<Option<u32>>,
    pub line: Option<Option<u32>>,
    pub weight: Option<f32>,
    pub dash: Option<Dash>,
    pub bold: Option<bool>,
    pub size: Option<f32>,
    pub color: Option<u32>,
}

impl PartFormat {
    fn set(&mut self, edit: FormatEdit) {
        match edit {
            FormatEdit::Fill(fill) => self.fill = Some(fill),
            FormatEdit::Line(line) => self.line = Some(line),
            FormatEdit::Weight(weight) => self.weight = Some(weight),
            FormatEdit::Dash(dash) => self.dash = Some(dash),
            FormatEdit::Bold(bold) => self.bold = Some(bold),
            FormatEdit::Size(size) => self.size = Some(size),
            FormatEdit::Color(color) => self.color = Some(color),
        }
    }

    /// Each thing it sets.
    fn edits(&self) -> Vec<FormatEdit> {
        [
            self.fill.map(FormatEdit::Fill),
            self.line.map(FormatEdit::Line),
            self.weight.map(FormatEdit::Weight),
            self.dash.map(FormatEdit::Dash),
            self.bold.map(FormatEdit::Bold),
            self.size.map(FormatEdit::Size),
            self.color.map(FormatEdit::Color),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// Whether it says anything of a shape: its fill or its outline.
    pub fn shapes(&self) -> bool {
        self.fill.is_some() || self.line.is_some() || self.weight.is_some() || self.dash.is_some()
    }

    /// Whether it says anything of text.
    pub fn letters(&self) -> bool {
        self.bold.is_some() || self.size.is_some() || self.color.is_some()
    }
}

/// What can be set on a part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Takes {
    pub fill: bool,
    pub line: bool,
    pub text: bool,
}

impl Takes {
    const NONE: Self = Self {
        fill: false,
        line: false,
        text: false,
    };

    fn takes(self, edit: FormatEdit) -> bool {
        match edit {
            FormatEdit::Fill(_) => self.fill,
            FormatEdit::Line(_) | FormatEdit::Weight(_) | FormatEdit::Dash(_) => self.line,
            FormatEdit::Bold(_) | FormatEdit::Size(_) | FormatEdit::Color(_) => self.text,
        }
    }
}

fn fill(surface: &mut Surface, fill: Option<u32>) {
    surface.fill = fill.map_or(Paint::None, |rgb| Paint::Solid(Shade::solid(rgb)));
}

/// `line` after `edit`. A weight or dashes given to no line make one, in
/// black.
fn outline(line: Option<Stroke>, edit: FormatEdit) -> Option<Stroke> {
    let drawn = line.unwrap_or(Stroke::new(0, 0.75 * PX));
    match edit {
        FormatEdit::Line(None) => None,
        FormatEdit::Line(Some(rgb)) => Some(Stroke {
            shade: Shade::solid(rgb),
            ..drawn
        }),
        FormatEdit::Weight(points) => Some(Stroke {
            // As a reader has the width its file gives in EMU.
            width: (points * 12_700.).round() / 9525.,
            ..drawn
        }),
        FormatEdit::Dash(dash) => Some(Stroke {
            dash: dash.lengths(),
            ..drawn
        }),
        _ => line,
    }
}

fn shape(surface: &mut Surface, edit: FormatEdit) {
    match edit {
        FormatEdit::Fill(rgb) => fill(surface, rgb),
        _ => surface.line = outline(surface.line, edit),
    }
}

/// A line that is always there: with no outline it is seen through.
fn rule(stroke: &mut Stroke, edit: FormatEdit) {
    *stroke = outline(Some(*stroke), edit).unwrap_or(Stroke {
        shade: Shade {
            alpha: 0.,
            ..stroke.shade
        },
        ..*stroke
    });
}

fn letters(text: &mut Lettering, edit: FormatEdit) {
    match edit {
        FormatEdit::Bold(bold) => text.bold = bold,
        FormatEdit::Size(points) => text.size = points * 96. / 72.,
        FormatEdit::Color(rgb) => text.color = rgb,
        _ => {}
    }
}

impl Chart {
    /// What can be set on `part` of this chart.
    pub fn part_takes(&self, part: Part) -> Takes {
        // A chart of the kinds Excel 2016 brought is written otherwise.
        if self
            .plots
            .iter()
            .any(|p| matches!(p.kind, PlotKind::Extended(_)))
        {
            return Takes::NONE;
        }
        let (fill, line, text) = match part {
            Part::ChartArea | Part::PlotArea | Part::UpBars | Part::DownBars => (true, true, false),
            Part::Legend | Part::DataLabels(_) => (true, true, true),
            Part::Title | Part::AxisTitle(_) => (false, false, true),
            Part::Axis(_) => (false, true, true),
            Part::Gridlines { .. } | Part::DropLines | Part::HighLowLines => (false, true, false),
            Part::Series(index) => match self.series_at(index) {
                Some((plot, _)) if self.is_lined(&self.plots[plot]) => (false, true, false),
                Some(_) => (true, true, false),
                None => (false, false, false),
            },
            // A point's colour is the one thing kept of it.
            Part::Point { series, .. } => match self.series_at(series) {
                Some((plot, _)) => (!self.is_lined(&self.plots[plot]), false, false),
                None => (false, false, false),
            },
            _ => (false, false, false),
        };
        Takes { fill, line, text }
    }

    /// What was set by hand on `part`.
    pub fn part_format(&self, part: Part) -> Option<&PartFormat> {
        self.formats
            .iter()
            .find(|(p, _)| *p == part)
            .map(|(_, f)| f)
    }

    /// The text of `part` as it is drawn, for a part that has text.
    pub fn part_text(&self, part: Part) -> Option<Lettering> {
        let look = self.look();
        Some(match part {
            Part::Title => look.title,
            Part::Legend => look.legend,
            Part::Axis(n) => look.axes[n % 4].text,
            Part::AxisTitle(n) => look.axes[n % 4].title,
            Part::DataLabels(index) => {
                let (plot, series) = self.series_at(index)?;
                let plot = &self.plots[plot];
                self.label_look(plot, &plot.series[series], usize::MAX).0
            }
            _ => return None,
        })
    }

    /// Sets one thing on `part`; `false` if the part does not take it.
    pub fn format_part(&mut self, part: Part, edit: FormatEdit) -> bool {
        if !self.part_takes(part).takes(edit) {
            return false;
        }
        let mut look = self.look().clone();
        match part {
            Part::ChartArea => shape(&mut look.area, edit),
            Part::PlotArea => shape(&mut look.plot, edit),
            Part::UpBars => shape(&mut look.up, edit),
            Part::DownBars => shape(&mut look.down, edit),
            Part::Legend => {
                shape(&mut look.legend_box, edit);
                letters(&mut look.legend, edit);
            }
            Part::Title => letters(&mut look.title, edit),
            Part::AxisTitle(n) => letters(&mut look.axes[n % 4].title, edit),
            Part::Axis(n) => {
                let axis = &mut look.axes[n % 4];
                axis.line = outline(axis.line, edit);
                letters(&mut axis.text, edit);
            }
            Part::Gridlines { axis, minor: false } => {
                rule(&mut look.axes[axis % 4].gridlines, edit)
            }
            Part::Gridlines { axis, minor: true } => {
                rule(&mut look.axes[axis % 4].minor_gridlines, edit);
            }
            Part::DropLines => rule(&mut look.drop, edit),
            Part::HighLowLines => rule(&mut look.high_low, edit),
            Part::Series(index) => self.format_series(&mut look, index, edit),
            Part::DataLabels(index) => {
                let Some((plot, series)) = self.series_at(index) else {
                    return false;
                };
                let (text, around) = {
                    let plot = &self.plots[plot];
                    self.label_look(plot, &plot.series[series], usize::MAX)
                };
                let entry = self.series_entry(&mut look, plot, series);
                let labels = entry.labels.get_or_insert((text, around));
                letters(&mut labels.0, edit);
                shape(&mut labels.1, edit);
            }
            Part::Point { series, point } => {
                let (Some((plot, at)), FormatEdit::Fill(Some(rgb))) =
                    (self.series_at(series), edit)
                else {
                    return false;
                };
                let fills = &mut self.plots[plot].series[at].point_fills;
                fills.retain(|(i, _)| *i != point);
                fills.push((point, rgb));
                fills.sort_unstable_by_key(|(i, _)| *i);
                // Drawn in its colour alone, as one coloured in Edit Chart.
                look.series
                    .retain(|l| !(l.index == series && l.point == Some(point)));
                return true;
            }
            _ => return false,
        }
        self.painted = Painted::new(look);
        // The fill of a series is the series' own (`Series::fill`), and
        // so are a line's colour and weight: the rest is kept here.
        let own = match (part, edit) {
            (Part::Series(_), FormatEdit::Fill(Some(_))) => true,
            (Part::Series(index), FormatEdit::Line(_) | FormatEdit::Weight(_)) => self
                .series_at(index)
                .is_some_and(|(plot, _)| self.is_lined(&self.plots[plot])),
            _ => false,
        };
        let at = match self.formats.iter().position(|(p, _)| *p == part) {
            Some(at) => at,
            None => {
                self.formats.push((part, PartFormat::default()));
                self.formats.len() - 1
            }
        };
        let format = &mut self.formats[at].1;
        match (own, edit) {
            // No fill set before does not outlive a colour.
            (true, FormatEdit::Fill(_)) => format.fill = None,
            (true, FormatEdit::Line(_)) => format.line = None,
            (true, _) => {}
            (false, _) => format.set(edit),
        }
        if *format == PartFormat::default() {
            self.formats.remove(at);
        }
        true
    }

    /// The look of series `series` of plot `plot` in `look`, as the
    /// series is drawn now, to be changed.
    fn series_entry<'a>(
        &self,
        look: &'a mut Look,
        plot: usize,
        series: usize,
    ) -> &'a mut SeriesLook {
        let p = &self.plots[plot];
        let s = &p.series[series];
        let color = self.drawn_color(p, s);
        let body = self.body(p, s);
        let at = look
            .series
            .iter()
            .position(|l| l.index == s.index && l.point.is_none());
        let at = at.unwrap_or_else(|| {
            look.series.push(SeriesLook {
                index: s.index,
                point: None,
                color: None,
                body: body.clone(),
                marker: None,
                labels: None,
            });
            look.series.len() - 1
        });
        let entry = &mut look.series[at];
        if entry.color != Some(color) {
            entry.color = Some(color);
            entry.body = body;
        }
        entry
    }

    fn format_series(&mut self, look: &mut Look, index: u32, edit: FormatEdit) {
        let Some((plot, at)) = self.series_at(index) else {
            return;
        };
        let lined = self.is_lined(&self.plots[plot]);
        let mut body = self.series_entry(look, plot, at).body.clone();
        {
            let series = &mut self.plots[plot].series[at];
            match edit {
                FormatEdit::Fill(Some(rgb)) => series.fill = Some(rgb),
                // With no fill it has no colour of its own, as a reader
                // has it.
                FormatEdit::Fill(None) => series.fill = None,
                FormatEdit::Line(Some(rgb)) if lined => {
                    series.line = Some(rgb);
                    series.no_line = false;
                }
                FormatEdit::Line(None) if lined => series.no_line = true,
                FormatEdit::Weight(points) if lined => series.line_width = Some(points),
                _ => {}
            }
        }
        shape(&mut body, edit);
        if lined {
            // A line that is turned off keeps its look for when it is
            // turned on.
            body.line = body.line.or(self.series_entry(look, plot, at).body.line);
        }
        let p = &self.plots[plot];
        let color = self.drawn_color(p, &p.series[at]);
        // What a line is filled with is its colour, as a reader has it.
        if lined && matches!(body.fill, Paint::Solid(_)) {
            body.fill = Paint::Solid(Shade::solid(color));
        }
        let entry = self.series_entry(look, plot, at);
        entry.body = body;
        entry.color = Some(color);
    }

    /// Whether the chart has `part` for a format to be kept for: an axis
    /// that is hidden keeps its own, as in Excel's file.
    pub fn has_part(&self, part: Part) -> bool {
        let any = |test: &dyn Fn(&PlotLines) -> bool| self.plots.iter().any(|p| test(&p.lines));
        let axis = |n: usize| self.axes()[n % 4];
        let of =
            |index: u32, test: &dyn Fn(&Series) -> bool| self.series_of(index).is_some_and(test);
        match part {
            Part::ChartArea | Part::PlotArea | Part::Axis(_) => true,
            Part::Title => self.title.is_some() || !self.auto_title_deleted,
            Part::Legend | Part::LegendEntry(_) => self.legend.is_some(),
            Part::AxisTitle(n) => axis(n).title.is_some(),
            Part::Gridlines { axis: n, minor } => {
                if minor {
                    axis(n).minor_gridlines
                } else {
                    axis(n).gridlines
                }
            }
            Part::Series(index) | Part::Point { series: index, .. } => of(index, &|_| true),
            Part::DataLabels(index) => of(index, &|s| s.labels().is_some()),
            Part::DataLabel { series, point } => of(series, &|s| {
                s.labels().is_some_and(|l| !l.hidden.contains(&point))
            }),
            Part::Trendline { series, n } => of(series, &|s| (n as usize) < s.trendlines().len()),
            Part::TrendlineLabel { series, n } => of(series, &|s| {
                let line = s.trendlines().get(n as usize);
                line.is_some_and(|l| l.equation || l.r_squared)
            }),
            Part::ErrorBars { series, along_x } => {
                of(series, &|s| s.error_bars().any(|e| e.along_x == along_x))
            }
            Part::DataTable => self.data_table.is_some(),
            Part::DropLines => any(&|l| l.drop),
            Part::SeriesLines => any(&|l| l.series),
            Part::HighLowLines => any(&|l| l.high_low),
            Part::UpBars | Part::DownBars => any(&|l| l.up_down.is_some()),
        }
    }

    /// Settles what is kept of the parts by hand after the chart was
    /// changed from `was`: what was set on a part it no longer has goes,
    /// so another in its place (a title taken away and added again) does
    /// not take it; and a part it did not have is drawn in Excel's default
    /// look, which is what it is written with, whatever the file had made
    /// of a part it did not have. (Excel's stays dark on a chart area
    /// darkened by hand: `chart-part-formats-more.xlsx`, `DarkTitles`.)
    pub(crate) fn settle_parts(&mut self, was: &Self) {
        let formats = std::mem::take(&mut self.formats);
        self.formats = formats
            .into_iter()
            .filter(|(part, _)| self.has_part(*part))
            .collect();
        let places = std::mem::take(&mut self.places);
        self.places = places
            .into_iter()
            .filter(|(part, _)| self.has_part(*part))
            .collect();
        // Without a style an added part is written bare, for the reader to
        // give a look.
        if self.style.is_none() || !self.painted.is(&was.painted) {
            return;
        }
        let mut parts = vec![
            Part::Title,
            Part::Legend,
            Part::DataTable,
            Part::DropLines,
            Part::HighLowLines,
            Part::UpBars,
        ];
        for axis in 0..4 {
            parts.push(Part::AxisTitle(axis));
            parts.push(Part::Gridlines { axis, minor: false });
            parts.push(Part::Gridlines { axis, minor: true });
        }
        parts.extend(self.all_series().map(|s| Part::DataLabels(s.index)));
        parts.retain(|p| self.has_part(*p) && !was.has_part(*p));
        if parts.is_empty() {
            return;
        }
        let mut look = self.look().clone();
        let plain = Look::default();
        for part in parts {
            match part {
                Part::Title => look.title = plain.title,
                Part::Legend => {
                    look.legend = plain.legend;
                    look.legend_box = plain.legend_box.clone();
                }
                Part::DataTable => look.table = plain.table,
                Part::DropLines => look.drop = plain.drop,
                Part::HighLowLines => look.high_low = plain.high_low,
                Part::UpBars => {
                    look.up = plain.up.clone();
                    look.down = plain.down.clone();
                }
                Part::AxisTitle(n) => look.axes[n].title = plain.axes[n].title,
                Part::Gridlines { axis, minor: false } => {
                    look.axes[axis].gridlines = plain.axes[axis].gridlines;
                }
                Part::Gridlines { axis, minor: true } => {
                    look.axes[axis].minor_gridlines = plain.axes[axis].minor_gridlines;
                }
                Part::DataLabels(index) => {
                    let Some((plot, series)) = self.series_at(index) else {
                        continue;
                    };
                    // Only one whose look the series would not say needs
                    // an entry of its own.
                    look.series
                        .retain(|l| !(l.index == index && l.point.is_some() && l.color.is_none()));
                    for l in look.series.iter_mut().filter(|l| l.index == index) {
                        l.labels = None;
                    }
                    if look.label != plain.label {
                        self.series_entry(&mut look, plot, series).labels =
                            Some((plain.label, Surface::NONE));
                    }
                }
                _ => {}
            }
        }
        self.painted = Painted::new(look);
    }

    /// Draws again what was set by hand on its parts, over a look the
    /// chart was just given (its style's, for another kind of chart): a
    /// part the chart no longer has, or that no longer takes it, loses
    /// what was set.
    pub fn repaint_formats(&mut self) {
        for (part, format) in std::mem::take(&mut self.formats) {
            if format.reset {
                let reset = PartFormat {
                    reset: true,
                    ..PartFormat::default()
                };
                self.formats.push((part, reset));
            }
            for edit in format.edits() {
                self.format_part(part, edit);
            }
        }
    }

    /// `part` as `styled`, this chart in its style, has it: its look, and
    /// what was set on it by hand forgotten (Reset to Match Style).
    pub fn reset_part(&mut self, part: Part, styled: &Chart) {
        let theirs = styled.look();
        let mut look = self.look().clone();
        match part {
            Part::ChartArea => look.area = theirs.area.clone(),
            Part::PlotArea => look.plot = theirs.plot.clone(),
            Part::UpBars => look.up = theirs.up.clone(),
            Part::DownBars => look.down = theirs.down.clone(),
            Part::Legend => {
                look.legend_box = theirs.legend_box.clone();
                look.legend = theirs.legend;
            }
            Part::Title => look.title = theirs.title,
            Part::AxisTitle(n) => look.axes[n % 4].title = theirs.axes[n % 4].title,
            Part::Axis(n) => {
                look.axes[n % 4].line = theirs.axes[n % 4].line;
                look.axes[n % 4].text = theirs.axes[n % 4].text;
            }
            Part::Gridlines { axis, minor: false } => {
                look.axes[axis % 4].gridlines = theirs.axes[axis % 4].gridlines;
            }
            Part::Gridlines { axis, minor: true } => {
                look.axes[axis % 4].minor_gridlines = theirs.axes[axis % 4].minor_gridlines;
            }
            Part::DropLines => look.drop = theirs.drop,
            Part::HighLowLines => look.high_low = theirs.high_low,
            Part::Series(index) | Part::DataLabels(index) => {
                let labels = matches!(part, Part::DataLabels(_));
                let of = |l: &&SeriesLook| l.index == index && l.point.is_none();
                if labels {
                    if let Some(mine) = look.series.iter_mut().find(|l| of(&&**l)) {
                        // As Excel gives a series its labels: a chart in
                        // its style keeps the labels it has.
                        let plain = Lettering {
                            turn: Some(0.),
                            ..theirs.label
                        };
                        mine.labels = Some((plain, Surface::NONE));
                    }
                } else {
                    look.series.retain(|l| l.index != index);
                    look.series
                        .extend(theirs.series.iter().filter(|l| l.index == index).cloned());
                    let from = styled.series_at(index);
                    if let (Some((plot, at)), Some((p, a))) = (self.series_at(index), from) {
                        let lined = self.is_lined(&self.plots[plot]);
                        let theirs = &styled.plots[p].series[a];
                        let series = &mut self.plots[plot].series[at];
                        series.fill = theirs.fill;
                        series.point_fills.clone_from(&theirs.point_fills);
                        // The outline of bars is their look's alone.
                        if lined {
                            series.line = theirs.line;
                            series.no_line = theirs.no_line;
                            series.line_width = theirs.line_width;
                        }
                    }
                }
            }
            Part::Point { series, point } => {
                if let Some((plot, at)) = self.series_at(series) {
                    let fills = &mut self.plots[plot].series[at].point_fills;
                    fills.retain(|(i, _)| *i != point);
                }
                look.series
                    .retain(|l| !(l.index == series && l.point == Some(point)));
                self.painted = Painted::new(look);
                return;
            }
            _ => return,
        }
        self.painted = Painted::new(look);
        self.formats.retain(|(p, _)| *p != part);
        self.formats.push((
            part,
            PartFormat {
                reset: true,
                ..PartFormat::default()
            },
        ));
    }
}
