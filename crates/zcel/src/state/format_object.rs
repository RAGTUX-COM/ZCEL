//! What the Format Shape pane shows of the selected objects, and the
//! changes it makes to them (`docs/design.md`, 3.19). A page is a list of
//! sections, a section a list of rows, a row one control with its value:
//! plain data, so that what each control says and does is tested without a
//! window. `workbook/format_pane.rs` draws the rows and hands what the
//! user does to [`GridState::set_format`]; each change is one undoable
//! step.
//!
//! Of several objects a value that is not the same for all is shown as
//! none, and a change is made to all of them.

use zcel_core::shape::color::ShapeColor;
use zcel_core::shape::text::{RunLook, TextAnchor, TextBody, TextFit, TextWay};
use zcel_core::shape::{Fill, LineLook, Object, ObjectKind, Shape};
use zcel_core::{Drawing, DrawingId, DrawingKind, Follows};
use zcel_io::shapes::{BodyEdit, EffectKind, EffectPart, ShapeEdit};

use super::GridState;

mod chart_part;
mod effects;
mod paint;
mod picture;
pub use picture::format_effects;
mod size;

pub use chart_part::ChartWhat;
pub(crate) use paint::{PATTERNS, same_color};

/// EMU to the inch and to the point.
const INCH: f64 = 914_400.;
const POINT: f64 = 12_700.;
/// Pixels to the inch, at 100%.
const PIXELS: f64 = 96.;

/// A page of the pane, behind one of its pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FormatPage {
    FillLine,
    Effects,
    Size,
    Picture,
    TextFill,
    TextEffects,
    TextBox,
    /// What is of a part of a chart and no other: Series Options, Axis
    /// Options, called so.
    Options,
}

impl FormatPage {
    pub const fn title(self) -> &'static str {
        match self {
            Self::FillLine => "Fill & Line",
            Self::Effects => "Effects",
            Self::TextEffects => "Text Effects",
            Self::Size => "Size & Properties",
            Self::Picture => "Picture",
            Self::TextFill => "Text Fill & Outline",
            Self::TextBox => "Textbox",
            Self::Options => "Options",
        }
    }

    /// Whether it is under Text Options.
    pub const fn is_text(self) -> bool {
        matches!(self, Self::TextFill | Self::TextEffects | Self::TextBox)
    }
}

/// What of an object is painted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    Fill,
    Line,
    TextFill,
    TextLine,
}

/// What a control of the pane is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum What {
    /// Words with nothing to set.
    Words,
    Height,
    Width,
    Rotation,
    ScaleHeight,
    ScaleWidth,
    KeepRatio,
    OfOriginal,
    ResetSize,
    Follows,
    Prints,
    Locked,
    TextLocked,
    TextPlace,
    TextWay,
    Grow,
    Overflow,
    /// Left, top, right and bottom.
    Margin(usize),
    Wrap,
    Columns,
    /// None, one colour, several...
    Paint(Part),
    Color(Part),
    Transparency(Part),
    GradientPreset(Part),
    GradientType(Part),
    GradientDirection(Part),
    GradientAngle(Part),
    /// Which stop is chosen.
    Stop(Part),
    AddStop(Part),
    RemoveStop(Part),
    StopColor(Part),
    StopPosition(Part),
    StopTransparency(Part),
    StopBrightness(Part),
    TurnsWithShape,
    Pattern,
    Foreground,
    Background,
    LineWidth(Part),
    Compound,
    Dash(Part),
    Cap,
    Join,
    /// At the line's start or its end.
    HeadKind(bool),
    HeadSize(bool),
    EffectPreset(EffectKind),
    EffectColor(EffectKind),
    Effect(EffectKind, EffectPart),
    /// The same of the letters.
    TextEffectPreset(EffectKind),
    TextEffectColor(EffectKind),
    TextEffect(EffectKind, EffectPart),
    Sharpness,
    Brightness,
    Contrast,
    Saturation,
    Temperature,
    PictureTransparency,
    ResetCorrections,
    ImageWidth,
    ImageHeight,
    ImageAcross,
    ImageDown,
    CropWidth,
    CropHeight,
    CropLeft,
    CropTop,
    Across,
    Down,
    SlicerLocked,
    SlicerColumns,
    ButtonHeight,
    ButtonWidth,
    /// Of a part of a chart.
    Chart(ChartWhat),
    /// What Excel has and zcel does not: shown, and not to be set.
    Missing(&'static str),
}

/// What a control is set to.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Number(f64),
    On(bool),
    Choice(usize),
    Color(ShapeColor),
    Text(String),
    Press,
}

/// What a number counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Inches,
    /// The number is of hundredths.
    Percent,
    Degrees,
    Points,
    Count,
    /// Any number at all, of an axis.
    Plain,
}

impl Unit {
    /// `value` as the pane shows it.
    pub fn show(self, value: f64) -> String {
        let round = |v: f64, places: f64| {
            let v = (v * places).round() / places;
            if v == 0. { 0. } else { v }
        };
        match self {
            Self::Inches => format!("{}\"", round(value, 100.)),
            Self::Percent => format!("{}%", round(value, 1.)),
            Self::Degrees => format!("{}\u{b0}", round(value, 10.)),
            Self::Points => format!("{} pt", round(value, 100.)),
            Self::Count => format!("{}", round(value, 1.)),
            // Without the dust that dividing and adding leave.
            Self::Plain => {
                let value: f64 = format!("{value:.12e}").parse().unwrap_or(value);
                match value.abs() {
                    1e15.. => format!("{value:e}"),
                    _ => format!("{}", value + 0.),
                }
            }
        }
    }

    /// What is typed as a value: a number, or for lengths one with the
    /// name of its unit.
    pub fn parse(self, typed: &str) -> Option<f64> {
        let typed = typed.trim().to_lowercase().replace(',', ".");
        if self == Self::Plain {
            return typed.parse().ok().filter(|v: &f64| v.is_finite());
        }
        let cut = typed
            .char_indices()
            .find(|(_, c)| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+')))
            .map_or(typed.len(), |(at, _)| at);
        let (number, name) = typed.split_at(cut);
        let number: f64 = number.parse().ok()?;
        // In points.
        let length = |own: f64| match name.trim() {
            "" => Some(own),
            "\"" | "in" => Some(72.),
            "cm" => Some(72. / 2.54),
            "mm" => Some(72. / 25.4),
            "pt" => Some(1.),
            "px" => Some(0.75),
            _ => None,
        };
        let plain = |names: &[&str]| names.contains(&name.trim()).then_some(number);
        let value = match self {
            Self::Inches => number * length(72.)? / 72.,
            Self::Points => number * length(1.)?,
            Self::Percent => plain(&["", "%"])?,
            Self::Degrees => plain(&["", "\u{b0}"])?,
            Self::Count => plain(&[""])?.round(),
            Self::Plain => number,
        };
        value.is_finite().then_some(value)
    }
}

/// A number the user types or steps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Number {
    /// None when the objects differ.
    pub value: Option<f64>,
    pub unit: Unit,
    pub least: f64,
    pub most: f64,
    pub step: f64,
    /// With a slider beside it.
    pub slider: bool,
}

impl Number {
    /// The value one press of an arrow away, on a whole number of steps
    /// where it was not.
    pub fn stepped(&self, up: bool) -> f64 {
        let now = self.value.unwrap_or(self.least.max(0.));
        let steps = now / self.step;
        let to = if up {
            (steps + 1e-6).floor() + 1.
        } else {
            (steps - 1e-6).ceil() - 1.
        };
        // Whole steps say no more places than a step has.
        self.bound((to * self.step * 1e6).round() / 1e6)
    }

    pub fn bound(&self, value: f64) -> f64 {
        value.clamp(self.least, self.most)
    }

    pub fn shown(&self) -> String {
        self.value.map_or_else(String::new, |v| self.unit.show(v))
    }
}

/// A control and what it shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Control {
    /// The name of the rows after it.
    Heading,
    Text(String),
    Number(Number),
    /// Words the user types.
    Edit(String),
    Check(Option<bool>),
    /// The names, and whether each can be chosen.
    Radios(Vec<(&'static str, bool)>, Option<usize>),
    Combo(Vec<&'static str>, Option<usize>),
    /// None when the objects differ.
    Color(Option<ShapeColor>),
    Button,
    /// The stops of a gradient and the one chosen.
    Stops(Vec<(f64, ShapeColor)>, usize),
    /// The patterns, in two colours, and the one chosen.
    Patterns(ShapeColor, ShapeColor, Option<usize>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub what: What,
    pub label: &'static str,
    pub enabled: bool,
    pub control: Control,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub title: &'static str,
    pub rows: Vec<Row>,
}

/// What the pane keeps that the book does not.
#[derive(Debug, Clone, PartialEq)]
pub struct FormatMemory {
    /// The stop of a gradient that is chosen.
    pub stop: usize,
    /// Scale is of a picture's own size, not of the one it had when it was
    /// selected.
    of_original: bool,
    /// The selected objects and their sizes when they were selected, in
    /// pixels at 100%.
    sizes: Vec<(DrawingId, (f64, f64))>,
}

impl Default for FormatMemory {
    fn default() -> Self {
        Self {
            stop: 0,
            of_original: true,
            sizes: Vec::new(),
        }
    }
}

fn row(what: What, label: &'static str, control: Control) -> Row {
    Row {
        what,
        label,
        enabled: true,
        control,
    }
}

impl Row {
    fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// Rows of what Excel has and zcel does not.
fn missing(rows: &[(&'static str, Control)]) -> Vec<Row> {
    rows.iter()
        .map(|(label, control)| row(What::Missing(label), label, control.clone()).enabled(false))
        .collect()
}

fn number(value: Option<f64>, unit: Unit, (least, most): (f64, f64), step: f64) -> Control {
    Control::Number(Number {
        value,
        unit,
        least,
        most,
        step,
        slider: false,
    })
}

fn slider(value: Option<f64>, unit: Unit, (least, most): (f64, f64), step: f64) -> Control {
    Control::Number(Number {
        value,
        unit,
        least,
        most,
        step,
        slider: true,
    })
}

/// The value all of `values` are; none when they differ or there is none.
fn same<T: PartialEq>(values: impl IntoIterator<Item = T>) -> Option<T> {
    let mut values = values.into_iter();
    let first = values.next()?;
    values.all(|v| v == first).then_some(first)
}

/// The shapes `object` is, a group's members each.
fn leaves<'a>(object: &'a Object, out: &mut Vec<&'a Shape>) {
    match &object.kind {
        ObjectKind::Shape(shape) => out.push(shape),
        ObjectKind::Group { members, .. } => members.iter().for_each(|m| leaves(m, out)),
        ObjectKind::Unknown(_) => {}
    }
}

/// How the first letters of a shape look.
fn letters(shape: &Shape) -> RunLook {
    let first = shape.text.as_ref().and_then(|t| t.paragraphs.first());
    first.map_or_else(RunLook::default, |p| {
        p.runs.first().map_or(&p.end, |r| &r.look).clone()
    })
}

impl GridState {
    /// What the pane is called: after what is selected.
    pub fn format_title(&self) -> &'static str {
        if let Some(title) = self.part_title() {
            return title;
        }
        match self.selected_drawing().map(|d| &d.kind) {
            Some(DrawingKind::Picture(_)) => "Format Picture",
            Some(DrawingKind::Slicer(_)) => "Format Slicer",
            Some(DrawingKind::Timeline(_)) => "Format Timeline",
            _ => "Format Shape",
        }
    }

    /// The pages of the pane for what is selected, those of Text Options
    /// or the others. There are none of Text Options for what has no text.
    pub fn format_pages(&self, text: bool) -> Vec<FormatPage> {
        if let Some(pages) = self.part_pages(text) {
            return pages;
        }
        let drawings = self.format_drawings();
        if text {
            let takes = !drawings.is_empty()
                && drawings
                    .iter()
                    .all(|d| self.format_shapes_of(d).iter().any(|s| holds_text(s)));
            return match takes {
                true => vec![
                    FormatPage::TextFill,
                    FormatPage::TextEffects,
                    FormatPage::TextBox,
                ],
                false => Vec::new(),
            };
        }
        let of = |kind: fn(&DrawingKind) -> bool| {
            !drawings.is_empty() && drawings.iter().all(|d| kind(&d.kind))
        };
        let mut pages = vec![FormatPage::FillLine, FormatPage::Effects, FormatPage::Size];
        if of(|k| matches!(k, DrawingKind::Picture(_))) {
            pages.push(FormatPage::Picture);
        } else if !drawings.is_empty()
            && !of(|k| matches!(k, DrawingKind::Shape(_) | DrawingKind::Picture(_)))
        {
            return vec![FormatPage::Size];
        }
        pages
    }

    /// What `page` shows of the selected objects. Without any its controls
    /// are there, and none can be used.
    pub fn format_sections(&self, page: FormatPage, memory: &FormatMemory) -> Vec<Section> {
        if let Some(sections) = self.part_sections(page, memory) {
            return sections;
        }
        let mut sections = match page {
            FormatPage::FillLine => self.fill_line_sections(memory),
            FormatPage::Effects => self.effect_sections(),
            FormatPage::Size => self.size_sections(memory),
            FormatPage::Picture => self.picture_sections(),
            FormatPage::TextFill => self.text_fill_sections(memory),
            FormatPage::TextEffects => self.text_effect_sections(),
            FormatPage::TextBox => vec![self.text_box_section()],
            FormatPage::Options => Vec::new(),
        };
        if self.format_drawings().is_empty() {
            for row in sections.iter_mut().flat_map(|s| &mut s.rows) {
                row.enabled = false;
            }
        }
        sections
    }

    /// Brings `memory` in step with what is selected.
    pub fn follow_format(&self, memory: &mut FormatMemory) {
        let drawings = self.format_drawings();
        if drawings.len() == memory.sizes.len()
            && drawings
                .iter()
                .zip(&memory.sizes)
                .all(|(d, (id, _))| d.id == *id)
        {
            return;
        }
        memory.stop = 0;
        memory.sizes = drawings.iter().map(|d| (d.id, self.own_size(d))).collect();
    }

    /// Does what the user did with a control: one undoable step, or none
    /// when it changes only `memory`. Says whether the book changed.
    pub fn set_format(&mut self, memory: &mut FormatMemory, what: What, value: Value) -> bool {
        if self.format_drawings().is_empty() {
            return false;
        }
        if let Some(changed) = self.set_part_format(memory, what, &value) {
            return changed;
        }
        match what {
            What::Chart(_) => false,
            What::Words | What::Missing(_) | What::Columns => false,
            What::Prints | What::Locked | What::TextLocked | What::KeepRatio => {
                let Value::On(on) = value else { return false };
                self.set_rules(|rules| {
                    *match what {
                        What::Prints => &mut rules.prints,
                        What::Locked => &mut rules.locked,
                        What::TextLocked => &mut rules.text_locked,
                        _ => &mut rules.keeps_ratio,
                    } = on;
                })
            }
            What::Follows => {
                let ways = [Follows::MoveAndSize, Follows::Move, Follows::Stay];
                let Value::Choice(to) = value else {
                    return false;
                };
                ways.get(to).is_some_and(|way| self.set_follows(*way))
            }
            What::TextPlace
            | What::TextWay
            | What::Grow
            | What::Overflow
            | What::Margin(_)
            | What::Wrap => self
                .body_edit(what, value)
                .is_some_and(|edit| self.edit_shapes(&[ShapeEdit::Body(edit)])),
            What::Height
            | What::Width
            | What::Rotation
            | What::ScaleHeight
            | What::ScaleWidth
            | What::OfOriginal
            | What::ResetSize
            | What::Across
            | What::Down
            | What::SlicerLocked
            | What::SlicerColumns
            | What::ButtonHeight
            | What::ButtonWidth => self.set_size(memory, what, value),
            What::EffectPreset(_)
            | What::EffectColor(_)
            | What::Effect(..)
            | What::TextEffectPreset(_)
            | What::TextEffectColor(_)
            | What::TextEffect(..) => self.set_effect(what, value),
            // Its image is made anew: `format_effects`.
            What::Sharpness
            | What::Brightness
            | What::Contrast
            | What::Saturation
            | What::Temperature
            | What::ResetCorrections => false,
            What::PictureTransparency
            | What::ImageWidth
            | What::ImageHeight
            | What::ImageAcross
            | What::ImageDown
            | What::CropWidth
            | What::CropHeight
            | What::CropLeft
            | What::CropTop => self.set_picture_format(what, value),
            _ => self.set_paint(memory, what, value),
        }
    }

    fn format_drawings(&self) -> Vec<&Drawing> {
        let ids = self.selected_drawings();
        self.drawings().filter(|d| ids.contains(&d.id)).collect()
    }

    fn format_shapes_of<'a>(&self, drawing: &'a Drawing) -> Vec<&'a Shape> {
        let mut out = Vec::new();
        if let DrawingKind::Shape(object) | DrawingKind::Picture(object) = &drawing.kind {
            leaves(object, &mut out);
        }
        out
    }

    /// The shapes selected, each one of a group too.
    fn format_shapes(&self) -> Vec<&Shape> {
        let drawings = self.format_drawings();
        drawings
            .into_iter()
            .flat_map(|d| self.format_shapes_of(d))
            .collect()
    }

    // ---- The text in its shape -----------------------------------------

    fn text_box_section(&self) -> Section {
        let shapes = self.format_shapes();
        let bodies: Vec<TextBody> = shapes
            .iter()
            .filter(|s| holds_text(s))
            .map(|s| s.text.clone().unwrap_or_default())
            .collect();
        let of = |f: &dyn Fn(&TextBody) -> usize| same(bodies.iter().map(f));
        let on = |f: &dyn Fn(&TextBody) -> bool| match bodies.is_empty() {
            true => Some(false),
            false => same(bodies.iter().map(f)),
        };
        let way = same(bodies.iter().map(|b| b.way)).unwrap_or(TextWay::Across);
        let places = match way {
            TextWay::Across => vec![
                "Top",
                "Middle",
                "Bottom",
                "Top Centered",
                "Middle Centered",
                "Bottom Centered",
            ],
            TextWay::Down => vec![
                "Right",
                "Center",
                "Left",
                "Right Middle",
                "Center Middle",
                "Left Middle",
            ],
            // Stacked, the lines go from the left as Excel first has them.
            TextWay::Up | TextWay::Stacked => vec![
                "Left",
                "Center",
                "Right",
                "Left Middle",
                "Center Middle",
                "Right Middle",
            ],
        };
        let place = |b: &TextBody| b.anchor as usize + if b.centered { 3 } else { 0 };
        let margin = |side: usize, label: &'static str| {
            let value = same(bodies.iter().map(|b| b.insets[side])).map(|v| v as f64 / INCH);
            row(
                What::Margin(side),
                label,
                number(value, Unit::Inches, (0., 22.), 0.1),
            )
        };
        let mut rows = vec![
            row(
                What::TextPlace,
                // Text that is turned has its lines side by side.
                match way {
                    TextWay::Across => "Vertical alignment",
                    _ => "Horizontal alignment",
                },
                Control::Combo(places, of(&place)),
            ),
            row(
                What::TextWay,
                "Text direction",
                Control::Combo(
                    vec![
                        "Horizontal",
                        "Rotate all text 90\u{b0}",
                        "Rotate all text 270\u{b0}",
                        "Stacked",
                    ],
                    of(&|b| b.way as usize),
                ),
            ),
            row(
                What::Grow,
                "Resize shape to fit text",
                Control::Check(on(&|b| b.fit == TextFit::Grow)),
            ),
            row(
                What::Overflow,
                "Allow text to overflow shape",
                Control::Check(on(&|b| !b.clip_down && !b.clip_across)),
            ),
            margin(0, "Left margin"),
            margin(2, "Right margin"),
            margin(1, "Top margin"),
            margin(3, "Bottom margin"),
            row(
                What::Wrap,
                "Wrap text in shape",
                Control::Check(match bodies.is_empty() {
                    true => Some(true),
                    false => on(&|b| b.wrap),
                }),
            ),
        ];
        for row in &mut rows {
            row.enabled = !bodies.is_empty();
        }
        rows.push(row(What::Columns, "Columns\u{2026}", Control::Button).enabled(false));
        Section {
            title: "Text Box",
            rows,
        }
    }

    fn body_edit(&self, what: What, value: Value) -> Option<BodyEdit> {
        Some(match (what, value) {
            (What::TextPlace, Value::Choice(to)) => {
                let anchors = [TextAnchor::Top, TextAnchor::Middle, TextAnchor::Bottom];
                BodyEdit::Place(anchors[to % 3], to >= 3)
            }
            (What::TextWay, Value::Choice(to)) => {
                let ways = [
                    TextWay::Across,
                    TextWay::Down,
                    TextWay::Up,
                    TextWay::Stacked,
                ];
                BodyEdit::Way(*ways.get(to)?)
            }
            (What::Grow, Value::On(on)) => BodyEdit::Grow(on),
            (What::Overflow, Value::On(on)) => BodyEdit::Overflow(on),
            (What::Wrap, Value::On(on)) => BodyEdit::Wrap(on),
            (What::Margin(side), Value::Number(v)) => {
                BodyEdit::Margin(side, (v.clamp(0., 22.) * INCH).round() as i64)
            }
            _ => return None,
        })
    }
}

/// Whether a shape can have text: lines and pictures have none.
fn holds_text(shape: &Shape) -> bool {
    !shape.is_picture && !is_line(shape)
}

fn is_line(shape: &Shape) -> bool {
    use zcel_core::shape::geometry::Geometry;
    matches!(&shape.geometry, Geometry::Preset { name, .. } if zcel_io::shapes::is_line(name))
}

/// Where a shape's own line, or the one its style names, says something.
fn line_says<'a, T>(
    shape: &'a Shape,
    themes: &'a [LineLook],
    of: impl Fn(&'a LineLook) -> Option<T>,
) -> Option<T> {
    of(&shape.line).or_else(|| {
        let index = shape.style.as_ref()?.line.0.checked_sub(1)?;
        of(themes.get(index)?)
    })
}

/// `fill` of a theme with the colour it was asked for in put in.
fn asked_in(fill: &Fill, asked: &ShapeColor) -> Fill {
    use zcel_core::shape::color::ColorBase;
    let put = |color: &ShapeColor| match color.base {
        ColorBase::Asked => {
            let mut out = asked.clone();
            out.changes.extend(color.changes.iter().copied());
            out
        }
        _ => color.clone(),
    };
    match fill {
        Fill::Solid(color) => Fill::Solid(put(color)),
        Fill::Gradient(gradient) => {
            let mut out = gradient.clone();
            for (_, color) in &mut out.stops {
                *color = put(color);
            }
            Fill::Gradient(out)
        }
        Fill::Pattern { name, ink, ground } => Fill::Pattern {
            name: name.clone(),
            ink: put(ink),
            ground: put(ground),
        },
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests;
