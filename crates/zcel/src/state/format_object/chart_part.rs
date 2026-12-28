//! What the Format pane shows of the selected part of a chart (Format
//! Data Series, Format Axis), and the changes it makes to it. The titles,
//! the pages, their sections and the order of the controls are those
//! `tools/oracle/windows/chart-format-pane.ps1` reads of Excel's own pane.
//! The first page sets the formats Shape Fill and Shape Outline set, the
//! options page the settings the chart has for its part; what Excel has
//! there and zcel does not is shown and cannot be used.

use std::sync::Arc;

use zcel_core::DrawingId;
use zcel_core::chart::look::{Paint, Stroke, Symbol};
use zcel_core::chart::{
    self, AxisKind, AxisOptions, AxisPart, Cast, Chart, ChartElement, Crossing, Dash, DataLabels,
    ErrorAmount, Fade, FormatEdit, Ink, LabelPos, LabelSide, LegendPos, MarkerEdit, PlotKind,
    TickMark, TrendKind, Trendline, UNITS,
};
use zcel_core::shape::color::{Rgba, ShapeColor};
use zcel_core::shape::effect::{Effects, Shadow};
use zcel_core::shape::{Gradient, GradientWay};
use zcel_io::shapes::{EffectKind, EffectPart, LetterEdit, ShapeEdit, effects_of};

use super::super::GridState;
use super::effects::{effect_section, number_of, presets};
use super::paint::{DASHES, dash_combo, gradient_rows, preset, with_opaque};
use super::{
    Control, FormatMemory, FormatPage, POINT, Part, Row, Section, Unit, Value, What, missing,
    number, row, slider,
};

/// Pixels to the point.
const PX: f32 = 96. / 72.;
/// As far as a number on an axis goes.
const FAR: (f64, f64) = (-1e300, 1e300);

/// A setting of the options page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChartWhat {
    LegendPlace,
    LegendClear,
    OnAxis,
    Overlap,
    Gap,
    Hole,
    SaysSeries,
    SaysCategory,
    SaysValue,
    SaysPercent,
    Separator,
    LabelPlace,
    /// Whether labels say what cells do, and which cells.
    SaysCells,
    LabelCells,
    /// What the label selected says, and to say what the others do again.
    LabelText,
    ResetText,
    /// The number format of an axis, of labels or of a trendline's label:
    /// by its kind, by its code, or that of the cells.
    FormatKind,
    FormatCode,
    FormatLinked,
    Low,
    High,
    Major,
    Minor,
    /// Whether one of those is worked out from the values.
    Auto(Bound),
    Crosses,
    CrossesAt,
    DisplayUnits,
    UnitsLabel,
    Log,
    LogBase,
    Reversed,
    MajorTicks,
    MinorTicks,
    LabelSide,
    TrendKind,
    TrendOrder,
    TrendPeriod,
    TrendNamed,
    TrendName,
    TrendForward,
    TrendBackward,
    TrendCrosses,
    TrendCrossesAt,
    TrendEquation,
    TrendSquared,
    ErrorWay,
    ErrorCap,
    ErrorKind,
    ErrorFixed,
    ErrorPercent,
    ErrorDeviations,
    TableKeys,
    /// What the categories along an axis are taken for.
    AxisType,
    /// How the text of a part is turned.
    TextWay,
    TextAngle,
    /// Of a pie: how far round its first slice starts, and how far the
    /// slices, or the one selected, are pulled out.
    FirstAngle,
    Explosion,
    /// The markers of a line: whether there are any, which, how large, and
    /// their fill and outline.
    Markers,
    MarkerKind,
    MarkerSize,
    MarkerFill,
    MarkerFillColor,
    MarkerFillClear,
    MarkerLine,
    MarkerLineColor,
    MarkerLineClear,
    MarkerWeight,
}

/// What of an axis is a number or worked out from the values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Bound {
    Low,
    High,
    Major,
    Minor,
}

const SEPARATORS: [(&str, &str); 5] = [
    (", (comma)", ", "),
    ("; (semicolon)", "; "),
    (". (period)", ". "),
    ("(New Line)", "\n"),
    ("(space)", " "),
];
const TICKS: [(&str, TickMark); 4] = [
    ("None", TickMark::None),
    ("Inside", TickMark::Inside),
    ("Outside", TickMark::Outside),
    ("Cross", TickMark::Cross),
];
const SIDES: [(&str, LabelSide); 4] = [
    ("Next to Axis", LabelSide::Near),
    ("High", LabelSide::High),
    ("Low", LabelSide::Low),
    ("None", LabelSide::None),
];
/// Excel has a fourth, letters one under another.
const WAYS: [(&str, f32); 3] = [
    ("Horizontal", 0.),
    ("Rotate all text 90°", 90.),
    ("Rotate all text 270°", -90.),
];
/// The names a screen reader is given for the pictures of Excel's list.
const MARKERS: [(&str, Symbol); 9] = [
    ("Square", Symbol::Square),
    ("Diamond", Symbol::Diamond),
    ("Triangle", Symbol::Triangle),
    ("X", Symbol::X),
    ("Star", Symbol::Star),
    ("Short Line", Symbol::Dot),
    ("Long Line", Symbol::Dash),
    ("Circle", Symbol::Circle),
    ("Plus", Symbol::Plus),
];
const LEGENDS: [LegendPos; 4] = [
    LegendPos::Top,
    LegendPos::Bottom,
    LegendPos::Left,
    LegendPos::Right,
];
/// The kinds of number format, each with the one it starts with.
const FORMATS: [(&str, &str); 11] = [
    ("General", "General"),
    ("Number", "#,##0.00"),
    ("Currency", "$#,##0.00"),
    (
        "Accounting",
        r#"_($* #,##0.00_);_($* (#,##0.00);_($* "-"??_);_(@_)"#,
    ),
    ("Date", "m/d/yyyy"),
    ("Time", "h:mm:ss AM/PM"),
    ("Percentage", "0.00%"),
    ("Fraction", "# ?/?"),
    ("Scientific", "0.00E+00"),
    ("Text", "@"),
    ("Special", "00000"),
];

fn place_name(place: LabelPos) -> &'static str {
    match place {
        LabelPos::Center => "Center",
        LabelPos::InsideEnd => "Inside End",
        LabelPos::InsideBase => "Inside Base",
        LabelPos::OutsideEnd => "Outside End",
        LabelPos::BestFit => "Best Fit",
        LabelPos::Left => "Left",
        LabelPos::Right => "Right",
        LabelPos::Above => "Above",
        LabelPos::Below => "Below",
    }
}

fn axis_part(n: usize) -> AxisPart {
    [
        AxisPart::Category,
        AxisPart::Value,
        AxisPart::SecondaryValue,
        AxisPart::SecondaryCategory,
    ][n % 4]
}

/// The axis that crosses axis `n` of [`Chart::axes`].
fn across(n: usize) -> usize {
    [1, 0, 3, 2][n % 4]
}

fn set(what: ChartWhat, label: &'static str, control: Control) -> Row {
    row(What::Chart(what), label, control)
}

fn heading(label: &'static str) -> Row {
    row(What::Words, label, Control::Heading)
}

fn check(what: ChartWhat, label: &'static str, on: bool) -> Row {
    set(what, label, Control::Check(Some(on)))
}

fn radios(what: ChartWhat, label: &'static str, names: &[&'static str], at: Option<usize>) -> Row {
    let names = names.iter().map(|name| (*name, true)).collect();
    set(what, label, Control::Radios(names, at))
}

fn plain(value: Option<f64>, ends: (f64, f64), step: f64) -> Control {
    number(value, Unit::Plain, ends, step)
}

fn names<T: Copy>(list: &[(&'static str, T)]) -> Vec<&'static str> {
    list.iter().map(|(name, _)| *name).collect()
}

/// The controls of a number format: `code` is the one shown, `linked`
/// whether it is that of the cells.
fn number_section(code: &str, linked: bool) -> Section {
    let mut kinds = names(&FORMATS);
    kinds.push("Custom");
    let at = FORMATS.iter().position(|(_, c)| *c == code);
    let mut rows = vec![
        set(
            ChartWhat::FormatKind,
            "Category",
            Control::Combo(kinds, Some(at.unwrap_or(FORMATS.len()))),
        ),
        set(
            ChartWhat::FormatCode,
            "Format Code",
            Control::Edit(code.to_owned()),
        ),
    ];
    rows.push(check(ChartWhat::FormatLinked, "Linked to source", linked));
    Section {
        title: "Number",
        rows,
    }
}

/// How a title, labels or an axis' text sit, which zcel does not change.
fn alignment(chart: &Chart, part: chart::Part) -> Vec<Section> {
    let turn = chart.part_text(part).map(|text| {
        // The titles beside a plot run up it.
        let upright = matches!(part, chart::Part::AxisTitle(_)) && !chart.lies_level(part);
        text.turn.unwrap_or(if upright { -90. } else { 0. })
    });
    let turn = f64::from(turn.unwrap_or(0.));
    let takes = chart.part_takes(part).turn;
    let mut rows = missing(&[(
        "Vertical alignment",
        Control::Combo(vec!["Middle Centered"], Some(0)),
    )]);
    rows.push(
        set(
            ChartWhat::TextWay,
            "Text direction",
            Control::Combo(
                names(&WAYS),
                WAYS.iter().position(|(_, way)| f64::from(*way) == turn),
            ),
        )
        .enabled(takes),
    );
    rows.push(
        set(
            ChartWhat::TextAngle,
            "Custom angle",
            number(Some(turn), Unit::Degrees, (-90., 90.), 1.),
        )
        .enabled(takes),
    );
    vec![Section {
        title: "Alignment",
        rows,
    }]
}

/// The presets of a kind of effect a part of a chart is drawn with: no
/// shadows inside it, nor any of another size or slant.
fn plain_presets(kind: EffectKind) -> Vec<(&'static str, Effects)> {
    let plain = |e: &Effects| {
        let cast = e.shadow.as_ref();
        e.glow.is_some() || cast.is_some_and(|s| s.scale == (1., 1.) && s.skew == (0., 0.))
    };
    let looks = presets(kind, false).into_iter();
    looks
        .map(|look| (look.name, effects_of(&look)))
        .filter(|(_, e)| plain(e))
        .collect()
}

/// The section of the shadow or the glow of a part that has `now`.
fn part_effect_section(kind: EffectKind, now: &Effects) -> Section {
    let mut section = effect_section(kind, std::slice::from_ref(now), false);
    let looks = plain_presets(kind);
    let same = |e: &Effects| {
        let numbers = [
            EffectPart::Transparency,
            EffectPart::Size,
            EffectPart::Blur,
            EffectPart::Angle,
            EffectPart::Distance,
        ];
        let near = |part| {
            let (a, b) = (number_of(e, kind, part), number_of(now, kind, part));
            (a - b).abs() < 0.6
        };
        let color = |e: &Effects| match kind {
            EffectKind::Shadow => e.shadow.as_ref().map(|s| s.color.base),
            _ => e.glow.as_ref().map(|g| g.1.base),
        };
        color(e) == color(now) && numbers.into_iter().all(near)
    };
    let none = now.shadow.is_none() && kind == EffectKind::Shadow
        || now.glow.is_none() && kind == EffectKind::Glow;
    let at = match none {
        true => Some(0),
        false => looks.iter().position(|(_, e)| same(e)).map(|n| n + 1),
    };
    let first = match kind {
        EffectKind::Shadow => "No Shadow",
        _ => "No Glow",
    };
    for row in &mut section.rows {
        if row.what == What::EffectPreset(kind) {
            let names = std::iter::once(first).chain(looks.iter().map(|l| l.0));
            row.control = Control::Combo(names.collect(), at);
        }
        if row.what == What::Effect(EffectKind::Shadow, EffectPart::Size) {
            row.enabled = false;
        }
    }
    section
}

/// What a part is called in the pane's title and in the name of the list
/// of its pages.
fn called(part: chart::Part) -> (&'static str, &'static str) {
    use chart::Part as P;
    match part {
        P::ChartArea => ("Format Chart Area", "Chart Options"),
        P::PlotArea => ("Format Plot Area", "Plot Area Options"),
        P::Title => ("Format Chart Title", "Title Options"),
        P::AxisTitle(_) => ("Format Axis Title", "Title Options"),
        P::Legend => ("Format Legend", "Legend Options"),
        P::LegendEntry(_) => ("Format Legend Entry", "Legend Entry Options"),
        P::Axis(_) => ("Format Axis", "Axis Options"),
        P::Gridlines { minor: false, .. } => ("Format Major Gridlines", "Major Gridline Options"),
        P::Gridlines { minor: true, .. } => ("Format Minor Gridlines", "Minor Gridline Options"),
        P::Series(_) => ("Format Data Series", "Series Options"),
        P::Point { .. } => ("Format Data Point", "Series Options"),
        P::DataLabels(_) => ("Format Data Labels", "Label Options"),
        P::DataLabel { .. } => ("Format Data Label", "Label Options"),
        P::Trendline { .. } => ("Format Trendline", "Trendline Options"),
        P::TrendlineLabel { .. } => ("Format Trendline Label", "Label Options"),
        P::ErrorBars { .. } => ("Format Error Bars", "Error Bar Options"),
        P::DataTable => ("Format Data Table", "Table Options"),
        P::DropLines => ("Format Drop Lines", "Drop Line Options"),
        P::HighLowLines => ("Format High-Low Lines", "High-Low Line Options"),
        P::UpBars => ("Format Up Bars", "Up Bar Options"),
        P::DownBars => ("Format Down Bars", "Down Bar Options"),
        P::SeriesLines => ("Format Series Lines", "Series Line Options"),
    }
}

/// Whether the part is a line and nothing else, whose section is called
/// Line and not Border.
fn is_rule(chart: &Chart, part: chart::Part) -> bool {
    use chart::Part as P;
    match part {
        P::Gridlines { .. }
        | P::DropLines
        | P::HighLowLines
        | P::SeriesLines
        | P::Trendline { .. }
        | P::ErrorBars { .. } => true,
        P::Series(index) | P::Point { series: index, .. } => chart
            .series_at(index)
            .is_some_and(|(plot, _)| chart.is_lined(&chart.plots[plot])),
        _ => false,
    }
}

impl GridState {
    fn part_shown(&self) -> Option<(DrawingId, Arc<Chart>, chart::Part)> {
        self.part_to_format()
    }

    /// The pane's title for the selected part of a chart.
    pub(super) fn part_title(&self) -> Option<&'static str> {
        self.part_shown().map(|(_, _, part)| called(part).0)
    }

    /// The name of the pane's list of pages that are not its text's.
    pub fn format_options(&self) -> &'static str {
        self.part_shown()
            .map_or("Shape Options", |(_, _, part)| called(part).1)
    }

    /// What a page is called, that of a part's options after the part.
    pub fn format_page_title(&self, page: FormatPage) -> &'static str {
        match page {
            FormatPage::Options => self.format_options(),
            _ => page.title(),
        }
    }

    /// The pages of the pane for the selected part of a chart; `None` when
    /// something else is selected.
    pub(super) fn part_pages(&self, text: bool) -> Option<Vec<FormatPage>> {
        use chart::Part as P;
        let (_, chart, part) = self.part_shown()?;
        if text {
            return Some(match chart.part_takes(part).text {
                true => vec![
                    FormatPage::TextFill,
                    FormatPage::TextEffects,
                    FormatPage::TextBox,
                ],
                false => Vec::new(),
            });
        }
        let mut pages = vec![FormatPage::FillLine, FormatPage::Effects];
        if matches!(
            part,
            P::ChartArea
                | P::Title
                | P::AxisTitle(_)
                | P::Axis(_)
                | P::DataLabels(_)
                | P::DataLabel { .. }
                | P::TrendlineLabel { .. }
        ) {
            pages.push(FormatPage::Size);
        }
        if matches!(
            part,
            P::Legend
                | P::Axis(_)
                | P::Series(_)
                | P::Point { .. }
                | P::DataLabels(_)
                | P::DataLabel { .. }
                | P::Trendline { .. }
                | P::TrendlineLabel { .. }
                | P::ErrorBars { .. }
                | P::DataTable
        ) {
            pages.push(FormatPage::Options);
        }
        Some(pages)
    }

    /// What `page` shows of the selected part of a chart; `None` for what
    /// the page of any object shows.
    pub(super) fn part_sections(
        &self,
        page: FormatPage,
        memory: &FormatMemory,
    ) -> Option<Vec<Section>> {
        let (_, chart, part) = self.part_shown()?;
        let off = |mut sections: Vec<Section>| {
            for row in sections.iter_mut().flat_map(|s| &mut s.rows) {
                row.enabled = false;
            }
            sections
        };
        Some(match page {
            FormatPage::FillLine => self.part_fill_line(&chart, part, memory),
            FormatPage::Effects => {
                let mut sections = off(self.effect_sections());
                if chart.part_takes(part).effects {
                    let now = self.part_effects(&chart, part);
                    let own = [EffectKind::Shadow, EffectKind::Glow]
                        .map(|kind| part_effect_section(kind, &now));
                    for section in own {
                        if let Some(at) = sections.iter().position(|s| s.title == section.title) {
                            sections[at] = section;
                        }
                    }
                }
                let kept: &[&str] = match part {
                    chart::Part::Legend => &["Shadow", "Glow", "Soft Edges"],
                    _ => &["Shadow", "Glow", "Soft Edges", "3-D Format"],
                };
                sections.retain(|s| kept.contains(&s.title));
                sections
            }
            // The chart's own size.
            FormatPage::Size if part == chart::Part::ChartArea => return None,
            FormatPage::Size => alignment(&chart, part),
            FormatPage::TextFill => self.part_text_fill(&chart, part),
            FormatPage::TextEffects => off(self.text_effect_sections()),
            FormatPage::TextBox => off(vec![self.text_box_section()]),
            FormatPage::Options => {
                let sections = self.part_options(&chart, part);
                // The kinds Excel 2016 brought keep these elsewhere.
                match chart
                    .plots
                    .iter()
                    .any(|p| matches!(p.kind, PlotKind::Extended(_)))
                {
                    true => off(sections),
                    false => sections,
                }
            }
            FormatPage::Picture => return None,
        })
    }

    /// The colour set by hand on a part, as it was picked, or the one
    /// drawn.
    fn picked(&self, chart: &Chart, part: chart::Part, what: Part, drawn: u32) -> ShapeColor {
        let ink = chart.part_format(part).and_then(|f| match what {
            Part::Fill => f.fill.as_ref()?.as_ref(),
            Part::Line | Part::TextLine => f.line.as_ref()?.as_ref(),
            Part::TextFill => f.color.as_ref(),
        });
        ink.filter(|ink| ink.rgb == drawn)
            .and_then(|ink| ink.theme.clone())
            .or_else(|| {
                // That of a series' place is an accent of the theme.
                let chart::Part::Series(index) = part else {
                    return None;
                };
                let of = chart.accents.iter().position(|a| *a == drawn)?;
                let own = drawn == chart.automatic_color(index);
                own.then(|| ShapeColor::theme(4 + of as u8))
            })
            .unwrap_or_else(|| ShapeColor::rgb(drawn))
    }

    /// The gradient a part is filled with, its colours by their names in
    /// the theme where they were picked there or are its accents.
    fn part_gradient(&self, chart: &Chart, part: chart::Part) -> Option<Gradient> {
        let (stops, way) = match chart.part_surface(part)?.fill {
            Paint::Linear { angle, stops } => {
                let way = GradientWay::Linear {
                    angle: f64::from(angle),
                    scaled: true,
                };
                (stops, way)
            }
            Paint::Radial {
                center,
                square,
                stops,
            } => {
                let (x, y) = (f64::from(center.0), f64::from(center.1));
                let focus = [x, y, x, y];
                let way = match square {
                    true => GradientWay::Rect(focus),
                    false => GradientWay::Circle(focus),
                };
                (stops, way)
            }
            _ => return None,
        };
        let set = chart.part_format(part).and_then(|f| f.gradient.as_ref());
        if let Some(fade) = set {
            return Some(fade.gradient.clone());
        }
        let color = |shade: &chart::look::Shade| {
            let accent = chart.accents.iter().position(|a| *a == shade.rgb);
            let color = accent.map_or(ShapeColor::rgb(shade.rgb), |n| {
                ShapeColor::theme(4 + n as u8)
            });
            with_opaque(&color, f64::from(shade.alpha))
        };
        Some(Gradient {
            stops: stops
                .iter()
                .map(|(at, shade)| (f64::from(*at), color(shade)))
                .collect(),
            way,
            turns: true,
        })
    }

    fn part_fill_line(
        &self,
        chart: &Chart,
        part: chart::Part,
        memory: &FormatMemory,
    ) -> Vec<Section> {
        let takes = chart.part_takes(part);
        let surface = chart.part_surface(part);
        let mut sections = Vec::new();
        let rule = is_rule(chart, part);
        if !rule {
            let fill = surface.as_ref().map(|s| &s.fill);
            let automatic = match part {
                chart::Part::Series(index) => {
                    let set = chart.part_format(part).is_some_and(|f| f.fill.is_some());
                    Some(
                        !set && chart.series_of(index).is_some_and(|s| {
                            s.fill
                                .is_none_or(|fill| fill == chart.automatic_color(index))
                        }),
                    )
                }
                _ => None,
            };
            let chosen = match fill {
                Some(Paint::Solid(_)) if automatic == Some(true) => 5,
                None | Some(Paint::None) => 0,
                Some(Paint::Solid(_)) => 1,
                Some(Paint::Pattern { .. }) => 4,
                Some(Paint::Linear { .. } | Paint::Radial { .. }) => 2,
            };
            let ways = [
                ("No fill", true),
                ("Solid fill", true),
                ("Gradient fill", true),
                ("Picture or texture fill", false),
                ("Pattern fill", chosen == 4),
                ("Automatic", automatic.is_some()),
            ];
            let mut rows = vec![
                row(
                    What::Paint(Part::Fill),
                    "Fill",
                    Control::Radios(ways.into(), Some(chosen)),
                )
                .enabled(takes.fill),
            ];
            if let (1 | 5, Some(Paint::Solid(shade))) = (chosen, fill) {
                let color = self.picked(chart, part, Part::Fill, shade.rgb);
                rows.push(
                    row(
                        What::Color(Part::Fill),
                        "Fill Color",
                        Control::Color(Some(color)),
                    )
                    .enabled(takes.fill),
                );
                let what = What::Transparency(Part::Fill);
                rows.push(clear(what, shade.alpha).enabled(takes.fill));
            }
            if let (2, Some(gradient)) = (chosen, self.part_gradient(chart, part)) {
                let mut more = gradient_rows(Part::Fill, &gradient, memory);
                more.iter_mut().for_each(|row| row.enabled &= takes.fill);
                rows.extend(more);
            }
            sections.push(Section {
                title: "Fill",
                rows,
            });
        }
        let line = surface.and_then(|s| s.line);
        let title = match rule || matches!(part, chart::Part::Axis(_)) {
            true => "Line",
            false => "Border",
        };
        let ways = [
            ("No line", true),
            ("Solid line", true),
            ("Gradient line", false),
            ("Automatic", false),
        ];
        let chosen = usize::from(line.is_some());
        let mut rows = vec![
            row(
                What::Paint(Part::Line),
                "Line",
                Control::Radios(ways.into(), Some(chosen)),
            )
            .enabled(takes.line),
        ];
        if let Some(line) = line {
            let color = self.picked(chart, part, Part::Line, line.shade.rgb);
            rows.push(
                row(
                    What::Color(Part::Line),
                    "Outline color",
                    Control::Color(Some(color)),
                )
                .enabled(takes.line),
            );
            let what = What::Transparency(Part::Line);
            rows.push(clear(what, line.shade.alpha).enabled(takes.line));
            rows.extend(line_rows(&line, takes.line));
        }
        sections.push(Section { title, rows });
        if takes.marker {
            sections.extend(self.marker_sections(chart, part));
        }
        sections
    }

    /// The colour of the markers of a series, their fill's or their
    /// outline's, as it was picked.
    fn marker_color(&self, chart: &Chart, index: u32, fill: bool, drawn: u32) -> ShapeColor {
        let part = chart::Part::Series(index);
        let set = chart.part_format(part).map(|f| &f.marker);
        let ink = set.and_then(|m| match fill {
            true => m.fill.as_ref()?.as_ref(),
            false => m.line.as_ref()?.as_ref(),
        });
        ink.filter(|ink| ink.rgb == drawn)
            .and_then(|ink| ink.theme.clone())
            .or_else(|| {
                let own = drawn == chart.automatic_color(index);
                let of = chart.accents.iter().position(|a| own && *a == drawn)?;
                Some(ShapeColor::theme(4 + of as u8))
            })
            .unwrap_or_else(|| ShapeColor::rgb(drawn))
    }

    /// What Excel has behind the Marker tab beside Line.
    fn marker_sections(&self, chart: &Chart, part: chart::Part) -> Vec<Section> {
        let Some(index) = part.series() else {
            return Vec::new();
        };
        let marker = chart.markers_of(index);
        // Whether they were chosen or are those of the style the file
        // does not say.
        let ways = [("Automatic", false), ("None", true), ("Built-in", true)];
        let at = if marker.is_some() { 2 } else { 1 };
        let mut rows = vec![set(
            ChartWhat::Markers,
            "Marker Options",
            Control::Radios(ways.into(), Some(at)),
        )];
        let Some((symbol, size, surface)) = marker else {
            return vec![Section {
                title: "Marker Options",
                rows,
            }];
        };
        let at = MARKERS.iter().position(|(_, s)| *s == symbol);
        let points = f64::from(size / PX).round();
        rows.extend([
            set(
                ChartWhat::MarkerKind,
                "Type",
                Control::Combo(names(&MARKERS), at),
            ),
            set(
                ChartWhat::MarkerSize,
                "Size",
                number(Some(points), Unit::Count, (2., 72.), 1.),
            ),
        ]);
        let mut fill = Vec::new();
        let chosen = match surface.fill {
            Paint::None => 0,
            Paint::Solid(_) => 1,
            _ => 2,
        };
        let ways = [
            ("No fill", true),
            ("Solid fill", true),
            ("Gradient fill", false),
        ];
        fill.push(set(
            ChartWhat::MarkerFill,
            "Marker Fill",
            Control::Radios(ways.into(), Some(chosen)),
        ));
        if let Paint::Solid(shade) = surface.fill {
            let color = self.marker_color(chart, index, true, shade.rgb);
            fill.push(set(
                ChartWhat::MarkerFillColor,
                "Fill Color",
                Control::Color(Some(color)),
            ));
            fill.push(clear(What::Chart(ChartWhat::MarkerFillClear), shade.alpha));
        }
        let mut border = Vec::new();
        let ways = [("No line", true), ("Solid line", true)];
        border.push(set(
            ChartWhat::MarkerLine,
            "Marker Border",
            Control::Radios(ways.into(), Some(usize::from(surface.line.is_some()))),
        ));
        if let Some(line) = surface.line {
            let color = self.marker_color(chart, index, false, line.shade.rgb);
            border.push(set(
                ChartWhat::MarkerLineColor,
                "Outline color",
                Control::Color(Some(color)),
            ));
            let what = What::Chart(ChartWhat::MarkerLineClear);
            border.push(clear(what, line.shade.alpha));
            let points = f64::from((line.width / PX * 100.).round() / 100.);
            border.push(set(
                ChartWhat::MarkerWeight,
                "Width",
                number(Some(points), Unit::Points, (0., 1584.), 0.25),
            ));
        }
        vec![
            Section {
                title: "Marker Options",
                rows,
            },
            Section {
                title: "Marker Fill",
                rows: fill,
            },
            Section {
                title: "Marker Border",
                rows: border,
            },
        ]
    }

    /// What a control of the markers sets on those of the series of
    /// `index`; `None` for the controls of something else.
    fn marker_edit(
        &self,
        chart: &Chart,
        index: u32,
        what: ChartWhat,
        value: &Value,
    ) -> Option<MarkerEdit> {
        let now = chart.markers_of(index);
        let fill = now.as_ref().and_then(|m| match m.2.fill {
            Paint::Solid(shade) => Some(shade),
            _ => None,
        });
        let line = now.as_ref().and_then(|m| m.2.line).map(|l| l.shade);
        let own = || chart::Part::Series(index);
        let drawn = || {
            let line = chart.part_surface(own()).and_then(|s| s.line);
            line.map_or(chart.automatic_color(index), |l| l.shade.rgb)
        };
        let picked = |of_fill: bool, rgb: u32| self.marker_color(chart, index, of_fill, rgb);
        let ink = |color: ShapeColor| Some(self.ink(&color));
        let seen = |now: Option<chart::look::Shade>| now.map_or(1., |s| f64::from(s.alpha));
        Some(match (what, value) {
            (ChartWhat::Markers, Value::Choice(1)) => MarkerEdit::None,
            (ChartWhat::Markers, Value::Choice(2)) if now.is_none() => {
                MarkerEdit::Kind(Symbol::Circle)
            }
            (ChartWhat::MarkerKind, Value::Choice(to)) => MarkerEdit::Kind(MARKERS.get(*to)?.1),
            (ChartWhat::MarkerSize, Value::Number(v)) => MarkerEdit::Size(*v as f32),
            (ChartWhat::MarkerFill, Value::Choice(0)) => MarkerEdit::Fill(None),
            (ChartWhat::MarkerFill, Value::Choice(1)) if fill.is_none() => {
                MarkerEdit::Fill(ink(picked(true, drawn())))
            }
            (ChartWhat::MarkerFillColor, Value::Color(c)) => {
                MarkerEdit::Fill(ink(with_opaque(c, seen(fill))))
            }
            (ChartWhat::MarkerFillClear, Value::Number(v)) => {
                MarkerEdit::Fill(ink(cleared(&picked(true, fill?.rgb), *v)))
            }
            (ChartWhat::MarkerLine, Value::Choice(0)) => MarkerEdit::Line(None),
            (ChartWhat::MarkerLine, Value::Choice(1)) if line.is_none() => {
                MarkerEdit::Line(ink(picked(false, drawn())))
            }
            (ChartWhat::MarkerLineColor, Value::Color(c)) => {
                MarkerEdit::Line(ink(with_opaque(c, seen(line))))
            }
            (ChartWhat::MarkerLineClear, Value::Number(v)) => {
                MarkerEdit::Line(ink(cleared(&picked(false, line?.rgb), *v)))
            }
            (ChartWhat::MarkerWeight, Value::Number(v)) => MarkerEdit::Weight(*v as f32),
            _ => return None,
        })
    }

    fn part_text_fill(&self, chart: &Chart, part: chart::Part) -> Vec<Section> {
        let mut fill = Vec::new();
        if let Some(text) = chart.part_text(part) {
            let ways = [
                ("No fill", false),
                ("Solid fill", true),
                ("Gradient fill", false),
                ("Picture or texture fill", false),
                ("Pattern fill", false),
            ];
            fill.push(row(
                What::Paint(Part::TextFill),
                "Fill",
                Control::Radios(ways.into(), Some(1)),
            ));
            let color = self.picked(chart, part, Part::TextFill, text.color);
            fill.push(row(
                What::Color(Part::TextFill),
                "Fill Color",
                Control::Color(Some(color)),
            ));
            fill.push(clear(What::Words, 1.).enabled(false));
        }
        let ways = [
            ("No line", false),
            ("Solid line", false),
            ("Gradient line", false),
        ];
        vec![
            Section {
                title: "Text Fill",
                rows: fill,
            },
            Section {
                title: "Text Outline",
                rows: missing(&[("Line", Control::Radios(ways.into(), Some(0)))]),
            },
        ]
    }

    fn part_options(&self, chart: &Chart, part: chart::Part) -> Vec<Section> {
        use chart::Part as P;
        match part {
            P::Legend => vec![legend_section(chart)],
            P::Series(index) | P::Point { series: index, .. } => {
                vec![series_section(chart, index, part.point())]
            }
            P::DataLabels(index) => self.label_sections(chart, index, None),
            P::DataLabel { series, point } => self.label_sections(chart, series, Some(point)),
            P::Axis(n) => self.axis_sections(chart, n % 4),
            P::Trendline { series, n } => trendline(chart, series, n)
                .map(|t| trend_section(&self.series_name(chart, series), t))
                .into_iter()
                .collect(),
            P::TrendlineLabel { series, n } => {
                let code = trendline(chart, series, n).and_then(|t| t.format.as_deref());
                let mut section = number_section(code.unwrap_or("General"), false);
                // There is no cell it could be that of.
                for row in &mut section.rows {
                    row.enabled = row.what != What::Chart(ChartWhat::FormatLinked);
                }
                vec![section]
            }
            P::ErrorBars { series, along_x } => {
                error_section(chart, series, along_x).into_iter().collect()
            }
            P::DataTable => {
                let mut rows = vec![heading("Table Borders")];
                rows.extend(missing(&[
                    ("Horizontal", Control::Check(Some(true))),
                    ("Vertical", Control::Check(Some(true))),
                    ("Outline", Control::Check(Some(true))),
                ]));
                rows.push(check(
                    ChartWhat::TableKeys,
                    "Show legend keys",
                    chart.data_table.is_some_and(|t| t.keys),
                ));
                vec![Section {
                    title: "Data Table Options",
                    rows,
                }]
            }
            _ => Vec::new(),
        }
    }

    /// The name of the series of `index`, as the chart shows it.
    fn series_name(&self, chart: &Chart, index: u32) -> String {
        let data = self.book.chart_data(self.sheet, chart);
        chart
            .series_at(index)
            .and_then(|(plot, at)| data.plots.get(plot)?.get(at))
            .map(|d| d.name.clone())
            .unwrap_or_default()
    }

    /// The number format of the cells the series of `index`, or the first
    /// one on the axes `secondary`, reads.
    fn source_format(&self, chart: &Chart, index: Option<u32>, secondary: bool) -> String {
        let data = self.book.chart_data(self.sheet, chart);
        let plots = chart.plots.iter().zip(&data.plots);
        let format = plots
            .filter(|(p, _)| index.is_some() || p.secondary == secondary)
            .flat_map(|(p, d)| p.series.iter().zip(d))
            .filter(|(s, _)| index.is_none_or(|i| s.index == i))
            .find_map(|(_, d)| d.format.as_ref());
        format.map_or_else(|| "General".to_owned(), |f| f.code().to_owned())
    }

    /// Of the labels of a series, or of the one of `point`.
    fn label_sections(&self, chart: &Chart, index: u32, point: Option<u32>) -> Vec<Section> {
        let Some(labels) = chart.series_of(index).and_then(|s| s.labels()) else {
            return Vec::new();
        };
        let pie = chart
            .series_at(index)
            .is_some_and(|(p, _)| matches!(chart.plots[p].kind, PlotKind::Pie { .. }));
        let mut rows = vec![heading("Label Contains")];
        if let Some(point) = point {
            // Typed on the chart itself in Excel.
            let data = self.book.chart_data(self.sheet, chart);
            let says = chart.label_says(&data, index, point).unwrap_or_default();
            rows.push(set(ChartWhat::LabelText, "Label Text", Control::Edit(says)));
        } else {
            // Excel asks for the cells in a dialog when it is ticked.
            let cells = labels.cells.as_ref();
            rows.push(
                check(
                    ChartWhat::SaysCells,
                    "Value From Cells",
                    labels.from_cells && cells.is_some(),
                )
                .enabled(cells.is_some()),
            );
            rows.push(set(
                ChartWhat::LabelCells,
                "Select Data Label Range",
                Control::Edit(cells.map(chart::Source::input).unwrap_or_default()),
            ));
        }
        rows.extend([
            check(ChartWhat::SaysSeries, "Series Name", labels.series),
            check(ChartWhat::SaysCategory, "Category Name", labels.category),
            check(ChartWhat::SaysValue, "Value", labels.value),
        ]);
        if pie {
            rows.push(check(ChartWhat::SaysPercent, "Percentage", labels.percent));
        }
        rows.extend(missing(&[
            ("Show Leader Lines", Control::Check(Some(true))),
            ("Legend key", Control::Check(Some(false))),
        ]));
        let own = labels
            .separator
            .as_deref()
            .unwrap_or(if pie { "\n" } else { ", " });
        rows.push(set(
            ChartWhat::Separator,
            "Separator",
            Control::Combo(
                names(&SEPARATORS),
                SEPARATORS.iter().position(|(_, s)| *s == own),
            ),
        ));
        let own = match point {
            Some(point) => chart::of_point(&labels.own, point).is_some(),
            None => !labels.own.is_empty(),
        };
        rows.push(set(ChartWhat::ResetText, "Reset Label Text", Control::Button).enabled(own));
        let (places, at) = chart.label_places(index);
        if !places.is_empty() {
            let named: Vec<&'static str> = places.iter().map(|p| place_name(*p)).collect();
            rows.push(heading("Label Position"));
            rows.push(radios(
                ChartWhat::LabelPlace,
                "Label Position",
                &named,
                at.and_then(|at| places.iter().position(|p| *p == at)),
            ));
        }
        let code = labels
            .format
            .clone()
            .unwrap_or_else(|| self.source_format(chart, Some(index), false));
        let mut sections = vec![
            Section {
                title: "Label Options",
                rows,
            },
            number_section(&code, labels.format.is_none()),
        ];
        if point.is_some() {
            // What else a label says is said of all of its series.
            for row in sections.iter_mut().flat_map(|s| &mut s.rows) {
                row.enabled &= matches!(
                    row.what,
                    What::Chart(ChartWhat::LabelText | ChartWhat::ResetText)
                );
            }
        }
        sections
    }

    fn axis_sections(&self, chart: &Chart, n: usize) -> Vec<Section> {
        let axis = chart.axes()[n];
        let other = chart.axes()[across(n)];
        let scatter = chart.plots.first().is_some_and(|p| p.kind.has_x_values());
        let values = matches!(n, 1 | 2) || scatter;
        // A value axis lies level where the bars do.
        let level = chart.plots.iter().any(|p| {
            matches!(
                p.kind,
                PlotKind::Bar {
                    horizontal: true,
                    ..
                }
            )
        });
        let level = matches!(n, 1 | 2) == level;
        let crossing = match level {
            true => "Vertical axis crosses",
            false => "Horizontal axis crosses",
        };
        let at = match other.crosses {
            Crossing::Auto => Some(0),
            Crossing::At(_) => Some(1),
            Crossing::Max => Some(2),
            Crossing::Min => None,
        };
        let point = match other.crosses {
            Crossing::At(v) => Some(v),
            _ => Some(if values { 0. } else { 1. }),
        };
        let ticks = |marks: Option<TickMark>| {
            let marks = marks.unwrap_or(TickMark::None);
            let at = TICKS.iter().position(|(_, t)| *t == marks);
            Control::Combo(names(&TICKS), at)
        };
        let mut options;
        let mut marks = Vec::new();
        let mut labels = Vec::new();
        if values {
            options = self.bound_rows(axis, n);
            options.push(radios(
                ChartWhat::Crosses,
                crossing,
                &["Automatic", "Axis value", "Maximum axis value"],
                at,
            ));
            options.push(set(
                ChartWhat::CrossesAt,
                "Axis value",
                plain(point, FAR, 1.),
            ));
            let mut units = vec!["None"];
            units.extend(UNITS.iter().map(|(_, name, _)| *name));
            let counted = match axis.counted_in() {
                None => Some(0),
                Some(of) => UNITS.iter().position(|u| u.2 == of).map(|i| i + 1),
            };
            options.extend([
                set(
                    ChartWhat::DisplayUnits,
                    "Display units",
                    Control::Combo(units, counted),
                ),
                check(
                    ChartWhat::UnitsLabel,
                    "Show display units label on chart",
                    axis.counted_in().is_some() && axis.units_label,
                )
                .enabled(axis.counted_in().is_some()),
                check(ChartWhat::Log, "Logarithmic scale", axis.log.is_some()),
                set(
                    ChartWhat::LogBase,
                    "Base",
                    plain(Some(axis.log.unwrap_or(10.)), (2., 1000.), 1.),
                )
                .enabled(axis.log.is_some()),
                check(
                    ChartWhat::Reversed,
                    "Values in reverse order",
                    axis.reversed,
                ),
            ]);
        } else {
            options = Vec::new();
            options.push(
                radios(
                    ChartWhat::AxisType,
                    "Axis Type",
                    &[
                        "Automatically select based on data",
                        "Text axis",
                        "Date axis",
                    ],
                    match axis.kind {
                        AxisKind::Auto => Some(0),
                        AxisKind::Text => Some(1),
                        AxisKind::Date => Some(2),
                    },
                )
                .enabled(chart.has_axes() && chart.pivot.is_none() && n == 0),
            );
            options.push(radios(
                ChartWhat::Crosses,
                crossing,
                &["Automatic", "At category number", "At maximum category"],
                at,
            ));
            options.push(set(
                ChartWhat::CrossesAt,
                "At category number",
                number(point, Unit::Count, (1., 31_999.), 1.),
            ));
            let places = [("On tick marks", false), ("Between tick marks", false)];
            let area = chart
                .plots
                .iter()
                .all(|p| matches!(p.kind, PlotKind::Area { .. }));
            options.extend(missing(&[(
                "Axis position",
                Control::Radios(places.into(), Some(usize::from(!area))),
            )]));
            options.push(check(
                ChartWhat::Reversed,
                "Categories in reverse order",
                axis.reversed,
            ));
            marks.extend(missing(&[(
                "Interval between marks",
                number(Some(1.), Unit::Count, (1., 31_999.), 1.),
            )]));
            let ways = [("Automatic", false), ("Specify interval unit", false)];
            labels.extend(missing(&[
                (
                    "Interval between labels",
                    Control::Radios(ways.into(), Some(0)),
                ),
                (
                    "Distance from axis",
                    number(Some(100.), Unit::Count, (0., 1000.), 1.),
                ),
            ]));
        }
        marks.extend([
            set(ChartWhat::MajorTicks, "Major type", ticks(axis.ticks)),
            set(ChartWhat::MinorTicks, "Minor type", ticks(axis.minor_ticks)),
        ]);
        labels.push(set(
            ChartWhat::LabelSide,
            "Label Position",
            Control::Combo(
                names(&SIDES),
                SIDES.iter().position(|(_, s)| *s == axis.labels),
            ),
        ));
        let code = match (&axis.format, values) {
            (Some(code), _) => code.clone(),
            (None, true) => self.source_format(chart, None, n >= 2),
            (None, false) => "General".to_owned(),
        };
        vec![
            Section {
                title: "Axis Options",
                rows: options,
            },
            Section {
                title: "Tick Marks",
                rows: marks,
            },
            Section {
                title: "Labels",
                rows: labels,
            },
            number_section(&code, axis.format.is_none()),
        ]
    }

    /// What a value axis runs from and to and by.
    fn bound_rows(&self, axis: &AxisOptions, n: usize) -> Vec<Row> {
        let scale = self.chart_parts().and_then(|parts| parts.scale(n));
        let major = axis.major_unit.or(scale.map(|s| s.2));
        let step = major.filter(|s| *s > 0.).unwrap_or(1.);
        let minor = axis.minor_unit.or(match axis.log {
            Some(_) => major,
            None => major.map(|m| m / 5.),
        });
        let bound = |what, label, value, ends, step| set(what, label, plain(value, ends, step));
        let units = (1e-300, 1e300);
        let auto = |of, label, on| check(ChartWhat::Auto(of), label, on);
        vec![
            heading("Bounds"),
            bound(
                ChartWhat::Low,
                "Minimum",
                axis.min.or(scale.map(|s| s.0)),
                FAR,
                step,
            ),
            auto(Bound::Low, "Automatic minimum", axis.min.is_none()),
            bound(
                ChartWhat::High,
                "Maximum",
                axis.max.or(scale.map(|s| s.1)),
                FAR,
                step,
            ),
            auto(Bound::High, "Automatic maximum", axis.max.is_none()),
            heading("Units"),
            bound(ChartWhat::Major, "Major", major, units, step),
            auto(
                Bound::Major,
                "Automatic major unit",
                axis.major_unit.is_none(),
            ),
            bound(
                ChartWhat::Minor,
                "Minor",
                minor,
                units,
                minor.filter(|m| *m > 0.).unwrap_or(1.),
            ),
            auto(
                Bound::Minor,
                "Automatic minor unit",
                axis.minor_unit.is_none(),
            ),
        ]
    }

    // ---- What a control does -------------------------------------------

    /// Does what the user did with a control to the selected part of a
    /// chart, as one undoable step. `None` when it is for something else:
    /// no chart is selected alone, or it is of the chart as an object.
    pub(super) fn set_part_format(
        &mut self,
        memory: &mut FormatMemory,
        what: What,
        value: &Value,
    ) -> Option<bool> {
        let (_, chart, part) = self.part_shown()?;
        let now = self.part_gradient(&chart, part);
        let gradient = match (what, value, now) {
            (What::Paint(Part::Fill), Value::Choice(2), None) => {
                memory.stop = 0;
                Some(preset(0))
            }
            (
                What::GradientPreset(Part::Fill)
                | What::GradientType(Part::Fill)
                | What::GradientDirection(Part::Fill)
                | What::GradientAngle(Part::Fill)
                | What::Stop(Part::Fill)
                | What::AddStop(Part::Fill)
                | What::RemoveStop(Part::Fill)
                | What::StopColor(Part::Fill)
                | What::StopPosition(Part::Fill)
                | What::StopTransparency(Part::Fill)
                | What::StopBrightness(Part::Fill)
                | What::TurnsWithShape,
                _,
                Some(now),
            ) => match self.gradient_after(now, memory, what, value) {
                Some(gradient) => Some(gradient),
                None => return Some(false),
            },
            _ => None,
        };
        if let Some(gradient) = gradient {
            let fade = Fade::new(gradient, &self.book.theme().colors.colors);
            return Some(self.format_chart_part(&[FormatEdit::Gradient(fade)]));
        }
        if matches!(
            what,
            What::EffectPreset(_) | What::EffectColor(_) | What::Effect(..)
        ) {
            let now = self.part_effects(&chart, part);
            let edit = self.effect_edit(&now, what, value);
            return Some(edit.is_some_and(|edit| self.format_chart_part(&[edit])));
        }
        let edit = match (what, value) {
            (What::Chart(what), _) => return Some(self.set_part_option(part, what, value)),
            (What::Paint(Part::Fill), Value::Choice(5)) => {
                let chart::Part::Series(index) = part else {
                    return Some(false);
                };
                return Some(self.set_on_chart(|chart| chart.fill_automatically(index)));
            }
            (What::Paint(of @ (Part::Fill | Part::Line)), Value::Choice(to @ (0 | 1))) => {
                // One already solid stays as it is.
                let drawn = self.part_shade(&chart, part, of);
                match (to, of) {
                    (0, Part::Fill) => ShapeEdit::Fill(None),
                    (0, _) => ShapeEdit::Line(None),
                    _ => paint_of(
                        of,
                        drawn.map_or(ShapeColor::theme(4), |(c, seen)| with_opaque(&c, seen)),
                    ),
                }
            }
            // As much shows through a colour as did through the last.
            (What::Color(of @ (Part::Fill | Part::Line)), Value::Color(c)) => {
                let seen = self.part_shade(&chart, part, of).map_or(1., |s| s.1);
                paint_of(of, with_opaque(c, seen))
            }
            (What::Transparency(of @ (Part::Fill | Part::Line)), Value::Number(v)) => {
                let Some((color, _)) = self.part_shade(&chart, part, of) else {
                    return Some(false);
                };
                paint_of(of, cleared(&color, *v))
            }
            (What::Color(Part::TextFill), Value::Color(c)) => {
                ShapeEdit::Letters(LetterEdit::Color(Some(c.clone())))
            }
            (What::LineWidth(Part::Line), Value::Number(points)) => ShapeEdit::LineWidth(*points),
            (What::Dash(Part::Line), Value::Choice(to)) => match DASHES.get(*to) {
                Some((_, name)) => ShapeEdit::LineDash(name),
                None => return Some(false),
            },
            // The chart's own size and place.
            _ if part == chart::Part::ChartArea => return None,
            _ => return Some(false),
        };
        let edit: Option<FormatEdit> = self.part_edit(&edit);
        Some(edit.is_some_and(|edit| self.format_chart_part(&[edit])))
    }

    /// Has the labels of the series of `index` say the cells `typed`
    /// names; nothing for a reference that is none.
    fn label_cells(&mut self, index: u32, typed: &str) -> bool {
        let typed = typed.trim();
        let formula = typed.strip_prefix('=').unwrap_or(typed).trim();
        if formula.is_empty() {
            return self.set_on_chart(|chart| {
                let labels = labels_mut(chart, index);
                labels.is_some_and(|labels| {
                    let had = labels.cells.is_some();
                    labels.read_cells(None);
                    had
                })
            });
        }
        let Some(formula) = self.book.chart_formula_in_full(self.sheet, formula) else {
            return false;
        };
        let mut source = chart::Source::reading(formula);
        let said = self.book.chart_source(self.sheet, &source, false).0;
        source.cached = said
            .into_iter()
            .map(|(_, text)| (!text.is_empty()).then_some(chart::Datum::Text(text)))
            .collect();
        self.set_on_chart(|chart| {
            let Some(labels) = labels_mut(chart, index) else {
                return false;
            };
            labels.read_cells(Some(source));
            true
        })
    }

    /// The shadow and the glow a part has, as those of a shape are said.
    fn part_effects(&self, chart: &Chart, part: chart::Part) -> Effects {
        let Some(now) = chart.part_surface(part) else {
            return Effects::default();
        };
        let format = chart.part_format(part);
        let color = |shade: chart::look::Shade, ink: Option<&Ink>| {
            let theme = ink.filter(|ink| ink.rgb == shade.rgb);
            let color = theme.and_then(|ink| ink.theme.clone());
            let color = color.unwrap_or_else(|| ShapeColor::rgb(shade.rgb));
            with_opaque(&color, f64::from(shade.alpha))
        };
        let emu = |px: f32| (f64::from(px) * 9525.).round();
        let cast = format.and_then(|f| f.shadow.as_ref()?.as_ref());
        let glow = format.and_then(|f| f.glow.as_ref()?.as_ref());
        Effects {
            shadow: now.shadow.map(|s| Shadow {
                color: color(s.shade, cast.map(|c| &c.ink)),
                blur: emu(s.blur),
                distance: emu(s.offset.0.hypot(s.offset.1)),
                way: match cast {
                    // One not moved keeps the way it would be.
                    Some(cast) => f64::from(cast.angle),
                    None => f64::from(s.offset.1.atan2(s.offset.0).to_degrees()).rem_euclid(360.),
                },
                scale: (1., 1.),
                skew: (0., 0.),
                fixed: (0.5, 0.5),
                turns: false,
            }),
            glow: now
                .glow
                .map(|g| (emu(g.blur / 2.), color(g.shade, glow.map(|g| &g.0)))),
            ..Effects::default()
        }
    }

    /// What setting `what`, a control of a shadow or of a glow, to `value`
    /// is on a part that has `now`.
    fn effect_edit(&self, now: &Effects, what: What, value: &Value) -> Option<FormatEdit> {
        let (What::EffectPreset(kind) | What::EffectColor(kind) | What::Effect(kind, _)) = what
        else {
            return None;
        };
        let mut next = now.clone();
        // As a shape gets one when a number of it is set.
        let shadow = next.shadow.clone().unwrap_or(Shadow {
            color: with_opaque(&ShapeColor::rgb(0), 0.43),
            blur: 4. * POINT,
            distance: 4. * POINT,
            way: 90.,
            scale: (1., 1.),
            skew: (0., 0.),
            fixed: (0.5, 0.5),
            turns: false,
        });
        let glow = next.glow.clone();
        let glow = glow.unwrap_or((10. * POINT, with_opaque(&ShapeColor::theme(4), 0.4)));
        let shadowed = kind == EffectKind::Shadow;
        match (what, value) {
            (What::EffectPreset(_), Value::Choice(0)) => match shadowed {
                true => next.shadow = None,
                false => next.glow = None,
            },
            (What::EffectPreset(_), Value::Choice(n)) => {
                let (_, preset) = plain_presets(kind).into_iter().nth(n - 1)?;
                match shadowed {
                    true => next.shadow = preset.shadow,
                    false => next.glow = preset.glow,
                }
            }
            (What::EffectColor(_), Value::Color(color)) => {
                let was = if shadowed {
                    &now.shadow.as_ref().map(|s| &s.color)
                } else {
                    &now.glow.as_ref().map(|g| &g.1)
                };
                let seen = was.map_or(1., |c| f64::from(c.resolve(&[], Rgba::BLACK).alpha));
                let color = with_opaque(color, seen);
                match shadowed {
                    true => next.shadow = Some(Shadow { color, ..shadow }),
                    false => next.glow = Some((glow.0, color)),
                }
            }
            (What::Effect(_, part), Value::Number(v)) if shadowed => {
                let mut to = shadow;
                match part {
                    EffectPart::Transparency => to.color = with_opaque(&to.color, 1. - v / 100.),
                    EffectPart::Blur => to.blur = v * POINT,
                    EffectPart::Angle => to.way = *v,
                    EffectPart::Distance => to.distance = v * POINT,
                    EffectPart::Size => return None,
                }
                next.shadow = Some(to);
            }
            (What::Effect(_, part), Value::Number(v)) => {
                let (size, color) = glow;
                next.glow = Some(match part {
                    EffectPart::Transparency => (size, with_opaque(&color, 1. - v / 100.)),
                    EffectPart::Size => (v * POINT, color),
                    _ => return None,
                });
            }
            _ => return None,
        }
        let points = |emu: f64| (emu / POINT) as f32;
        Some(match shadowed {
            true => FormatEdit::Shadow(next.shadow.map(|s| Cast {
                ink: self.ink(&s.color),
                blur: points(s.blur),
                distance: points(s.distance),
                angle: s.way as f32,
            })),
            false => FormatEdit::Glow(next.glow.map(|(size, c)| (self.ink(&c), points(size)))),
        })
    }

    /// The one colour the fill or the outline of a part has, as it was
    /// picked, and how much of it is seen.
    fn part_shade(&self, chart: &Chart, part: chart::Part, of: Part) -> Option<(ShapeColor, f64)> {
        let now = chart.part_surface(part)?;
        let shade = match (of, now.fill, now.line) {
            (Part::Fill, Paint::Solid(shade), _) => shade,
            (Part::Line, _, Some(line)) => line.shade,
            _ => return None,
        };
        let color = self.picked(chart, part, of, shade.rgb);
        Some((color, f64::from(shade.alpha)))
    }

    fn set_part_option(&mut self, part: chart::Part, what: ChartWhat, value: &Value) -> bool {
        use chart::Part as P;
        let turn = match (what, value) {
            (ChartWhat::TextWay, Value::Choice(to)) => WAYS.get(*to).map(|way| way.1),
            (ChartWhat::TextAngle, Value::Number(degrees)) => Some(*degrees as f32),
            _ => None,
        };
        if let Some(turn) = turn {
            return self.format_chart_part(&[FormatEdit::Turn(turn)]);
        }
        if let (P::Series(index), Some((_, chart, _))) = (part, self.part_shown())
            && let Some(edit) = self.marker_edit(&chart, index, what, value)
        {
            return self.format_chart_part(&[FormatEdit::Marker(edit)]);
        }
        if let (ChartWhat::LabelCells, Value::Text(typed), P::DataLabels(index)) =
            (what, value, part)
        {
            return self.label_cells(index, typed);
        }
        // What the cells say is what a format of its own starts from, and
        // a trendline's own name.
        let source = match (part, self.part_shown()) {
            (P::DataLabels(index), Some((_, chart, _))) => {
                self.source_format(&chart, Some(index), false)
            }
            (P::Axis(n), Some((_, chart, _))) if matches!(n, 1 | 2) => {
                self.source_format(&chart, None, n == 2)
            }
            (P::Trendline { series, .. }, Some((_, chart, _))) => self.series_name(&chart, series),
            _ => "General".to_owned(),
        };
        self.set_on_chart(|chart| match part {
            P::Legend => set_legend(chart, what, value),
            P::Series(index) | P::Point { series: index, .. } => {
                set_series(chart, (index, part.point()), what, value)
            }
            P::DataLabels(index) => set_labels(chart, index, what, value, source),
            P::DataLabel { series, point } => {
                let Some(labels) = labels_mut(chart, series) else {
                    return false;
                };
                match (what, value) {
                    (ChartWhat::LabelText, Value::Text(text)) => {
                        labels.say(point, Some(text.as_str()).filter(|t| !t.is_empty()))
                    }
                    (ChartWhat::ResetText, _) => labels.say(point, None),
                    _ => false,
                }
            }
            P::Axis(n) => set_axis(chart, n % 4, what, value, source),
            P::Trendline { series, n } | P::TrendlineLabel { series, n } => {
                set_trendline(chart, series, n as usize, what, value, &source)
            }
            P::ErrorBars { series, along_x } => set_errors(chart, series, along_x, what, value),
            P::DataTable => match (&mut chart.data_table, what, value) {
                (Some(table), ChartWhat::TableKeys, Value::On(on)) => {
                    table.keys = *on;
                    true
                }
                _ => false,
            },
            _ => false,
        })
    }
}

/// The transparency of a colour `alpha` of which is seen.
fn clear(what: What, alpha: f32) -> Row {
    let percent = f64::from(((1. - alpha) * 100.).round());
    let control = slider(Some(percent), Unit::Percent, (0., 100.), 1.);
    row(what, "Transparency", control)
}

/// `color` given to the fill or to the outline.
fn paint_of(of: Part, color: ShapeColor) -> ShapeEdit {
    match of {
        Part::Fill => ShapeEdit::Fill(Some(color)),
        _ => ShapeEdit::Line(Some(color)),
    }
}

/// `color` as much of which is seen as `clear` percent leaves.
fn cleared(color: &ShapeColor, clear: f64) -> ShapeColor {
    with_opaque(color, 1. - clear.clamp(0., 100.) / 100.)
}

fn line_rows(line: &Stroke, enabled: bool) -> Vec<Row> {
    let points = f64::from((line.width / PX * 100.).round() / 100.);
    let dash = match line.dash {
        None => Some(0),
        Some(parts) => Dash::ALL
            .iter()
            .position(|d| d.lengths() == Some(parts))
            .and_then(|at| {
                let name = Dash::ALL[at].name();
                DASHES.iter().position(|(_, d)| *d == name)
            }),
    };
    let mut rows = vec![
        row(
            What::LineWidth(Part::Line),
            "Width",
            number(Some(points), Unit::Points, (0., 1584.), 0.25),
        )
        .enabled(enabled),
    ];
    let compound = if line.double { "Double" } else { "Simple" };
    rows.extend(missing(&[(
        "Compound type",
        Control::Combo(vec![compound], Some(0)),
    )]));
    rows.push(row(What::Dash(Part::Line), "Dash type", dash_combo(dash)).enabled(enabled));
    rows.extend(missing(&[
        ("Cap type", Control::Combo(vec!["Flat"], Some(0))),
        ("Join type", Control::Combo(vec!["Round"], Some(0))),
    ]));
    rows
}

fn legend_section(chart: &Chart) -> Section {
    let places = [
        ("Top", true),
        ("Bottom", true),
        ("Left", true),
        ("Right", true),
        ("Top Right", false),
    ];
    let at = chart
        .legend
        .and_then(|pos| LEGENDS.iter().position(|p| *p == pos));
    Section {
        title: "Legend Options",
        rows: vec![
            heading("Legend Position"),
            set(
                ChartWhat::LegendPlace,
                "Legend Position",
                Control::Radios(places.into(), at),
            ),
            check(
                ChartWhat::LegendClear,
                "Show the legend without overlapping the chart",
                !chart.legend_overlay,
            ),
        ],
    }
}

/// Of a series, or of its slice `point`.
fn series_section(chart: &Chart, index: u32, point: Option<u32>) -> Section {
    let mut rows = Vec::new();
    let percent = |share: f32| Some(f64::from((share * 100.).round()));
    if let Some((plot, _)) = chart.series_at(index) {
        let plot = &chart.plots[plot];
        let forms = chart.series_forms();
        if let PlotKind::Pie { hole, first_angle } = plot.kind {
            // One in three dimensions is turned as a whole.
            let angle = chart.view.map_or(first_angle, |view| view.turn);
            let out = chart.series_of(index).map(|s| {
                f64::from(match point {
                    Some(point) => s.detail.pulled(point),
                    None => s.detail.explosion,
                })
            });
            rows.push(set(
                ChartWhat::FirstAngle,
                "Angle of first slice",
                slider(
                    Some(f64::from(angle).rem_euclid(360.)),
                    Unit::Degrees,
                    (0., 360.),
                    1.,
                ),
            ));
            rows.push(set(
                ChartWhat::Explosion,
                match point {
                    Some(_) => "Point Explosion",
                    None if hole > 0. => "Doughnut Explosion",
                    None => "Pie Explosion",
                },
                slider(out, Unit::Percent, (0., 400.), 1.),
            ));
            if hole > 0. {
                rows.push(set(
                    ChartWhat::Hole,
                    "Doughnut Hole Size",
                    slider(percent(hole), Unit::Percent, (0., 90.), 1.),
                ));
            }
        } else {
            rows.push(
                radios(
                    ChartWhat::OnAxis,
                    "Plot Series On",
                    &["Primary Axis", "Secondary Axis"],
                    Some(usize::from(plot.secondary)),
                )
                .enabled(forms.len() > 1),
            );
        }
        if let PlotKind::Bar { gap, overlap, .. } = plot.kind {
            if chart.view.is_none() {
                rows.push(set(
                    ChartWhat::Overlap,
                    "Series Overlap",
                    slider(percent(overlap), Unit::Percent, (-100., 100.), 1.),
                ));
            }
            rows.push(set(
                ChartWhat::Gap,
                "Gap Width",
                slider(percent(gap), Unit::Percent, (0., 500.), 1.),
            ));
        }
    }
    Section {
        title: "Series Options",
        rows,
    }
}

fn trendline(chart: &Chart, series: u32, n: u32) -> Option<&Trendline> {
    chart.series_of(series)?.trendlines().get(n as usize)
}

/// Whether Excel lets a trendline of this kind cross x = 0 where it is
/// told to.
fn may_cross(kind: TrendKind) -> bool {
    matches!(
        kind,
        TrendKind::Linear | TrendKind::Exponential | TrendKind::Polynomial(_)
    )
}

fn trend_section(series: &str, trend: &Trendline) -> Section {
    let (at, order, period) = match trend.kind {
        TrendKind::Exponential => (0, 2, 2),
        TrendKind::Linear => (1, 2, 2),
        TrendKind::Logarithmic => (2, 2, 2),
        TrendKind::Polynomial(order) => (3, order, 2),
        TrendKind::Power => (4, 2, 2),
        TrendKind::MovingAverage(period) => (5, 2, period),
    };
    let moving = matches!(trend.kind, TrendKind::MovingAverage(_));
    let name = match &trend.name {
        Some(name) => name.clone(),
        None => chart::trend_name(trend, series),
    };
    let ahead = |v| number(Some(v), Unit::Plain, (0., 1e300), 1.);
    Section {
        title: "Trendline Options",
        rows: vec![
            radios(
                ChartWhat::TrendKind,
                "Trendline Options",
                &[
                    "Exponential",
                    "Linear",
                    "Logarithmic",
                    "Polynomial",
                    "Power",
                    "Moving Average",
                ],
                Some(at),
            ),
            set(
                ChartWhat::TrendOrder,
                "Order",
                number(Some(f64::from(order)), Unit::Count, (2., 6.), 1.),
            )
            .enabled(at == 3),
            set(
                ChartWhat::TrendPeriod,
                "Period",
                number(Some(f64::from(period)), Unit::Count, (2., 255.), 1.),
            )
            .enabled(moving),
            heading("Trendline Name"),
            radios(
                ChartWhat::TrendNamed,
                "Trendline Name",
                &["Automatic", "Custom"],
                Some(usize::from(trend.name.is_some())),
            ),
            set(ChartWhat::TrendName, "Custom", Control::Edit(name)),
            heading("Forecast"),
            set(ChartWhat::TrendForward, "Forward", ahead(trend.forward)).enabled(!moving),
            set(ChartWhat::TrendBackward, "Backward", ahead(trend.backward)).enabled(!moving),
            check(
                ChartWhat::TrendCrosses,
                "Set Intercept",
                trend.intercept.is_some(),
            )
            .enabled(may_cross(trend.kind)),
            set(
                ChartWhat::TrendCrossesAt,
                "Intercept",
                plain(Some(trend.intercept.unwrap_or(0.)), FAR, 1.),
            )
            .enabled(trend.intercept.is_some() && may_cross(trend.kind)),
            check(
                ChartWhat::TrendEquation,
                "Display Equation on chart",
                trend.equation,
            )
            .enabled(!moving),
            check(
                ChartWhat::TrendSquared,
                "Display R-squared value on chart",
                trend.r_squared,
            )
            .enabled(!moving),
        ],
    }
}

fn error_section(chart: &Chart, series: u32, along_x: bool) -> Option<Section> {
    let bars = chart
        .series_of(series)?
        .error_bars()
        .find(|e| e.along_x == along_x)?;
    let (at, amount) = match bars.amount {
        ErrorAmount::Fixed(v) => (0, v),
        ErrorAmount::Percent(v) => (1, v),
        ErrorAmount::StdDev(v) => (2, v),
        ErrorAmount::StdErr => (3, 0.),
        ErrorAmount::Custom { .. } => (4, 0.),
    };
    // Its cells are chosen in Excel's own dialog.
    let kinds = [
        ("Fixed Value", true),
        ("Percentage", true),
        ("Standard Deviation(s)", true),
        ("Standard Error", true),
        ("Custom", at == 4),
    ];
    let of = |n: usize, own: f64| if at == n { amount } else { own };
    let amounts = [
        (
            ChartWhat::ErrorFixed,
            "Fixed amount",
            of(0, 1.),
            Unit::Plain,
        ),
        (
            ChartWhat::ErrorPercent,
            "Percent of each value",
            of(1, 5.),
            Unit::Percent,
        ),
        (
            ChartWhat::ErrorDeviations,
            "Number of deviations",
            of(2, 1.),
            Unit::Plain,
        ),
    ];
    let mut rows = vec![
        heading("Direction"),
        radios(
            ChartWhat::ErrorWay,
            "Direction",
            &["Both", "Minus", "Plus"],
            Some(match (bars.minus, bars.plus) {
                (true, false) => 1,
                (false, true) => 2,
                _ => 0,
            }),
        ),
        heading("End Style"),
        radios(
            ChartWhat::ErrorCap,
            "End Style",
            &["No Cap", "Cap"],
            Some(usize::from(!bars.no_end_cap)),
        ),
        heading("Error Amount"),
        set(
            ChartWhat::ErrorKind,
            "Error Amount",
            Control::Radios(kinds.into(), Some(at)),
        ),
    ];
    for (n, (what, label, value, unit)) in amounts.into_iter().enumerate() {
        rows.push(set(what, label, number(Some(value), unit, (0., 1e300), 1.)).enabled(at == n));
    }
    Some(Section {
        title: match along_x {
            true => "Horizontal Error Bar",
            false => "Vertical Error Bar",
        },
        rows,
    })
}

// ---- Setting them ------------------------------------------------------

/// Puts `value` in `slot`; whether it was another.
fn put<T: PartialEq>(slot: &mut T, value: T) -> bool {
    let other = *slot != value;
    *slot = value;
    other
}

/// The number format picked, by its kind, its code or as that of the
/// cells, whose own is `source`.
fn set_code(slot: &mut Option<String>, what: ChartWhat, value: &Value, source: String) -> bool {
    let code = match (what, value) {
        (ChartWhat::FormatKind, Value::Choice(n)) => match FORMATS.get(*n) {
            Some((_, code)) => Some((*code).to_owned()),
            None => return false,
        },
        (ChartWhat::FormatCode, Value::Text(code)) if !code.trim().is_empty() => Some(code.clone()),
        (ChartWhat::FormatLinked, Value::On(true)) => None,
        (ChartWhat::FormatLinked, Value::On(false)) => Some(source),
        _ => return false,
    };
    put(slot, code)
}

fn set_legend(chart: &mut Chart, what: ChartWhat, value: &Value) -> bool {
    match (what, value) {
        (ChartWhat::LegendPlace, Value::Choice(to)) => LEGENDS
            .get(*to)
            .is_some_and(|pos| chart.pick_element(ChartElement::Legend(Some(*pos)))),
        (ChartWhat::LegendClear, Value::On(on)) => put(&mut chart.legend_overlay, !on),
        _ => false,
    }
}

fn set_series(
    chart: &mut Chart,
    (index, point): (u32, Option<u32>),
    what: ChartWhat,
    value: &Value,
) -> bool {
    let Some((plot, at)) = chart.series_at(index) else {
        return false;
    };
    match (what, value) {
        (ChartWhat::OnAxis, Value::Choice(to)) => {
            let mut forms = chart.series_forms();
            let Some(at) = forms.iter().position(|f| f.index == index) else {
                return false;
            };
            let (form, secondary) = (forms[at].form, *to == 1);
            if forms[at].secondary == secondary {
                return false;
            }
            chart::set_series_form(&mut forms, at, form, secondary);
            chart.set_series_forms(&forms);
            true
        }
        (ChartWhat::Overlap | ChartWhat::Gap | ChartWhat::Hole, Value::Number(v)) => {
            let share = (*v / 100.) as f32;
            match (&mut chart.plots[plot].kind, what) {
                (PlotKind::Bar { overlap, .. }, ChartWhat::Overlap) => put(overlap, share),
                (PlotKind::Bar { gap, .. }, ChartWhat::Gap) => put(gap, share),
                // One without a hole is a pie.
                (PlotKind::Pie { hole, .. }, ChartWhat::Hole) if *hole > 0. => {
                    put(hole, share.max(0.01))
                }
                _ => false,
            }
        }
        (ChartWhat::FirstAngle, Value::Number(v)) => {
            let angle = (*v).round() as f32;
            match (&mut chart.view, &mut chart.plots[plot].kind) {
                (Some(view), PlotKind::Pie { .. }) => put(&mut view.turn, angle),
                (None, PlotKind::Pie { first_angle, .. }) => put(first_angle, angle),
                _ => false,
            }
        }
        (ChartWhat::Explosion, Value::Number(v)) => {
            let pie = matches!(chart.plots[plot].kind, PlotKind::Pie { .. });
            let detail = &mut chart.plots[plot].series[at].detail;
            pie && detail.pull(point, v.round().max(0.) as u32)
        }
        _ => false,
    }
}

/// The labels of the series of `index`, to be changed.
fn labels_mut(chart: &mut Chart, index: u32) -> Option<&mut DataLabels> {
    let (plot, at) = chart.series_at(index)?;
    let series = &mut chart.plots[plot].series[at];
    series.labels()?;
    series.detail.labels.as_mut()
}

fn set_labels(
    chart: &mut Chart,
    index: u32,
    what: ChartWhat,
    value: &Value,
    source: String,
) -> bool {
    let places = chart.label_places(index).0;
    let Some((plot, at)) = chart.series_at(index) else {
        return false;
    };
    let series = &mut chart.plots[plot].series[at];
    let Some(mut labels): Option<DataLabels> = series.labels().cloned() else {
        return false;
    };
    let changed = match (what, value) {
        (ChartWhat::SaysCells, Value::On(on)) if labels.cells.is_some() => {
            put(&mut labels.from_cells, *on)
        }
        (ChartWhat::ResetText, _) => {
            let had = !labels.own.is_empty();
            labels.own.clear();
            had
        }
        (ChartWhat::SaysSeries, Value::On(on)) => put(&mut labels.series, *on),
        (ChartWhat::SaysCategory, Value::On(on)) => put(&mut labels.category, *on),
        (ChartWhat::SaysValue, Value::On(on)) => put(&mut labels.value, *on),
        (ChartWhat::SaysPercent, Value::On(on)) => put(&mut labels.percent, *on),
        (ChartWhat::Separator, Value::Choice(to)) => match SEPARATORS.get(*to) {
            Some((_, text)) => put(&mut labels.separator, Some((*text).to_owned())),
            None => false,
        },
        (ChartWhat::LabelPlace, Value::Choice(to)) => match places.get(*to) {
            Some(place) => put(&mut labels.position, Some(*place)),
            None => false,
        },
        _ => set_code(&mut labels.format, what, value, source),
    };
    // Labels that say nothing are none.
    let shows = labels.shows();
    series.set_labels(shows.then_some(labels));
    changed
}

fn set_axis(chart: &mut Chart, n: usize, what: ChartWhat, value: &Value, source: String) -> bool {
    let shown = match what {
        ChartWhat::Crosses | ChartWhat::CrossesAt => across(n),
        _ => n,
    };
    let values = matches!(n, 1 | 2);
    let axis = chart.axis_mut(axis_part(shown));
    match (what, value) {
        // Excel does not open a workbook with such an end on a
        // logarithmic axis.
        (ChartWhat::Low | ChartWhat::High, Value::Number(v)) if axis.log.is_some() && *v <= 0. => {
            false
        }
        (ChartWhat::Low, Value::Number(v)) => {
            axis.max.is_none_or(|max| *v < max) && put(&mut axis.min, Some(*v))
        }
        (ChartWhat::High, Value::Number(v)) => {
            axis.min.is_none_or(|min| *v > min) && put(&mut axis.max, Some(*v))
        }
        (ChartWhat::Major, Value::Number(v)) => put(&mut axis.major_unit, Some(*v)),
        (ChartWhat::Minor, Value::Number(v)) => put(&mut axis.minor_unit, Some(*v)),
        (ChartWhat::Auto(of), Value::On(true)) => {
            let slot = match of {
                Bound::Low => &mut axis.min,
                Bound::High => &mut axis.max,
                Bound::Major => &mut axis.major_unit,
                Bound::Minor => &mut axis.minor_unit,
            };
            put(slot, None)
        }
        (ChartWhat::Crosses, Value::Choice(to)) => {
            let at = match axis.crosses {
                Crossing::At(v) => v,
                _ if values => 0.,
                _ => 1.,
            };
            let ways = [Crossing::Auto, Crossing::At(at), Crossing::Max];
            ways.get(*to)
                .is_some_and(|way| put(&mut axis.crosses, *way))
        }
        (ChartWhat::CrossesAt, Value::Number(v)) => put(&mut axis.crosses, Crossing::At(*v)),
        (ChartWhat::DisplayUnits, Value::Choice(to)) => {
            let units = to.checked_sub(1).and_then(|at| UNITS.get(at)).map(|u| u.2);
            // Units come with their label.
            if axis.units.is_none() || units.is_none() {
                axis.units_label = units.is_some();
            }
            put(&mut axis.units, units)
        }
        (ChartWhat::UnitsLabel, Value::On(on)) => put(&mut axis.units_label, *on),
        (ChartWhat::Log, Value::On(on)) => {
            if *on {
                axis.min = axis.min.filter(|min| *min > 0.);
                axis.max = axis.max.filter(|max| *max > 0.);
            }
            put(&mut axis.log, on.then_some(10.))
        }
        (ChartWhat::LogBase, Value::Number(v)) => put(&mut axis.log, Some(*v)),
        (ChartWhat::Reversed, Value::On(on)) => put(&mut axis.reversed, *on),
        (ChartWhat::AxisType, Value::Choice(to)) => {
            let kinds = [AxisKind::Auto, AxisKind::Text, AxisKind::Date];
            kinds.get(*to).is_some_and(|to| put(&mut axis.kind, *to))
        }
        (ChartWhat::MajorTicks | ChartWhat::MinorTicks, Value::Choice(to)) => {
            let slot = match what {
                ChartWhat::MajorTicks => &mut axis.ticks,
                _ => &mut axis.minor_ticks,
            };
            TICKS.get(*to).is_some_and(|(_, t)| put(slot, Some(*t)))
        }
        (ChartWhat::LabelSide, Value::Choice(to)) => SIDES
            .get(*to)
            .is_some_and(|(_, side)| put(&mut axis.labels, *side)),
        _ => set_code(&mut axis.format, what, value, source),
    }
}

fn set_trendline(
    chart: &mut Chart,
    series: u32,
    n: usize,
    what: ChartWhat,
    value: &Value,
    name: &str,
) -> bool {
    let Some((plot, at)) = chart.series_at(series) else {
        return false;
    };
    let series = &mut chart.plots[plot].series[at];
    let mut lines = series.trendlines().to_vec();
    let Some(line) = lines.get_mut(n) else {
        return false;
    };
    let changed = match (what, value) {
        (ChartWhat::TrendKind, Value::Choice(to)) => {
            let kinds = [
                TrendKind::Exponential,
                TrendKind::Linear,
                TrendKind::Logarithmic,
                TrendKind::Polynomial(2),
                TrendKind::Power,
                TrendKind::MovingAverage(2),
            ];
            let Some(kind) = kinds.get(*to).copied() else {
                return false;
            };
            let other = std::mem::discriminant(&line.kind) != std::mem::discriminant(&kind);
            if other {
                line.kind = kind;
                if !may_cross(kind) {
                    line.intercept = None;
                }
                if matches!(kind, TrendKind::MovingAverage(_)) {
                    (line.forward, line.backward) = (0., 0.);
                    (line.equation, line.r_squared) = (false, false);
                }
            }
            other
        }
        (ChartWhat::TrendOrder, Value::Number(v)) => {
            put(&mut line.kind, TrendKind::Polynomial(*v as u8))
        }
        (ChartWhat::TrendPeriod, Value::Number(v)) => {
            put(&mut line.kind, TrendKind::MovingAverage(*v as u32))
        }
        (ChartWhat::TrendNamed, Value::Choice(0)) => put(&mut line.name, None),
        (ChartWhat::TrendNamed, Value::Choice(1)) if line.name.is_none() => {
            line.name = Some(chart::trend_name(line, name));
            true
        }
        (ChartWhat::TrendName, Value::Text(text)) if !text.is_empty() => {
            put(&mut line.name, Some(text.clone()))
        }
        (ChartWhat::TrendForward, Value::Number(v)) => put(&mut line.forward, *v),
        (ChartWhat::TrendBackward, Value::Number(v)) => put(&mut line.backward, *v),
        (ChartWhat::TrendCrosses, Value::On(on)) => put(&mut line.intercept, on.then_some(0.)),
        (ChartWhat::TrendCrossesAt, Value::Number(v)) => put(&mut line.intercept, Some(*v)),
        (ChartWhat::TrendEquation, Value::On(on)) => put(&mut line.equation, *on),
        (ChartWhat::TrendSquared, Value::On(on)) => put(&mut line.r_squared, *on),
        _ => set_code(&mut line.format, what, value, "General".to_owned()),
    };
    series.set_trendlines(lines);
    changed
}

fn set_errors(
    chart: &mut Chart,
    series: u32,
    along_x: bool,
    what: ChartWhat,
    value: &Value,
) -> bool {
    let Some((plot, at)) = chart.series_at(series) else {
        return false;
    };
    let series = &mut chart.plots[plot].series[at];
    let mut all: Vec<_> = series.error_bars().cloned().collect();
    let Some(bars) = all.iter_mut().find(|e| e.along_x == along_x) else {
        return false;
    };
    let changed = match (what, value) {
        (ChartWhat::ErrorWay, Value::Choice(to @ 0..=2)) => {
            let ways = [(true, true), (true, false), (false, true)][*to];
            let other = (bars.minus, bars.plus) != ways;
            (bars.minus, bars.plus) = ways;
            other
        }
        (ChartWhat::ErrorCap, Value::Choice(to)) => put(&mut bars.no_end_cap, *to == 0),
        (ChartWhat::ErrorKind, Value::Choice(to)) => {
            let amounts = [
                ErrorAmount::Fixed(1.),
                ErrorAmount::Percent(5.),
                ErrorAmount::StdDev(1.),
                ErrorAmount::StdErr,
            ];
            let other =
                |a: &ErrorAmount| std::mem::discriminant(a) != std::mem::discriminant(&bars.amount);
            match amounts.into_iter().nth(*to).filter(other) {
                Some(amount) => put(&mut bars.amount, amount),
                None => false,
            }
        }
        (ChartWhat::ErrorFixed, Value::Number(v)) => put(&mut bars.amount, ErrorAmount::Fixed(*v)),
        (ChartWhat::ErrorPercent, Value::Number(v)) => {
            put(&mut bars.amount, ErrorAmount::Percent(*v))
        }
        (ChartWhat::ErrorDeviations, Value::Number(v)) => {
            put(&mut bars.amount, ErrorAmount::StdDev(*v))
        }
        _ => false,
    };
    series.set_error_bars(all);
    changed
}

#[cfg(test)]
mod tests;
