//! What makes a chart a PivotChart: the PivotTable it is of, the looks its
//! series have by what they are of, and the buttons of the table's fields
//! drawn on it. What its series read is the table's, worked out in
//! `book/pivot_charts.rs`.
//!
//! The places and sizes of the buttons are measured on pictures Excel 365
//! exported of its own PivotCharts (`make-pivot-charts.ps1`).

use super::Face;
use super::{Align, Chart, ChartForm, LINE, Mark, Plot, PlotKind, Series};
use crate::SheetId;

/// The PivotTable a chart shows (`c:pivotSource`), and how.
#[derive(Debug, Clone, PartialEq)]
pub struct PivotLink {
    /// The table as the file names it: `[Book1.xlsx]Sheet1!PivotTable1`.
    pub source: String,
    /// The sheet the table is on and its name; `None` until the book has
    /// found it, and for a table it does not have.
    pub table: Option<(SheetId, String)>,
    /// The number the table knows the chart by (`fmtId`).
    pub id: u32,
    pub buttons: FieldButtons,
    /// How the series of what each of the table's formats for the chart
    /// names are drawn (`pivotFmts`), those not shown now too: the format's
    /// number, the plot they are in and the look, which reads nothing.
    pub formats: Vec<(u32, usize, Series)>,
    /// The same of the series as the chart last had them, with all the file
    /// says of each: what one hidden comes back as.
    pub shown: Vec<(u32, usize, Series)>,
    /// The number of the format each series has, and the items it is of,
    /// by its index.
    pub worn: Vec<Option<u32>>,
    pub keys: Vec<Vec<String>>,
    /// The items of each point.
    pub points: Vec<Vec<String>>,
    /// The fills of single points, by the items of their series and their
    /// own, those not shown now too.
    pub point_fills: Vec<(Vec<String>, Vec<String>, u32)>,
    /// The labels of the points, a list for each level and the outermost
    /// first, an outer level's only at the first of its group.
    pub levels: Vec<Vec<String>>,
}

impl PivotLink {
    /// The file `source` names, in brackets, or nothing. A file's name
    /// holds no bracket, but a table's can, and a table's and a sheet's
    /// can both hold the mark between them; Excel writes them as they are.
    pub fn source_file(&self) -> &str {
        match self.source.find(']') {
            Some(end) if self.source.starts_with('[') => &self.source[..=end],
            _ => "",
        }
    }

    /// The link of a new chart to the table `name` on `sheet`.
    pub fn new(sheet: SheetId, name: impl Into<String>, id: u32) -> Self {
        Self {
            source: String::new(),
            table: Some((sheet, name.into())),
            id,
            buttons: FieldButtons::default(),
            formats: Vec::new(),
            shown: Vec::new(),
            worn: Vec::new(),
            keys: Vec::new(),
            points: Vec::new(),
            point_fills: Vec::new(),
            levels: Vec::new(),
        }
    }
}

/// Which of its table's fields a PivotChart has buttons for
/// (`c14:pivotOptions`, `c16:pivotOptions16`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldButtons {
    pub filters: bool,
    pub axis: bool,
    pub values: bool,
    pub legend: bool,
    /// The two that expand and collapse the axis' fields.
    pub expand: bool,
    /// Any at all: with this off the others are kept, and not shown.
    pub shown: bool,
}

impl Default for FieldButtons {
    fn default() -> Self {
        Self {
            filters: true,
            axis: true,
            values: true,
            legend: true,
            expand: true,
            shown: true,
        }
    }
}

/// One of the settings of [`FieldButtons`], as the Field Buttons menu
/// lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonSet {
    Filters,
    Legend,
    Axis,
    Values,
    Expand,
    /// Hide All.
    All,
}

impl ButtonSet {
    pub const ALL: [Self; 6] = [
        Self::Filters,
        Self::Legend,
        Self::Axis,
        Self::Values,
        Self::Expand,
        Self::All,
    ];

    /// What Excel's menu calls it.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Filters => "Show Report Filter Field Buttons",
            Self::Legend => "Show Legend Field Buttons",
            Self::Axis => "Show Axis Field Buttons",
            Self::Values => "Show Value Field Buttons",
            Self::Expand => "Show Expand/Collapse Entire Field Buttons",
            Self::All => "Hide All",
        }
    }
}

impl FieldButtons {
    /// Whether the menu ticks `set`.
    pub const fn is_ticked(self, set: ButtonSet) -> bool {
        match set {
            ButtonSet::Filters => self.shown && self.filters,
            ButtonSet::Legend => self.shown && self.legend,
            ButtonSet::Axis => self.shown && self.axis,
            ButtonSet::Values => self.shown && self.values,
            ButtonSet::Expand => self.shown && self.expand,
            ButtonSet::All => !self.shown,
        }
    }

    /// Picks `set` in the menu. One picked while all are hidden is shown
    /// alone.
    pub fn toggle(&mut self, set: ButtonSet) {
        if set == ButtonSet::All {
            self.shown = !self.shown;
            return;
        }
        if !self.shown {
            *self = Self {
                filters: false,
                axis: false,
                values: false,
                legend: false,
                expand: false,
                shown: true,
            };
        }
        let on = match set {
            ButtonSet::Filters => &mut self.filters,
            ButtonSet::Legend => &mut self.legend,
            ButtonSet::Axis => &mut self.axis,
            ButtonSet::Values => &mut self.values,
            ButtonSet::Expand | ButtonSet::All => &mut self.expand,
        };
        *on = !*on;
    }
}

/// What a button on a PivotChart does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ButtonKind {
    /// Opens the sorts and filters of a field, by its index in the table.
    Field(usize),
    /// Names a value field, or the value fields as one; it has no menu.
    Values,
    /// Shows the next field of the axis under the items it shows.
    Expand,
    /// Hides the innermost field the axis shows.
    Collapse,
}

/// Where among a PivotChart's parts a field's button is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonPlace {
    Filters,
    Values,
    Axis,
    Legend,
}

/// A button to draw, not yet placed.
#[derive(Debug, Clone, PartialEq)]
pub struct ButtonSpec {
    pub kind: ButtonKind,
    pub text: String,
    /// Its field leaves some of the data out.
    pub filtered: bool,
}

/// The buttons a PivotChart shows, by place.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ButtonsShown {
    pub filters: Vec<ButtonSpec>,
    pub values: Vec<ButtonSpec>,
    pub axis: Vec<ButtonSpec>,
    pub legend: Vec<ButtonSpec>,
    pub expand: bool,
    /// The table has no field on it yet: the chart says how to build it.
    pub empty: bool,
}

/// A button where it is drawn, in pixels from the chart's corner.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldButton {
    pub place: ButtonPlace,
    pub spec: ButtonSpec,
    pub rect: (f32, f32, f32, f32),
}

/// How high a button is, and how far from one to the next below it.
const HEIGHT: f32 = 17.7;
pub(super) const PITCH: f32 = 18.3;
/// How much a line of buttons takes from the plot.
const ROW: f32 = 26.2;
/// The gap between a button and the chart's edge above or below it.
const EDGE: f32 = 8.5;
/// How far in the filters' buttons are, and the others.
const FILTERS_LEFT: f32 = 5.7;
const LEFT: f32 = 11.4;
const TEXT: f32 = 11.;
const PAD: f32 = 2.4;
/// The room the arrow of one with a menu takes.
const ARROW: f32 = 17.;
/// The side of the buttons that expand and collapse.
const SIGN: f32 = 15.5;

/// Whether two looks draw a series alike, as far as a format says.
fn drawn_alike(a: &Series, b: &Series) -> bool {
    (a.fill, a.line, a.no_line, a.line_width) == (b.fill, b.line, b.no_line, b.line_width)
        && a.markers.unwrap_or(false) == b.markers.unwrap_or(false)
}

/// What Excel writes on a PivotChart of a table without fields.
const EMPTY: &str = "To build a PivotChart, choose fields from the PivotChart Field List.";

fn width(spec: &ButtonSpec, measure: &dyn Fn(&str, f32, Face) -> f32) -> f32 {
    let arrow = match spec.kind {
        ButtonKind::Field(_) => ARROW,
        _ => 0.,
    };
    measure(&spec.text, TEXT, Face::PLAIN) + PAD * 2. + arrow
}

fn widest(specs: &[ButtonSpec], measure: &dyn Fn(&str, f32, Face) -> f32) -> f32 {
    specs.iter().map(|s| width(s, measure)).fold(0., f32::max)
}

/// The room the legend's buttons take over it: how wide and how high.
pub(super) fn legend_room(
    buttons: &ButtonsShown,
    measure: &dyn Fn(&str, f32, Face) -> f32,
) -> (f32, f32) {
    let rows = buttons.legend.len() as f32;
    (widest(&buttons.legend, measure), rows * PITCH)
}

/// Places the legend's buttons one under another from (`x`, `y`), each
/// `wide`, or as wide as the widest needs.
pub(super) fn over_legend(
    buttons: &ButtonsShown,
    (x, y): (f32, f32),
    wide: f32,
    measure: &dyn Fn(&str, f32, Face) -> f32,
    placed: &mut Vec<FieldButton>,
) {
    let several = buttons.legend.len() > 1;
    let needed = widest(&buttons.legend, measure);
    let wide = if several { wide.max(needed) } else { needed };
    placed.extend(
        buttons
            .legend
            .iter()
            .enumerate()
            .map(|(i, spec)| FieldButton {
                place: ButtonPlace::Legend,
                spec: spec.clone(),
                rect: (x, y + i as f32 * PITCH, wide, HEIGHT),
            }),
    );
}

/// Places the legend's buttons side by side, `middle` in their middle and
/// their tops at `y`.
pub(super) fn abreast_legend(
    buttons: &ButtonsShown,
    (middle, y): (f32, f32),
    measure: &dyn Fn(&str, f32, Face) -> f32,
    placed: &mut Vec<FieldButton>,
) {
    let widths: Vec<f32> = buttons.legend.iter().map(|s| width(s, measure)).collect();
    let gaps = 0.6 * (widths.len().max(1) - 1) as f32;
    let mut x = middle - (widths.iter().sum::<f32>() + gaps) / 2.;
    for (spec, wide) in buttons.legend.iter().zip(widths) {
        placed.push(FieldButton {
            place: ButtonPlace::Legend,
            spec: spec.clone(),
            rect: (x, y, wide, HEIGHT),
        });
        x += wide + 0.6;
    }
}

/// Places the buttons but the legend's in a chart `w` by `h` and takes
/// their room from the plot's `area` (left, top, right, bottom).
/// `sideways` is a chart of bars, whose axis is at its left.
pub(super) fn place(
    buttons: &ButtonsShown,
    (w, h): (f32, f32),
    sideways: bool,
    area: &mut (f32, f32, f32, f32),
    measure: &dyn Fn(&str, f32, Face) -> f32,
) -> Vec<FieldButton> {
    let mut out = Vec::new();
    let line = |specs: &[ButtonSpec], place, (mut x, y): (f32, f32), out: &mut Vec<_>| {
        for spec in specs {
            let wide = width(spec, measure);
            out.push(FieldButton {
                place,
                spec: spec.clone(),
                rect: (x, y, wide, HEIGHT),
            });
            x += wide + 0.6;
        }
    };
    let mut top = EDGE;
    for (specs, place, left) in [
        (&buttons.filters, ButtonPlace::Filters, FILTERS_LEFT),
        (&buttons.values, ButtonPlace::Values, LEFT),
    ] {
        if !specs.is_empty() {
            line(specs, place, (left, top), &mut out);
            top += ROW;
            area.1 += ROW;
        }
    }
    let foot = h - EDGE - HEIGHT;
    let sign = |expand: bool, x: f32| FieldButton {
        place: ButtonPlace::Axis,
        spec: ButtonSpec {
            kind: match expand {
                true => ButtonKind::Expand,
                false => ButtonKind::Collapse,
            },
            text: if expand { "+" } else { "\u{2212}" }.to_owned(),
            filtered: false,
        },
        rect: (x, foot, SIGN, HEIGHT),
    };
    if sideways {
        if !buttons.axis.is_empty() {
            let wide = widest(&buttons.axis, measure);
            let high = buttons.axis.len() as f32 * PITCH;
            let from = (area.1 + area.3 - high) / 2.;
            out.extend(
                buttons
                    .axis
                    .iter()
                    .enumerate()
                    .map(|(i, spec)| FieldButton {
                        place: ButtonPlace::Axis,
                        spec: spec.clone(),
                        rect: (EDGE, from + i as f32 * PITCH, wide, HEIGHT),
                    }),
            );
            area.0 += wide + 7.;
        }
        if buttons.expand {
            out.push(sign(true, EDGE));
            out.push(sign(false, EDGE + SIGN + 0.5));
        }
    } else {
        line(&buttons.axis, ButtonPlace::Axis, (LEFT, foot), &mut out);
        if buttons.expand {
            let from = w - 12. - SIGN * 2. - 0.5;
            out.push(sign(true, from));
            out.push(sign(false, from + SIGN + 0.5));
        }
        if !buttons.axis.is_empty() || buttons.expand {
            area.3 -= ROW;
        }
    }
    out
}

/// Draws the buttons, over all the rest.
pub(super) fn draw(
    buttons: &[FieldButton],
    measure: &dyn Fn(&str, f32, Face) -> f32,
    marks: &mut Vec<Mark>,
) {
    for button in buttons {
        let (x, y, w, h) = button.rect;
        // Excel's are shaded from light to dark.
        for (part, fill) in [(0., 0xD9D9D9), (0.5, 0xC6C6C6)] {
            marks.push(Mark::Rect {
                x,
                y: y + h * part,
                w,
                h: h * 0.5,
                fill: Some(fill),
                stroke: None,
            });
        }
        let line = TEXT * LINE;
        let sign = matches!(button.spec.kind, ButtonKind::Expand | ButtonKind::Collapse);
        marks.push(Mark::Text {
            x: if sign { x + w / 2. } else { x + PAD },
            y: y + (h - line) / 2.,
            text: button.spec.text.clone(),
            size: TEXT,
            face: Face::weighted(sign),
            color: if sign { 0x7F7F7F } else { 0x000000 },
            align: if sign { Align::Center } else { Align::Start },
        });
        if !matches!(button.spec.kind, ButtonKind::Field(_)) {
            continue;
        }
        let text = measure(&button.spec.text, TEXT, Face::PLAIN);
        let (cx, cy) = ((x + w - 8.).max(x + PAD + text + 6.), y + h / 2.);
        let points = if button.spec.filtered {
            // A funnel, as on the table's own buttons.
            vec![
                (cx - 4., cy - 4.),
                (cx + 4., cy - 4.),
                (cx + 1., cy),
                (cx + 1., cy + 4.),
                (cx - 1., cy + 3.),
                (cx - 1., cy),
            ]
        } else {
            vec![(cx - 2.9, cy - 1.4), (cx + 2.9, cy - 1.4), (cx, cy + 1.8)]
        };
        marks.push(Mark::Polygon {
            points,
            fill: 0x404040,
        });
    }
}

/// Says how to build a chart of a table without fields.
pub(super) fn draw_empty(chart: &Chart, (w, h): (f32, f32), marks: &mut Vec<Mark>) {
    let look = chart.look();
    marks.push(look.legend.mark(w / 2., h * 0.17, EMPTY, Align::Center));
}

impl Chart {
    /// Whether the kind of chart `kind` can be a PivotChart: Excel makes
    /// none of scatter, bubble and stock charts nor of the kinds of 2016.
    pub fn pivot_takes(kind: &PlotKind) -> bool {
        !matches!(
            kind,
            PlotKind::Scatter { .. }
                | PlotKind::Bubble { .. }
                | PlotKind::Stock
                | PlotKind::Extended(_)
        )
    }

    /// Whether the chart's legend has the items of its first series rather
    /// than its series.
    pub(crate) fn has_points_in_legend(&self) -> bool {
        matches!(
            self.plots.first().map(|p| &p.kind),
            Some(PlotKind::Pie { .. })
        )
    }

    /// The looks of a PivotChart's formats as they are now: those changed
    /// since the table was last followed are its series' own.
    pub fn pivot_formats(&self) -> Vec<(u32, usize, Series)> {
        let Some(link) = &self.pivot else {
            return Vec::new();
        };
        let mut formats = link.formats.clone();
        for (number, plot, now) in self.shown_formats() {
            let was = link.shown.iter().find(|(n, _, _)| *n == number);
            let known = formats.iter().position(|(n, _, _)| *n == number);
            if was.is_some_and(|(_, _, was)| drawn_alike(was, &now)) {
                continue;
            }
            match known {
                Some(at) => formats[at] = (number, plot, now),
                None => formats.push((number, plot, now)),
            }
        }
        formats
    }

    /// The looks of the series the chart shows, by the format each has;
    /// one in the colour of its place has none of its own.
    pub(crate) fn shown_formats(&self) -> Vec<(u32, usize, Series)> {
        let Some(link) = &self.pivot else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (p, plot) in self.plots.iter().enumerate() {
            for series in &plot.series {
                let worn = link.worn.get(series.index as usize).copied().flatten();
                let Some(number) = worn else { continue };
                let mut look = series.clone();
                let own = self.automatic_color(series.index);
                let mut colors = [series.fill, series.line].into_iter().flatten();
                if colors.all(|c| c == own) {
                    (look.fill, look.line) = (None, None);
                }
                look.point_fills.clear();
                out.push((number, p, look));
            }
        }
        out
    }

    /// The chart with its series reading nothing but what they last read.
    pub(super) fn reading_nothing(&self) -> Self {
        let mut chart = self.clone();
        chart.pivot = None;
        for s in chart.plots.iter_mut().flat_map(|p| &mut p.series) {
            let sources = [&mut s.name, &mut s.categories, &mut s.values];
            for source in sources.into_iter().flatten() {
                source.formula = None;
            }
        }
        chart
    }

    /// A series with no colour of its own, as the chart's form has them.
    pub(crate) fn dressed_series(&self) -> Series {
        self.form()
            .unwrap_or(ChartForm::ClusteredColumn)
            .dressed_series()
    }
}

impl ChartForm {
    /// A series with no colour of its own, as the form has them.
    pub(crate) fn dressed_series(self) -> Series {
        let mut series = Series::default();
        self.dress(&mut series);
        series
    }

    /// The form's plots without a series yet.
    pub(crate) fn empty_plots(self) -> Vec<Plot> {
        self.plots(Vec::new())
    }
}
