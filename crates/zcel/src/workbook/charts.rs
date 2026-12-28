//! Charts in the window: Insert > Chart and the ribbon's chart buttons,
//! which make a chart of the selection, and the Edit Chart dialog, which
//! changes a chart's kind, title, legend and palette (Excel's Change
//! Colors), adds and removes series and sets the ranges they read (typed,
//! or picked by dragging over the grid, on any sheet, as Excel's range picker does),
//! their colours, line widths and markers, the colours of single bars and
//! slices, and the axes' titles (written, or read from a cell), bounds,
//! units, formats and gridlines, the secondary value axis' too, and how
//! a chart in three dimensions is turned (Excel's 3-D Rotation). Charts
//! are drawn, moved and resized as drawings (`drawings.rs`).

use gpui::{
    Context, Div, FocusHandle, Menu, MenuItem, ScrollHandle, SharedString, Stateful, Window,
    actions, div, prelude::*, px, rgb,
};
use zcel_core::chart::solid::BarShape;
use zcel_core::chart::{
    AxisField, AxisPart, Blanks, Chart, ChartChoice, ChartForm, ChartType, LegendPos, PlotKind,
    Series, SeriesPart, Source, ViewField, palette,
};
use zcel_core::{CellRange, DrawingId, SheetId, TextBuffer};

use super::document::Notice;
use super::insert_chart::InsertChart;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Line, Workbook, colors, dialog, widgets};
use crate::workbook::tokens;

actions!(zcel, [EditChart, InsertChartSheet]);

const DIALOG_W: f32 = 500.;
const PICKER_W: f32 = 460.;
const DIALOG_CONTEXT: &str = "ChartDialog";
const LABEL_W: f32 = 76.;
/// The labels of 3-D Rotation, which are longer.
const VIEW_LABEL_W: f32 = 130.;
/// The combo boxes, and a cell of the gallery of chart types.
const COMBO_W: f32 = 160.;
const TYPE_W: f32 = 86.;
/// How many of the kinds of chart stand in a row.
const TYPE_COLUMNS: usize = 5;
const SWATCH: f32 = 14.;

/// Excel's standard colours, offered after the theme's accents.
const STANDARD_COLORS: [u32; 10] = [
    0xC00000, 0xFF0000, 0xFFC000, 0xFFFF00, 0x92D050, 0x00B050, 0x00B0F0, 0x0070C0, 0x002060,
    0x7030A0,
];

/// Line widths offered, in points: Excel's from 3/4 to 4 1/2.
const LINE_WIDTHS: [f32; 5] = [0.75, 1.5, 2.25, 3., 4.5];

/// The axis fields in the order the dialog has them.
const AXIS_FIELDS: [(AxisPart, AxisField); 21] = [
    (AxisPart::Category, AxisField::Title),
    (AxisPart::Category, AxisField::Min),
    (AxisPart::Category, AxisField::Max),
    (AxisPart::Category, AxisField::MajorUnit),
    (AxisPart::Category, AxisField::Format),
    (AxisPart::Category, AxisField::LogBase),
    (AxisPart::Value, AxisField::Title),
    (AxisPart::Value, AxisField::Min),
    (AxisPart::Value, AxisField::Max),
    (AxisPart::Value, AxisField::MajorUnit),
    (AxisPart::Value, AxisField::LogBase),
    (AxisPart::Value, AxisField::Crossed),
    (AxisPart::Value, AxisField::Format),
    (AxisPart::SecondaryValue, AxisField::Title),
    (AxisPart::SecondaryValue, AxisField::Min),
    (AxisPart::SecondaryValue, AxisField::Max),
    (AxisPart::SecondaryValue, AxisField::MajorUnit),
    (AxisPart::SecondaryValue, AxisField::LogBase),
    (AxisPart::SecondaryValue, AxisField::Format),
    (AxisPart::SecondaryCategory, AxisField::Title),
    (AxisPart::SecondaryCategory, AxisField::Format),
];

/// How many of a palette's colours its swatch shows.
const PALETTE_SWATCHES: u32 = 5;
/// The width of a tone of a palette's strip, and of the cell that holds
/// the strip inside its border.
const PALETTE_TONE_W: f32 = 7.;
const PALETTE_CELL_W: f32 = PALETTE_SWATCHES as f32 * PALETTE_TONE_W + 2. * tokens::STROKE_THIN;
/// How many of the Monochromatic palettes stand in a row: the thirteen
/// are two rows, where one row would be wider than the dialog.
const MONO_COLUMNS: usize = 7;

/// What a row of colour swatches colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Paint {
    /// A series, by its index.
    Series(u32),
    /// A point of a series (a bar, a column or a slice).
    Point(u32, u32),
}

/// One text field of the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Title,
    Axis(AxisPart, AxisField),
    /// A setting of 3-D Rotation.
    View(ViewField),
    /// A series, by its index, which stays through a change of kind and
    /// series coming and going.
    Series(u32, SeriesPart),
}

/// What the dialog changes of a series' look, by its index.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Look {
    color: Option<Option<u32>>,
    width: Option<Option<f32>>,
    markers: Option<bool>,
}

/// A range being picked on the grid for a field.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pick {
    field: usize,
    /// The field's text before, for Esc.
    before: String,
}

pub(super) struct ChartDialog {
    id: DrawingId,
    /// The sheet the chart is on, gone back to after picking on another.
    home: SheetId,
    /// The chart as it was, with the series added and taken away: each
    /// kind picked is made from it, so that trying a kind that cannot
    /// hold what the chart has takes nothing.
    base: Chart,
    kind: Option<ChartType>,
    /// The chart of the kind picked as its style draws that kind (its
    /// series' lines and markers), which the kind takes.
    kind_look: Option<Chart>,
    legend: Option<LegendPos>,
    gridlines: bool,
    /// What blank cells are picked to be, if anything was.
    blanks: Option<Blanks>,
    /// The palette picked (Change Colors), if one was.
    palette: Option<u32>,
    /// Right Angle Axes and Autoscale ticked or not, and the shape of
    /// the columns picked, of a chart in three dimensions.
    right_angle: Option<bool>,
    autoscale: Option<bool>,
    bar_shape: Option<BarShape>,
    looks: Vec<(u32, Look)>,
    /// Points given a colour (or their automatic one), by series index
    /// and point.
    point_looks: Vec<(u32, u32, Option<u32>)>,
    /// The point whose colour is being picked, for each series.
    points: Vec<(u32, u32)>,
    /// Series added here, which must be given values.
    added: Vec<u32>,
    /// The chart as edited so far, made from the above: what is drawn
    /// and what the fields start from. The text fields go in on OK.
    chart: Chart,
    /// Each field and its text; the one being typed in is in `buffer`.
    fields: Vec<(Field, String)>,
    current: usize,
    buffer: TextBuffer,
    error: Option<String>,
    pick: Option<Pick>,
    /// Where the dialog's body is scrolled to.
    scroll: ScrollHandle,
}

/// `chart` (of a new kind) drawn as `look`, the same chart as its style
/// draws it: each plot's kind and each series' lines and markers.
fn take_look(chart: &mut Chart, look: &Chart) {
    chart.style = look.style;
    for (plot, theirs) in chart.plots.iter_mut().zip(&look.plots) {
        plot.kind = theirs.kind.clone();
        for s in &mut plot.series {
            if let Some(t) = theirs.series.iter().find(|t| t.index == s.index) {
                s.markers = t.markers;
                s.line_width = t.line_width;
                s.no_line = t.no_line;
            }
        }
    }
}

fn source_input(s: Option<&Source>) -> String {
    s.map(Source::input).unwrap_or_default()
}

fn series_fields(chart: &Chart, index: u32) -> Vec<(Field, String)> {
    let Some(s) = chart.all_series().find(|s| s.index == index) else {
        return Vec::new();
    };
    vec![
        (
            Field::Series(index, SeriesPart::Name),
            source_input(s.name.as_ref()),
        ),
        (
            Field::Series(index, SeriesPart::Categories),
            source_input(s.categories.as_ref()),
        ),
        (
            Field::Series(index, SeriesPart::Values),
            source_input(s.values.as_ref()),
        ),
        (
            Field::Series(index, SeriesPart::Sizes),
            // Sizes written in the chart are Excel's for bubbles all alike.
            source_input(s.sizes.as_ref().filter(|s| s.formula.is_some())),
        ),
    ]
}

/// What `part` of a series is read from.
fn part_source(s: &Series, part: SeriesPart) -> Option<&Source> {
    match part {
        SeriesPart::Name => s.name.as_ref(),
        SeriesPart::Categories => s.categories.as_ref(),
        SeriesPart::Values => s.values.as_ref(),
        SeriesPart::Sizes => s.sizes.as_ref().filter(|s| s.formula.is_some()),
    }
}

/// Whether the chart's points stand at numbers along x.
fn has_x_values(chart: &Chart) -> bool {
    chart.plots.first().is_some_and(|p| p.kind.has_x_values())
}

impl ChartDialog {
    fn new(id: DrawingId, home: SheetId, chart: Chart) -> Self {
        let mut fields = vec![(Field::Title, chart.title_input())];
        fields.extend(
            AXIS_FIELDS
                .iter()
                .map(|&(a, f)| (Field::Axis(a, f), chart.axis_input(a, f))),
        );
        fields.extend(ViewField::ALL.map(|f| (Field::View(f), chart.view_input(f))));
        for s in chart.all_series() {
            fields.extend(series_fields(&chart, s.index));
        }
        let mut buffer = TextBuffer::new(fields[0].1.clone());
        buffer.select_all();
        Self {
            id,
            home,
            legend: chart.legend,
            gridlines: chart.value_axis.gridlines,
            base: chart.clone(),
            kind: None,
            kind_look: None,
            blanks: None,
            palette: None,
            right_angle: None,
            autoscale: None,
            bar_shape: None,
            looks: Vec::new(),
            point_looks: Vec::new(),
            points: Vec::new(),
            added: Vec::new(),
            chart,
            fields,
            current: 0,
            buffer,
            error: None,
            pick: None,
            scroll: ScrollHandle::new(),
        }
    }

    /// Makes `chart` again from what has been picked.
    fn rebuild(&mut self) {
        let mut chart = self.base.clone();
        if let Some(kind) = self.kind {
            chart.set_type(kind);
            if let Some(look) = &self.kind_look {
                take_look(&mut chart, look);
            }
        }
        if let Some(palette) = self.palette {
            chart.set_palette(palette);
        }
        chart.legend = self.legend;
        chart.value_axis.gridlines = self.gridlines;
        chart.blanks = self.blanks.unwrap_or(chart.blanks);
        if let Some(on) = self.right_angle {
            chart.set_right_angle_axes(on);
        }
        if let Some(on) = self.autoscale {
            chart.set_autoscale(on);
        }
        if let Some(shape) = self.bar_shape {
            chart.set_bar_shape(shape);
        }
        for (index, look) in &self.looks {
            let Some(n) = position(&chart, *index) else {
                continue;
            };
            if let Some(color) = look.color {
                chart.set_series_color(n, color);
            }
            if let Some(width) = look.width {
                chart.set_series_line_width(n, width);
            }
            if let Some(markers) = look.markers {
                chart.set_series_markers(n, markers);
            }
        }
        for &(index, point, color) in &self.point_looks {
            if let Some(n) = position(&chart, index) {
                chart.set_point_color(n, point, color);
            }
        }
        // An automatic title follows the kind and the number of series,
        // while nothing was typed in its place.
        let (was, now) = (self.chart.title_input(), chart.title_input());
        if was != now {
            if self.current == 0 && self.buffer.text() == was {
                self.buffer = TextBuffer::new(now.clone());
            }
            if self.fields[0].1 == was {
                self.fields[0].1 = now;
            }
        }
        self.chart = chart;
    }

    /// Whether `field` is shown for the chart as it is: axes only where
    /// the chart has them, the secondary one only with plots on it, and
    /// bounds and units along the categories only for a scatter chart's x
    /// values, and sizes for bubbles.
    fn shows(&self, field: Field) -> bool {
        match field {
            Field::Axis(AxisPart::SecondaryValue, _) => self.chart.has_secondary_axis(),
            Field::Axis(AxisPart::SecondaryCategory, f) => {
                self.chart.has_secondary_axis()
                    && !self.chart.secondary_category_axis.deleted
                    && matches!(f, AxisField::Title | AxisField::Format)
            }
            // Of the plots that have them drawn.
            Field::Axis(_, AxisField::LogBase | AxisField::Crossed)
                if !matches!(
                    self.chart.plots.first().map(|p| &p.kind),
                    Some(
                        PlotKind::Bar { .. }
                            | PlotKind::Line { .. }
                            | PlotKind::Area { .. }
                            | PlotKind::Stock
                            | PlotKind::Scatter { .. }
                            | PlotKind::Bubble { .. }
                    )
                ) =>
            {
                false
            }
            Field::Axis(axis, f) => {
                self.chart.has_axes()
                    && (axis == AxisPart::Value
                        || matches!(f, AxisField::Title | AxisField::Format)
                        || has_x_values(&self.chart))
            }
            Field::View(f) => self.chart.takes_view_field(f),
            Field::Series(..) if self.follows_table() => false,
            Field::Series(_, SeriesPart::Sizes) => {
                self.chart.chart_type() == Some(ChartType::Bubble)
            }
            _ => true,
        }
    }

    /// Whether the chart is a PivotChart, whose series are its table's:
    /// Excel lets none be added, taken away or read from other cells.
    fn follows_table(&self) -> bool {
        self.chart.pivot.is_some()
    }

    /// Keeps what was typed in the field being typed in.
    fn store(&mut self) {
        self.fields[self.current].1 = self.buffer.text().to_owned();
    }

    /// Moves typing to field `index`, keeping what was typed in the last.
    fn focus_field(&mut self, index: usize) {
        if index == self.current || index >= self.fields.len() {
            return;
        }
        self.store();
        self.current = index;
        self.buffer = TextBuffer::new(self.fields[index].1.clone());
        self.buffer.select_all();
    }

    fn field_index(&self, field: Field) -> Option<usize> {
        self.fields.iter().position(|(f, _)| *f == field)
    }

    /// Makes the chart one of `kind`, from the chart as it was with the
    /// legend, series and looks as picked.
    fn set_type(&mut self, kind: ChartType) {
        let count = self.base.all_series().count();
        if let Some(why) = ChartForm::for_count(kind, count).refusal(count) {
            self.error = Some(why.to_owned());
            return;
        }
        self.kind = Some(kind);
        self.rebuild();
    }

    fn set_legend(&mut self, legend: Option<LegendPos>) {
        self.legend = legend;
        self.rebuild();
    }

    fn set_blanks(&mut self, blanks: Blanks) {
        self.blanks = Some(blanks);
        self.rebuild();
    }

    fn toggle_gridlines(&mut self) {
        self.gridlines = !self.gridlines;
        self.rebuild();
    }

    fn toggle_right_angle(&mut self) {
        let on = self.chart.view.is_some_and(|v| v.right_angle);
        self.right_angle = Some(!on);
        self.rebuild();
    }

    fn toggle_autoscale(&mut self) {
        let on = self.chart.view.is_some_and(|v| v.height.is_none());
        self.autoscale = Some(!on);
        self.rebuild();
    }

    fn set_bar_shape(&mut self, shape: BarShape) {
        self.bar_shape = Some(shape);
        self.rebuild();
    }

    /// Excel's Default Rotation: the fields and the tick as a new chart of
    /// the kind has them.
    fn reset_rotation(&mut self) {
        self.store();
        let mut fresh = self.chart.clone();
        fresh.reset_rotation();
        self.right_angle = fresh.view.map(|v| v.right_angle);
        for f in [ViewField::X, ViewField::Y, ViewField::Perspective] {
            if let Some(at) = self.field_index(Field::View(f)) {
                self.fields[at].1 = fresh.view_input(f);
            }
        }
        self.buffer = TextBuffer::new(self.fields[self.current].1.clone());
        self.rebuild();
    }

    /// What the kind picked takes away from the chart, if anything.
    fn warning(&self) -> Option<String> {
        self.base.type_warning(self.kind?)
    }

    /// Adds a series, as Excel's Add does, and moves typing to its values.
    fn add_series(&mut self) {
        self.store();
        let n = self.base.add_series();
        let Some(index) = self.base.all_series().nth(n).map(|s| s.index) else {
            return;
        };
        self.added.push(index);
        self.rebuild();
        self.fields.extend(series_fields(&self.base, index));
        if let Some(at) = self.field_index(Field::Series(index, SeriesPart::Values)) {
            self.focus_field(at);
        }
    }

    /// Takes the series of `index` out; the last one stays.
    fn remove_series(&mut self, index: u32) -> Result<(), String> {
        if self.base.all_series().count() <= 1 {
            return Err("A chart needs at least one series".to_owned());
        }
        let Some(n) = position(&self.base, index) else {
            return Ok(());
        };
        self.store();
        self.base.remove_series(n);
        self.looks.retain(|(i, _)| *i != index);
        self.point_looks.retain(|(i, _, _)| *i != index);
        self.added.retain(|i| *i != index);
        let current = self.fields[self.current].0;
        self.fields
            .retain(|(f, _)| !matches!(f, Field::Series(i, _) if *i == index));
        self.current = self
            .fields
            .iter()
            .position(|(f, _)| *f == current)
            .unwrap_or(0);
        self.buffer = TextBuffer::new(self.fields[self.current].1.clone());
        self.rebuild();
        Ok(())
    }

    fn look_mut(&mut self, index: u32) -> &mut Look {
        let at = match self.looks.iter().position(|(i, _)| *i == index) {
            Some(at) => at,
            None => {
                self.looks.push((index, Look::default()));
                self.looks.len() - 1
            }
        };
        &mut self.looks[at].1
    }

    /// Gives the series of `index` a colour, or its automatic one.
    fn set_color(&mut self, index: u32, color: Option<u32>) {
        self.look_mut(index).color = Some(color);
        self.rebuild();
    }

    fn set_width(&mut self, index: u32, width: Option<f32>) {
        self.look_mut(index).width = Some(width);
        self.rebuild();
    }

    fn set_markers(&mut self, index: u32, markers: bool) {
        self.look_mut(index).markers = Some(markers);
        self.rebuild();
    }

    /// The kind picked drawn as the chart's style draws it, as Excel's
    /// chart of a new kind is: its series' lines and markers.
    fn adapt_kind(&mut self, book: &zcel_core::Book, sheet: SheetId) {
        self.kind_look = self.kind.map(|kind| {
            let mut chart = self.base.clone();
            chart.set_type(kind);
            zcel_io::chart_in_its_style(&chart, book, sheet)
        });
        self.rebuild();
    }

    /// Gives the chart style `id` of its kind's gallery, as Excel's Chart
    /// Styles does: what the style shows (the legend, axes and gridlines,
    /// data labels) and how it draws the series, colours set by hand
    /// kept. What was picked before is then the chart's, which later picks
    /// start from.
    fn set_style(&mut self, id: u32, book: &zcel_core::Book, sheet: SheetId) {
        let Some(styled) = zcel_io::chart_in_style(&self.chart, id, book, sheet) else {
            return;
        };
        self.base = styled.clone();
        self.kind = None;
        self.kind_look = None;
        self.palette = None;
        self.looks.clear();
        self.point_looks.clear();
        self.legend = styled.legend;
        self.gridlines = styled.value_axis.gridlines;
        self.chart = styled;
    }

    /// Change Colors: the series and slices without colours of their own
    /// take palette `id`'s.
    fn set_palette(&mut self, id: u32) {
        self.palette = Some(id);
        self.rebuild();
    }

    /// The point of the series of `index` whose colour is being picked.
    fn point(&self, index: u32) -> u32 {
        self.points
            .iter()
            .find(|(i, _)| *i == index)
            .map_or(0, |(_, p)| *p)
    }

    fn pick_point(&mut self, index: u32, point: u32) {
        self.points.retain(|(i, _)| *i != index);
        self.points.push((index, point));
    }

    /// Gives a point of the series of `index` a colour, or its automatic
    /// one.
    fn set_point_color(&mut self, index: u32, point: u32, color: Option<u32>) {
        self.point_looks
            .retain(|(i, p, _)| (*i, *p) != (index, point));
        self.point_looks.push((index, point, color));
        self.rebuild();
    }

    fn paint(&mut self, target: Paint, color: Option<u32>) {
        match target {
            Paint::Series(index) => self.set_color(index, color),
            Paint::Point(index, point) => self.set_point_color(index, point, color),
        }
    }

    // ---- Picking a range on the grid ------------------------------------

    /// Starts picking the cells field `index` reads on the grid.
    fn begin_pick(&mut self, index: usize) {
        self.focus_field(index);
        self.pick = Some(Pick {
            field: index,
            before: self.buffer.text().to_owned(),
        });
    }

    fn picking(&self) -> bool {
        self.pick.is_some()
    }

    /// The field takes `range` on the sheet named `sheet`, written as a
    /// chart's ranges are: absolute, with the sheet's name.
    fn pick_range(&mut self, sheet: &str, range: CellRange) {
        let text = format!(
            "={}!{}",
            zcel_core::formula::quote_sheet_name(sheet),
            zcel_core::print::absolute_range(range)
        );
        self.buffer = TextBuffer::new(text);
    }

    /// Back to the dialog, keeping the range picked or (`keep` false) the
    /// field as it was.
    fn end_pick(&mut self, keep: bool) {
        if let Some(pick) = self.pick.take()
            && !keep
        {
            self.buffer = TextBuffer::new(pick.before);
        }
        self.store();
    }

    /// The label of field `index`, for the picker's line.
    fn label(&self, index: usize) -> String {
        let scatter = has_x_values(&self.chart);
        match self.fields[index].0 {
            Field::Series(i, part) => {
                let n = position(&self.chart, i).map_or(0, |n| n + 1);
                let what = match part {
                    SeriesPart::Name => "name",
                    SeriesPart::Categories if scatter => "X values",
                    SeriesPart::Categories => "categories",
                    SeriesPart::Values if scatter => "Y values",
                    SeriesPart::Values => "values",
                    SeriesPart::Sizes => "bubble sizes",
                };
                format!("Series {n} {what}")
            }
            Field::Title => "Title".to_owned(),
            Field::View(f) => f.name().to_owned(),
            Field::Axis(axis, f) => {
                let axis = match axis {
                    AxisPart::Category => "Category axis",
                    AxisPart::Value => "Value axis",
                    AxisPart::SecondaryValue => "Secondary value axis",
                    AxisPart::SecondaryCategory => "Secondary category axis",
                };
                let what = match f {
                    AxisField::Title => "title",
                    AxisField::Min => "minimum",
                    AxisField::Max => "maximum",
                    AxisField::MajorUnit => "major unit",
                    AxisField::Format => "number format",
                    AxisField::LogBase => "logarithmic base",
                    AxisField::Crossed => "crossed at",
                };
                format!("{axis} {what}")
            }
        }
    }

    /// The chart with every field put in, or what is wrong with one.
    fn result(&mut self, book: &zcel_core::Book, sheet: SheetId) -> Result<Chart, String> {
        self.store();
        let mut chart = self.chart.clone();
        for (field, text) in &self.fields {
            match *field {
                // One not typed into stays as it was: read from a cell
                // it keeps its cache, and an automatic one stays so.
                Field::Title if self.chart.title_input() == *text => {}
                Field::Title => chart.set_title(&in_full(book, sheet, text)),
                Field::Axis(axis, f) => {
                    if !self.shows(*field) || self.chart.axis_input(axis, f) == *text {
                        continue;
                    }
                    let name = match axis {
                        AxisPart::Category => "Category axis",
                        AxisPart::Value => "Value axis",
                        AxisPart::SecondaryValue => "Secondary axis",
                        AxisPart::SecondaryCategory => "Secondary category axis",
                    };
                    let full = match f {
                        AxisField::Title => in_full(book, sheet, text),
                        _ => text.clone(),
                    };
                    chart
                        .set_axis_input(axis, f, &full)
                        .map_err(|e| format!("{name}: {e}"))?;
                }
                Field::View(f) => {
                    if self.shows(*field) && self.chart.view_input(f) != *text {
                        chart
                            .set_view_input(f, text)
                            .map_err(|e| format!("{}: {e}", f.name()))?;
                    }
                }
                Field::Series(index, part) => {
                    if !self.shows(*field) {
                        continue;
                    }
                    let Some(n) = position(&chart, index) else {
                        continue;
                    };
                    let label = format!("Series {}", n + 1);
                    // Keep a field as it was unless it was changed, so
                    // text that cannot be typed back (a cache) is kept.
                    let was = self.chart.all_series().nth(n);
                    let was = was.and_then(|s| part_source(s, part));
                    if source_input(was) == *text {
                        continue;
                    }
                    let typed = match part {
                        // A bare reference for cells is taken as one.
                        SeriesPart::Name => text.clone(),
                        _ if text.trim().is_empty() => String::new(),
                        _ => format!("={}", text.trim().trim_start_matches('=')),
                    };
                    chart
                        .set_series_input(n, part, &in_full(book, sheet, &typed))
                        .map_err(|e| format!("{label}: {e}"))?;
                    let reads = |s: Option<&Source>| {
                        s.and_then(|s| s.formula.as_deref())
                            .is_none_or(|f| book.chart_formula_reads_cells(sheet, f))
                    };
                    let series = chart.all_series().nth(n);
                    let source = series.and_then(|s| part_source(s, part));
                    if !reads(source) {
                        return Err(format!(
                            "{label}: \u{201c}{text}\u{201d} is not a range of cells"
                        ));
                    }
                }
            }
        }
        // A series added here reads something.
        for (n, s) in chart.all_series().enumerate() {
            if s.values.is_none() && self.added.contains(&s.index) {
                return Err(format!(
                    "Series {}: type or pick the cells of its values",
                    n + 1
                ));
            }
        }
        Ok(chart)
    }
}

/// What was typed, a reference in it with its sheet: Excel does not follow
/// the cells of one without. What names no cells stays as it is.
fn in_full(book: &zcel_core::Book, sheet: SheetId, typed: &str) -> String {
    typed
        .trim()
        .strip_prefix('=')
        .and_then(|f| book.chart_reference_in_full(sheet, f.trim()))
        .map_or_else(|| typed.to_owned(), |full| format!("={full}"))
}

/// Where the series of `index` is among the chart's.
fn position(chart: &Chart, index: u32) -> Option<usize> {
    chart.all_series().position(|s| s.index == index)
}

pub(super) struct ChartsUi {
    dialog: Option<ChartDialog>,
    pub(super) focus: FocusHandle,
}

impl ChartsUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
        }
    }

    pub(super) fn is_modal(&self) -> bool {
        self.dialog.is_some()
    }

    /// Whether the dialog is waiting for a range picked on the grid.
    pub(super) fn picking(&self) -> bool {
        self.dialog.as_ref().is_some_and(ChartDialog::picking)
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        self.dialog.as_mut().map(|d| &mut d.buffer)
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.dialog.as_ref().map(|d| &d.buffer)
    }
}

/// The chart kinds, as menu items that make one of the selection.
pub(super) fn insert_items() -> Vec<MenuItem> {
    ChartType::ALL
        .into_iter()
        .map(|kind| {
            let choice = kind.into();
            MenuItem::action(kind.name(), InsertChart { choice })
        })
        .collect()
}

/// The Edit menu's chart items.
pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::submenu(Menu {
            disabled: false,
            name: "Chart".into(),
            items: insert_items(),
        }),
        MenuItem::action("Edit Chart…", EditChart),
    ]
}

impl Workbook {
    pub(super) fn chart_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &EditChart, window, cx| {
            this.open_chart_dialog(window, cx);
        }))
        .on_action(cx.listener(|this, _: &InsertChartSheet, window, cx| {
            window.focus(&this.focus, cx);
            this.make_chart(|s| s.insert_chart_sheet(), cx);
        }))
    }

    /// Makes a chart of the selection as `make` does, saying why not if
    /// it cannot.
    pub(super) fn make_chart(
        &mut self,
        make: impl FnOnce(&mut crate::state::GridState) -> Result<(), &'static str>,
        cx: &mut Context<Self>,
    ) {
        if self.is_modal() {
            return;
        }
        let mut result = Ok(());
        self.update(cx, |s| result = make(s));
        if let Err(why) = result {
            self.notice = Some(Notice::error(why));
            cx.notify();
        }
    }

    /// Makes a chart of the selection, saying why not if it cannot.
    pub(super) fn insert_chart(&mut self, choice: impl Into<ChartChoice>, cx: &mut Context<Self>) {
        self.make_chart(|s| s.insert_chart(choice), cx);
    }

    /// Opens the Edit Chart dialog on the selected chart.
    pub(super) fn open_chart_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() {
            return;
        }
        let Some((id, chart)) = self.state.selected_chart() else {
            self.notice = Some(Notice::error("Select a chart first"));
            cx.notify();
            return;
        };
        self.charts.dialog = Some(ChartDialog::new(id, self.state.sheet(), (*chart).clone()));
        window.focus(&self.charts.focus, cx);
        cx.notify();
    }

    fn close_chart_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.charts.dialog.take()
            && d.picking()
        {
            self.state.switch_sheet(d.home);
            self.state.select_drawing(Some(d.id));
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn confirm_chart_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sheet = self.state.sheet();
        let Some(d) = self.charts.dialog.as_mut() else {
            return;
        };
        let result = d.result(&self.state.book, sheet);
        let refused = |chart| match self.state.chart_kind_refusal(&chart) {
            Some(why) => Err(why.to_owned()),
            None => Ok(chart),
        };
        match result.and_then(refused) {
            Ok(chart) => {
                let id = d.id;
                self.apply(cx, |s| {
                    s.edit_chart(id, chart);
                });
                self.close_chart_dialog(window, cx);
            }
            Err(e) => {
                d.error = Some(e);
                cx.notify();
            }
        }
    }

    fn chart_dialog_mut(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut ChartDialog)) {
        if let Some(d) = &mut self.charts.dialog {
            d.error = None;
            f(d);
        }
        cx.notify();
    }

    /// [`Self::chart_dialog_mut`], with the book and the sheet the chart
    /// is on.
    fn chart_dialog_in_book(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut ChartDialog, &zcel_core::Book, SheetId),
    ) {
        let sheet = self.state.sheet();
        if let Some(d) = &mut self.charts.dialog {
            d.error = None;
            f(d, &self.state.book, sheet);
        }
        cx.notify();
    }

    /// Starts picking the range of field `index` on the grid: the dialog
    /// steps aside to a line above the grid until Enter or Esc.
    fn begin_chart_pick(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.charts.focus, cx);
        self.chart_dialog_mut(cx, |d| d.begin_pick(index));
    }

    /// Back from picking to the dialog, keeping the range or not; the
    /// chart is selected again.
    fn end_chart_pick(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.charts.dialog.as_mut() else {
            return;
        };
        d.end_pick(keep);
        let (id, home) = (d.id, d.home);
        self.apply(cx, |s| {
            s.switch_sheet(home);
            s.select_drawing(Some(id));
        });
        window.focus(&self.charts.focus, cx);
    }

    /// A press on another sheet's tab while a range is being picked: the
    /// sheet is shown for its cells to be picked. The field stays as it is
    /// until one is.
    pub(super) fn chart_pick_sheet(
        &mut self,
        sheet: SheetId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.charts.focus, cx);
        self.apply(cx, |s| s.switch_sheet(sheet));
    }

    /// A press on a row's or column's header while a range is being
    /// picked, or a drag from one (`extend`): the field reads whole rows
    /// or columns.
    pub(super) fn chart_pick_line(
        &mut self,
        line: Line,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.charts.focus, cx);
        match line {
            Line::Column(col) => self.state.select_columns(col, extend),
            Line::Row(row) => self.state.select_rows(row, extend),
        }
        self.chart_pick_from_selection(cx);
    }

    /// A press on a cell while a range is being picked: the selection
    /// starts (or with Shift, extends) there and the field reads it.
    pub(super) fn chart_pick_mouse_down(
        &mut self,
        cell: zcel_core::CellRef,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.charts.focus, cx);
        self.state.select(cell, extend);
        self.chart_pick_from_selection(cx);
    }

    /// The field being picked for reads the selection as it is now.
    pub(super) fn chart_pick_from_selection(&mut self, cx: &mut Context<Self>) {
        let range = self.state.selection();
        let name = self.state.book.sheet_name(self.state.sheet()).to_owned();
        self.chart_dialog_mut(cx, |d| d.pick_range(&name, range));
    }

    /// A text field of the dialog: the one being typed in shows its caret.
    #[track_caller]
    fn chart_field(&self, index: usize, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let Some(d) = self.charts.dialog.as_ref() else {
            return div().id("chart-field");
        };
        let text = if d.current == index {
            d.buffer.text()
        } else {
            d.fields[index].1.as_str()
        };
        self.dialog_field(
            TextTarget::Chart,
            &d.label(index),
            text,
            d.current == index,
            false,
            window,
            cx,
            move |this, _, cx| this.chart_dialog_mut(cx, |d| d.focus_field(index)),
        )
        .flex_1()
        .min_w(px(40.))
    }

    /// A range field with the button that picks its range on the grid.
    fn chart_range_field(
        &self,
        index: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        // An id of its own: every range has a Pick button, made alike.
        div()
            .id(("chart-range", index))
            .flex_1()
            .flex()
            .gap_1()
            .child(self.chart_field(index, window, cx))
            .child(dialog::button("Pick", cx, move |this, window, cx| {
                this.begin_chart_pick(index, window, cx);
            }))
    }

    fn labelled(label: impl Into<SharedString>, field: impl IntoElement) -> Div {
        div()
            .mt_1()
            .flex()
            .items_center()
            .gap_2()
            .child(div().w(px(LABEL_W)).flex_none().child(label.into()))
            .child(field)
    }

    /// A row of colour swatches for a series or one of its points:
    /// automatic, the theme's accents and Excel's standard colours.
    /// `points` is how many points the series has.
    fn chart_swatches(
        &self,
        d: &ChartDialog,
        target: Paint,
        points: u32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (own, current) = match target {
            Paint::Series(index) => {
                let n = position(&d.chart, index);
                (
                    n.is_some_and(|n| d.chart.series_has_color(n)),
                    n.and_then(|n| d.chart.series_color(n)),
                )
            }
            Paint::Point(index, point) => {
                let n = position(&d.chart, index);
                (
                    n.is_some_and(|n| d.chart.point_has_color(n, point, points)),
                    n.and_then(|n| d.chart.point_color(n, point, points)),
                )
            }
        };
        let all: Vec<Option<u32>> = std::iter::once(None)
            .chain(
                d.chart
                    .accents
                    .iter()
                    .chain(&STANDARD_COLORS)
                    .map(|c| Some(*c)),
            )
            .collect();
        let columns = all.len();
        // An id of its own: every series and point has swatches made
        // alike.
        let id = match target {
            Paint::Series(index) => format!("chart-swatches-{index}"),
            Paint::Point(index, point) => format!("chart-swatches-{index}-{point}"),
        };
        let grid = widgets::swatches("Color", columns, || {
            all.into_iter()
                .enumerate()
                .map(|(i, color)| {
                    let chosen = match color {
                        None => !own,
                        Some(c) => own && current == Some(c),
                    };
                    // Automatic shows the colour the chart would give.
                    let shown = color.or(current).unwrap_or(0x808080);
                    let name =
                        color.map_or_else(|| "Automatic".to_owned(), |c| format!("#{c:06X}"));
                    div().id(("chart-swatch", i)).child(widgets::swatch(
                        name,
                        Some(rgb(shown)),
                        chosen,
                        columns,
                        cx,
                        move |this, _, cx| this.chart_dialog_mut(cx, |d| d.paint(target, color)),
                    ))
                })
                .collect()
        });
        div().id(SharedString::from(id)).child(grid)
    }

    /// Excel's Chart Styles gallery for the chart's kind, as Excel names
    /// them (Style 1 for the first); the chart's own is marked.
    fn chart_styles(
        &self,
        d: &ChartDialog,
        styles: &[u32],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let names: Vec<SharedString> = (1..=styles.len())
            .map(|n| format!("Style {n}").into())
            .collect();
        let at = styles.iter().position(|id| d.chart.style == Some(*id));
        let ids = styles.to_vec();
        widgets::combo(
            "Style",
            &names,
            at,
            &[],
            COMBO_W,
            cx,
            move |this, at, _, cx| {
                let id = ids[at];
                this.chart_dialog_in_book(cx, |d, book, sheet| d.set_style(id, book, sheet));
            },
        )
    }

    /// Change Colors' palettes, each a strip of its first colours, in
    /// Excel's two galleries; the chart's own is marked.
    fn chart_palettes(&self, d: &ChartDialog, cx: &mut Context<Self>) -> Div {
        let strip = |id: u32| {
            div()
                .flex()
                .flex_none()
                .children((0..PALETTE_SWATCHES).map(|i| {
                    let tone = palette::tone(id, i, i, PALETTE_SWATCHES);
                    div()
                        .w(px(PALETTE_TONE_W))
                        .h(px(SWATCH))
                        .bg(rgb(tone.rgb(&d.chart.accents)))
                }))
        };
        // A gallery is as wide as its row of cells, so that it wraps where
        // the keys think it does: Up and Down move by a row of `columns`.
        let mut gallery = |label: &'static str, ids: &'static [u32], columns: usize| {
            let strips: Vec<(u32, Div)> = ids.iter().map(|id| (*id, strip(*id))).collect();
            let row_w = columns as f32 * (PALETTE_CELL_W + tokens::SPACE_4) - tokens::SPACE_4 + 1.;
            div()
                .id(label)
                .w(px(row_w))
                .child(widgets::gallery(label, || {
                    strips
                        .into_iter()
                        .map(|(id, strip)| {
                            widgets::gallery_cell(
                                palette::name(id),
                                d.chart.palette == id,
                                columns,
                                strip,
                                cx,
                                move |this, _, cx| this.chart_dialog_mut(cx, |d| d.set_palette(id)),
                            )
                            .into_any_element()
                        })
                        .collect()
                }))
        };
        let colorful = gallery("Colorful", &palette::PALETTES[..4], 4);
        let mono = gallery("Monochromatic", &palette::PALETTES[4..], MONO_COLUMNS);
        div()
            .flex()
            .flex_col()
            .gap_0p5()
            .child(div().mt_1().child("Colorful"))
            .child(colorful)
            .child("Monochromatic")
            .child(mono)
            .child(
                div()
                    .mt_1()
                    .text_color(colors::fg3())
                    .child(SharedString::from(palette::name(d.chart.palette))),
            )
    }

    /// The labels of the points of the `n`th series, as the chart reads
    /// them now: its categories, or the points' numbers.
    fn chart_point_labels(&self, chart: &Chart, n: usize) -> Vec<String> {
        let data = self.state.book.chart_data(self.state.sheet(), chart);
        let Some(series) = data.plots.iter().flatten().nth(n) else {
            return Vec::new();
        };
        (0..series.values.len())
            .map(|i| {
                series
                    .categories
                    .get(i)
                    .filter(|c| !c.is_empty())
                    .cloned()
                    .unwrap_or_else(|| (i + 1).to_string())
            })
            .collect()
    }

    /// The colour, and for lines the width and markers, of a series.
    fn chart_series_look(&self, d: &ChartDialog, index: u32, cx: &mut Context<Self>) -> Vec<Div> {
        let mut rows = Vec::new();
        let Some(n) = position(&d.chart, index) else {
            return rows;
        };
        // A pie's slices each take a colour of their own.
        let pie = d.chart.chart_type() == Some(ChartType::Pie);
        if !pie {
            rows.push(Self::labelled(
                "Colour",
                self.chart_swatches(d, Paint::Series(index), 0, cx),
            ));
        }
        // A bar, a column or a slice picked, and its colour.
        if d.chart.series_has_point_colors(n) {
            let labels = self.chart_point_labels(&d.chart, n);
            let count = labels.len() as u32;
            let picked = d.point(index).min(count.saturating_sub(1));
            let mut choices = Vec::new();
            for (p, label) in labels.into_iter().enumerate() {
                let p = p as u32;
                choices.push(dialog::choice(
                    label,
                    p == picked,
                    cx,
                    move |this, _, cx| this.chart_dialog_mut(cx, |d| d.pick_point(index, p)),
                ));
            }
            let choices = dialog::group(if pie { "Slice" } else { "Point" }, choices).flex_wrap();
            if count > 0 {
                rows.push(Self::labelled(if pie { "Slice" } else { "Point" }, choices));
                rows.push(Self::labelled(
                    "",
                    self.chart_swatches(d, Paint::Point(index, picked), count, cx),
                ));
            }
        }
        if d.chart.series_is_lined(n) {
            let s = d.chart.all_series().nth(n);
            let width = s.and_then(|s| s.line_width);
            let mut widths = vec![dialog::choice(
                "Auto",
                width.is_none(),
                cx,
                move |this, _, cx| this.chart_dialog_mut(cx, |d| d.set_width(index, None)),
            )];
            for w in LINE_WIDTHS {
                widths.push(dialog::choice(
                    format!("{w} pt"),
                    width == Some(w),
                    cx,
                    move |this, _, cx| this.chart_dialog_mut(cx, |d| d.set_width(index, Some(w))),
                ));
            }
            rows.push(Self::labelled(
                "Line",
                dialog::group("Line", widths).flex_wrap(),
            ));
            let marked = d.chart.series_markers(n);
            rows.push(Self::labelled(
                "",
                dialog::checkbox("Markers", marked, cx, move |this, _, cx| {
                    this.chart_dialog_mut(cx, |d| d.set_markers(index, !marked));
                }),
            ));
        }
        rows
    }

    /// The axes' fields, for a chart that has axes.
    fn chart_axes(&self, d: &ChartDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let mut axes = div().flex().flex_col();
        let scatter = has_x_values(&d.chart);
        for (axis, name) in [
            (
                AxisPart::Category,
                if scatter { "X axis" } else { "Category axis" },
            ),
            (
                AxisPart::Value,
                if scatter { "Y axis" } else { "Value axis" },
            ),
            (AxisPart::SecondaryValue, "Secondary value axis"),
            (AxisPart::SecondaryCategory, "Secondary category axis"),
        ] {
            if !d.shows(Field::Axis(axis, AxisField::Title)) {
                continue;
            }
            axes = axes.child(
                div()
                    .mt_2()
                    .text_color(colors::fg3())
                    .child(SharedString::from(name)),
            );
            let at = |f: AxisField| d.field_index(Field::Axis(axis, f)).unwrap_or(0);
            axes = axes.child(Self::labelled(
                "Title",
                self.chart_field(at(AxisField::Title), window, cx),
            ));
            if d.shows(Field::Axis(axis, AxisField::Min)) {
                let mut bounds = div().flex_1().flex().items_center().gap_1();
                for (label, f) in [
                    ("Min", AxisField::Min),
                    ("Max", AxisField::Max),
                    ("Unit", AxisField::MajorUnit),
                ] {
                    bounds = bounds
                        .child(div().flex_none().child(label))
                        .child(self.chart_field(at(f), window, cx));
                }
                axes = axes.child(Self::labelled("Bounds", bounds));
            }
            for (label, f) in [
                ("Log base", AxisField::LogBase),
                ("Crossed at", AxisField::Crossed),
            ] {
                let field = Field::Axis(axis, f);
                if let Some(at) = d.field_index(field).filter(|_| d.shows(field)) {
                    axes = axes.child(Self::labelled(label, self.chart_field(at, window, cx)));
                }
            }
            axes = axes.child(Self::labelled(
                "Format",
                self.chart_field(at(AxisField::Format), window, cx),
            ));
            if axis == AxisPart::Value {
                axes = axes.child(Self::labelled(
                    "",
                    dialog::checkbox("Gridlines", d.gridlines, cx, |this, _, cx| {
                        this.chart_dialog_mut(cx, ChartDialog::toggle_gridlines);
                    }),
                ));
            }
        }
        axes.child(
            div()
                .mt_1()
                .text_color(colors::fg3())
                .child("Leave a bound, the unit or the format empty for automatic; type = and a cell for a title read from it. An axis with a base is logarithmic; the other axis crosses it at a number, min or max, or at zero."),
        )
    }

    /// The settings of Excel's 3-D Rotation, and the depth and shape of
    /// its Format Data Series, for a chart in three dimensions.
    fn chart_view(&self, d: &ChartDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let label = |text: &'static str| div().w(px(VIEW_LABEL_W)).flex_none().child(text);
        let mut rows = div().flex().flex_col();
        let field = |this: &Self, f: ViewField, cx: &mut Context<Self>| {
            let at = d
                .field_index(Field::View(f))
                .filter(|_| d.chart.takes_view_field(f))?;
            let row = div().mt_1().flex().items_center().gap_2();
            Some(
                row.child(label(f.name()))
                    .child(this.chart_field(at, window, cx)),
            )
        };
        for f in [ViewField::X, ViewField::Y, ViewField::Perspective] {
            rows = rows.children(field(self, f, cx));
        }
        let view = d.chart.view.unwrap_or_default();
        rows = rows.child(
            div()
                .mt_1()
                .flex()
                .items_center()
                .gap_4()
                .child(dialog::checkbox(
                    "Right Angle Axes",
                    view.right_angle,
                    cx,
                    |this, _, cx| this.chart_dialog_mut(cx, ChartDialog::toggle_right_angle),
                ))
                .child(dialog::checkbox(
                    "Autoscale",
                    view.height.is_none(),
                    cx,
                    |this, _, cx| this.chart_dialog_mut(cx, ChartDialog::toggle_autoscale),
                ))
                .child(dialog::button("Default Rotation", cx, |this, _, cx| {
                    this.chart_dialog_mut(cx, ChartDialog::reset_rotation);
                })),
        );
        for f in [ViewField::Depth, ViewField::Height, ViewField::GapDepth] {
            rows = rows.children(field(self, f, cx));
        }
        if d.chart.has_bar_shape() {
            let names = BarShape::ALL.map(|s| SharedString::from(s.name()));
            let at = BarShape::ALL.iter().position(|s| *s == view.shape);
            let row = div().mt_1().flex().items_center().gap_2();
            rows = rows.child(row.child(label("Column Shape")).child(widgets::combo(
                "Column Shape",
                &names,
                at,
                &[],
                COMBO_W,
                cx,
                |this, at, _, cx| {
                    this.chart_dialog_mut(cx, |d| d.set_bar_shape(BarShape::ALL[at]));
                },
            )));
        }
        rows
    }

    /// The dialog stepped aside while a range is picked: a line naming
    /// the field, the field itself and its buttons, with no backdrop, so
    /// the grid takes the mouse.
    fn render_chart_picker(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let d = self.charts.dialog.as_ref()?;
        let pick = d.pick.as_ref()?;
        let panel = dialog::panel("Choose Cells", PICKER_W, self.bar_height() + 8., window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.charts.focus)
            .child(
                div()
                    .text_color(colors::fg3())
                    .child(SharedString::from(format!(
                        "Drag over the cells for {}, then press Enter",
                        d.label(pick.field)
                    ))),
            )
            .child(
                div()
                    .mt_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.chart_field(pick.field, window, cx))
                    .child(dialog::button("Cancel", cx, |this, window, cx| {
                        this.end_chart_pick(false, window, cx);
                    }))
                    .child(dialog::default_button("Done", cx, |this, window, cx| {
                        this.end_chart_pick(true, window, cx);
                    })),
            )
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.end_chart_pick(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.end_chart_pick(false, window, cx);
            }));
        // The panel places itself; the plain div only gives it the type.
        Some(div().child(self.text_keys(panel, TextTarget::Chart, cx)))
    }

    /// The Edit Chart dialog, over a backdrop; or, while a range is being
    /// picked, the line it steps aside to.
    pub(super) fn render_chart_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let d = self.charts.dialog.as_ref()?;
        if d.picking() {
            return self.render_chart_picker(window, cx);
        }
        let top = self.bar_height() + 24.;
        let room = (f32::from(window.viewport_size().height) - top - 140.).max(160.);
        // The body scrolls; a control Tab reaches below or above what shows
        // is scrolled into view.
        let body = dialog::scrolled(&d.scroll, || {
            let kind = d.chart.chart_type();
            // The controls are made in the order they are drawn, which is the
            // order Tab takes them in.
            // Excel's kinds of chart, each a cell of a gallery.
            let kinds = div().mt_1().child(widgets::gallery("Chart type", || {
                ChartType::ALL
                    .into_iter()
                    .map(|k| {
                        let cell = div()
                            .w(px(TYPE_W))
                            .py_1()
                            .flex()
                            .justify_center()
                            .child(k.name());
                        widgets::gallery_cell(
                            k.name(),
                            kind == Some(k),
                            TYPE_COLUMNS,
                            cell,
                            cx,
                            move |this, _, cx| {
                                this.chart_dialog_in_book(cx, |d, book, sheet| {
                                    d.set_type(k);
                                    d.adapt_kind(book, sheet);
                                });
                            },
                        )
                        .into_any_element()
                    })
                    .collect()
            }));
            let mut body = div()
                .id("chart-body")
                .max_h(px(room))
                .overflow_y_scroll()
                .track_scroll(&d.scroll)
                .flex()
                .flex_col()
                .child(dialog::section("Type"))
                .child(kinds)
                .children(d.warning().map(|w| {
                    div()
                        .mt_1()
                        .text_color(colors::danger_fg())
                        .child(SharedString::from(w))
                }))
                .child(dialog::section("Title"))
                .child(Self::labelled("Title", self.chart_field(0, window, cx)))
                .child(
                    div()
                        .mt_1()
                        .text_color(colors::fg3())
                        .child("Leave empty for none, or type = and a cell to read it from."),
                );
            // Excel's order, as its Legend menu has them.
            const LEGENDS: [(&str, Option<LegendPos>); 5] = [
                ("None", None),
                ("Right", Some(LegendPos::Right)),
                ("Top", Some(LegendPos::Top)),
                ("Left", Some(LegendPos::Left)),
                ("Bottom", Some(LegendPos::Bottom)),
            ];
            let names: Vec<SharedString> = LEGENDS.iter().map(|(n, _)| (*n).into()).collect();
            let at = LEGENDS.iter().position(|(_, pos)| *pos == d.chart.legend);
            let legend_label = dialog::label("&Legend:").w(px(LABEL_W));
            let legend = div()
                .mt_1()
                .flex()
                .items_center()
                .gap_2()
                .child(legend_label)
                .child(widgets::combo(
                    "Legend",
                    &names,
                    at,
                    &[],
                    COMBO_W,
                    cx,
                    |this, at, _, cx| this.chart_dialog_mut(cx, |d| d.set_legend(LEGENDS[at].1)),
                ));
            body = body
                .child(dialog::section("Legend"))
                .child(legend)
                .child(dialog::section("Colours"))
                .child(self.chart_palettes(d, cx));
            let styles = d.chart.styles();
            if !styles.is_empty() {
                body = body
                    .child(dialog::section("Style"))
                    .child(div().mt_1().flex().child(self.chart_styles(d, styles, cx)));
            }
            let scatter = has_x_values(&d.chart);
            let mut series = div().flex().flex_col();
            // The series in the chart's order, each under an id of its own so
            // that their controls, made alike, are told apart.
            for (n, s) in d.chart.all_series().enumerate() {
                let index = s.index;
                let mut one = div()
                    .id(("chart-series", index as usize))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .mt_2()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_color(colors::fg3())
                                    .child(SharedString::from(format!("Series {}", n + 1))),
                            )
                            .children((!d.follows_table()).then(|| {
                                dialog::button("Remove", cx, move |this, _, cx| {
                                    let mut result = Ok(());
                                    this.chart_dialog_mut(cx, |d| result = d.remove_series(index));
                                    if let (Err(e), Some(d)) = (result, this.charts.dialog.as_mut())
                                    {
                                        d.error = Some(e);
                                    }
                                })
                            })),
                    );
                for part in [
                    SeriesPart::Name,
                    SeriesPart::Categories,
                    SeriesPart::Values,
                    SeriesPart::Sizes,
                ] {
                    let field = Field::Series(index, part);
                    let Some(at) = d.field_index(field).filter(|_| d.shows(field)) else {
                        continue;
                    };
                    let label = match part {
                        SeriesPart::Name => "Name",
                        SeriesPart::Categories if scatter => "X values",
                        SeriesPart::Categories => "Categories",
                        SeriesPart::Values if scatter => "Y values",
                        SeriesPart::Values => "Values",
                        SeriesPart::Sizes => "Bubble sizes",
                    };
                    one = one.child(Self::labelled(
                        label,
                        self.chart_range_field(at, window, cx),
                    ));
                }
                series = series.child(one.children(self.chart_series_look(d, index, cx)));
            }
            if !d.follows_table() {
                series = series.child(div().mt_2().flex().child(dialog::button(
                    "Add Series",
                    cx,
                    |this, _, cx| {
                        this.chart_dialog_mut(cx, ChartDialog::add_series);
                    },
                )));
            }
            // As Excel's Hidden and Empty Cell Settings has them.
            const BLANKS: [(&str, Blanks); 3] = [
                ("Gaps", Blanks::Gap),
                ("Zero", Blanks::Zero),
                ("Connect data points with line", Blanks::Joined),
            ];
            if d.chart.draws_blanks() {
                let choices = BLANKS
                    .into_iter()
                    .map(|(name, blanks)| {
                        dialog::choice(name, d.chart.blanks == blanks, cx, move |this, _, cx| {
                            this.chart_dialog_mut(cx, |d| d.set_blanks(blanks));
                        })
                    })
                    .collect::<Vec<_>>();
                series = series.child(Self::labelled(
                    "Empty cells",
                    dialog::group("Show empty cells as", choices).flex_wrap(),
                ));
            }
            body = body.child(dialog::section("Series")).child(series);
            if d.chart.has_axes() {
                body = body
                    .child(dialog::section("Axes"))
                    .child(self.chart_axes(d, window, cx));
            }
            if d.chart.view.is_some() {
                body = body
                    .child(dialog::section("3-D Rotation"))
                    .child(self.chart_view(d, window, cx));
            }
            body
        });
        let buttons = dialog::buttons([
            dialog::default_button("OK", cx, Self::confirm_chart_dialog),
            dialog::button("Cancel", cx, Self::close_chart_dialog),
        ]);
        let panel = dialog::panel("Edit Chart", DIALOG_W, top, window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.charts.focus)
            .child(body)
            .children(d.error.clone().map(|e| {
                div()
                    .mt_1()
                    .text_color(colors::danger_fg())
                    .child(SharedString::from(e))
            }))
            .child(buttons)
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_chart_dialog(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_chart_dialog(window, cx);
            }));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::modal_backdrop(cx))
                .child(self.text_keys(panel, TextTarget::Chart, cx)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{Book, CellRef};

    fn book() -> Book {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (at, text) in [
            ("A1", "M"),
            ("B1", "Sales"),
            ("C1", "Costs"),
            ("A2", "Jan"),
            ("B2", "4"),
            ("C2", "3"),
            ("A3", "Feb"),
            ("B3", "6"),
            ("C3", "5"),
        ] {
            book.set_input(sheet, at.parse().unwrap(), text).unwrap();
        }
        book
    }

    fn chart(book: &Book) -> Chart {
        let range = CellRange::new(CellRef::new(0, 0), CellRef::new(2, 1));
        book.chart_from_range(book.first_sheet(), range, ChartType::Column)
            .unwrap()
    }

    fn at(d: &ChartDialog, field: Field) -> usize {
        d.field_index(field).unwrap()
    }

    fn type_in(d: &mut ChartDialog, field: Field, text: &str) {
        d.focus_field(at(d, field));
        d.buffer = TextBuffer::new(text.to_owned());
    }

    #[gpui::test]
    fn the_monochromatic_palettes_stand_in_the_rows_the_arrows_move_by(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::workbook::dialog_keys::Kind;
        cx.update(|cx| cx.bind_keys(crate::workbook::key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| s.insert_chart(ChartType::Column).unwrap());
        });
        vcx.dispatch_action(EditChart);
        vcx.run_until_parked();
        let (kinds, _) = wb.read_with(vcx, |wb, _| wb.dialog_stops());
        // Thirteen palettes in rows of seven, which is also how wide the
        // gallery is drawn: Down from the first goes to the eighth.
        let mono: Vec<usize> = (0..kinds.len())
            .filter(|i| matches!(kinds[*i], Kind::Cell { columns, .. } if columns == MONO_COLUMNS))
            .collect();
        assert_eq!(mono.len(), palette::PALETTES.len() - 4);
        assert_eq!(mono.len(), 13);
        let down = crate::workbook::dialog_keys::press(
            &kinds,
            Some(mono[0]),
            crate::workbook::dialog_keys::Key::Down,
        );
        assert_eq!(
            down,
            crate::workbook::dialog_keys::Outcome::Focus(mono[MONO_COLUMNS])
        );
    }

    #[gpui::test]
    fn a_range_is_picked_on_another_sheet_and_as_whole_lines(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| cx.bind_keys(crate::workbook::key_bindings()));
        let mut book = book();
        let home = book.first_sheet();
        let other = book.add_sheet(Some("My Data"), None).unwrap();
        for (row, text) in ["Rent", "3", "8"].iter().enumerate() {
            let at = CellRef::new(row as u32, 1);
            book.set_input(other, at, text).unwrap();
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| s.insert_chart(ChartType::Column).unwrap());
        });
        vcx.dispatch_action(EditChart);
        vcx.run_until_parked();
        let press = gpui::MouseDownEvent {
            button: gpui::MouseButton::Left,
            click_count: 1,
            ..Default::default()
        };
        let field = |wb: &Workbook, n: usize| {
            let d = wb.charts.dialog.as_ref().unwrap();
            let current = d.current == n;
            let text = if current {
                d.buffer.text()
            } else {
                &d.fields[n].1
            };
            text.to_owned()
        };
        vcx.update(|window, cx| {
            wb.update(cx, |wb, cx| {
                let d = wb.charts.dialog.as_ref().unwrap();
                let (values, name) = (
                    at(d, Field::Series(0, SeriesPart::Values)),
                    at(d, Field::Series(0, SeriesPart::Name)),
                );
                wb.begin_chart_pick(values, window, cx);
                wb.chart_pick_sheet(other, window, cx);
                assert_eq!(wb.state.sheet(), other);
                assert_eq!(field(wb, values), "=Sheet1!$B$2:$C$2", "until picked");
                wb.header_mouse_down(Line::Column(1), &press, window, cx);
                wb.end_chart_pick(true, window, cx);
                assert_eq!(field(wb, values), "='My Data'!$B:$B");
                assert_eq!(wb.state.sheet(), home);
                assert!(wb.state.selected_chart().is_some());
                // Rows, and left as it was with Esc from the other sheet.
                wb.begin_chart_pick(values, window, cx);
                wb.header_mouse_down(Line::Row(1), &press, window, cx);
                assert_eq!(field(wb, values), "=Sheet1!$2:$2");
                wb.end_chart_pick(false, window, cx);
                wb.begin_chart_pick(name, window, cx);
                wb.chart_pick_sheet(other, window, cx);
                wb.cell_mouse_down(CellRef::new(0, 1), &press, window, cx);
                wb.end_chart_pick(true, window, cx);
                assert_eq!(field(wb, name), "='My Data'!$B$1");
                wb.confirm_chart_dialog(window, cx);
                let (_, chart) = wb.state.selected_chart().unwrap();
                let data = wb.state.book.chart_data(home, &chart);
                assert_eq!(data.plots[0][0].name, "Rent");
                assert_eq!(data.plots[0][0].values, [Some(0.), Some(3.), Some(8.)]);
            });
        });
    }

    #[gpui::test]
    fn the_keys_scroll_the_body_to_the_control_they_reach(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| cx.bind_keys(crate::workbook::key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        // A short window, so the dialog's body scrolls.
        vcx.simulate_resize(gpui::size(px(900.), px(480.)));
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| s.insert_chart(ChartType::Column).unwrap());
        });
        vcx.dispatch_action(EditChart);
        vcx.run_until_parked();
        let scrolled = |vcx: &mut gpui::VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let scroll = &wb.charts.dialog.as_ref().unwrap().scroll;
                (scroll.offset().y, scroll.max_offset().y)
            })
        };
        let (top, most) = scrolled(vcx);
        assert_eq!(top, px(0.));
        assert!(most > px(0.), "the body scrolls");
        // From the title, Shift+Tab goes to the chart's type, then past OK
        // and Cancel to the body's last control, at its foot: the body
        // scrolls the least that shows it, near its end (some lines of
        // help follow it).
        vcx.simulate_keystrokes("shift-tab shift-tab shift-tab shift-tab");
        vcx.run_until_parked();
        let (y, _) = scrolled(vcx);
        assert!(y >= -most && y < -most + px(64.), "{y:?} of {most:?}");
        // Round by Cancel and OK to the type near the top: back up, the
        // least that shows it (its heading may stay above).
        vcx.simulate_keystrokes("tab tab tab");
        vcx.run_until_parked();
        let (y, _) = scrolled(vcx);
        assert!(y <= px(0.) && y > px(-40.), "{y:?}");
    }

    #[gpui::test]
    fn the_type_is_a_gallery_and_the_legend_and_style_combo_boxes(cx: &mut gpui::TestAppContext) {
        use gpui::accesskit::Role;

        use crate::workbook::a11y_shell::seen;

        cx.update(|cx| cx.bind_keys(crate::workbook::key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| s.insert_chart(ChartType::Column).unwrap());
        });
        vcx.dispatch_action(EditChart);
        vcx.run_until_parked();
        let of = |role: Role, name: &str| {
            seen::last_frame()
                .into_iter()
                .find(|a| a.role == role && a.label == name)
                .unwrap_or_else(|| panic!("no {name}"))
        };
        of(Role::ListBox, "Chart type");
        assert_eq!(of(Role::ListBoxOption, "Column").selected, Some(true));
        of(Role::ListBox, "Colorful");
        of(Role::ListBox, "Monochromatic");
        of(Role::ListBox, "Color");
        let legend = of(Role::ComboBox, "Legend");
        assert_eq!(legend.shortcut.as_deref(), Some("Alt+L"));
        // From the title, Shift+Tab reaches the gallery; Right and Space
        // make the chart the next kind, a bar chart.
        vcx.simulate_keystrokes("shift-tab right space");
        vcx.run_until_parked();
        let kind = wb.read_with(vcx, |wb, _| {
            wb.charts.dialog.as_ref().unwrap().chart.chart_type()
        });
        assert_eq!(kind, Some(ChartType::Bar));
        // The legend steps through Excel's places for it.
        let before = of(Role::ComboBox, "Legend").value;
        vcx.simulate_keystrokes("alt-l up");
        vcx.run_until_parked();
        assert_ne!(of(Role::ComboBox, "Legend").value, before);
    }

    #[test]
    fn the_dialog_puts_its_fields_into_the_chart() {
        let book = book();
        let sheet = book.first_sheet();
        let chart = chart(&book);
        let mut d = ChartDialog::new(DrawingId(1), Book::new().first_sheet(), chart.clone());
        let series: Vec<&str> = d
            .fields
            .iter()
            .filter(|(f, _)| matches!(f, Field::Series(..)))
            .map(|(_, t)| t.as_str())
            .collect();
        assert_eq!(
            series,
            // The last is a bubble's sizes, shown for that kind only.
            ["=Sheet1!$B$1", "=Sheet1!$A$2:$A$3", "=Sheet1!$B$2:$B$3", ""]
        );
        // Untouched, nothing changes.
        assert_eq!(d.result(&book, sheet).unwrap(), chart);

        d.buffer = TextBuffer::new("Monthly".to_owned());
        type_in(
            &mut d,
            Field::Series(0, SeriesPart::Values),
            "=Sheet1!$B$2:$B$2",
        );
        d.set_type(ChartType::Bar);
        let edited = d.result(&book, sheet).unwrap();
        assert_eq!(edited.title_input(), "Monthly");
        assert_eq!(edited.chart_type(), Some(ChartType::Bar));
        assert_eq!(
            edited.plots[0].series[0]
                .values
                .as_ref()
                .unwrap()
                .formula
                .as_deref(),
            Some("Sheet1!$B$2:$B$2")
        );

        // As bubbles, a series has sizes; without them all are alike. A
        // kind the chart has not the series for is refused.
        let mut bubbles = ChartDialog::new(DrawingId(1), Book::new().first_sheet(), chart.clone());
        bubbles.set_type(ChartType::Bubble);
        let sizes = Field::Series(0, SeriesPart::Sizes);
        type_in(&mut bubbles, sizes, "=Sheet1!$B$2:$B$3");
        let made = bubbles.result(&book, sheet).unwrap();
        assert_eq!(made.chart_type(), Some(ChartType::Bubble));
        let sized = made.plots[0].series[0].sizes.as_ref().unwrap();
        assert_eq!(sized.formula.as_deref(), Some("Sheet1!$B$2:$B$3"));
        bubbles.set_type(ChartType::Surface);
        assert_eq!(bubbles.chart.chart_type(), Some(ChartType::Bubble));

        // Typed without its sheet, it is of the sheet the chart is on.
        type_in(&mut d, Field::Title, "=A1");
        type_in(&mut d, Field::Series(0, SeriesPart::Values), "B2:B3");
        type_in(&mut d, Field::Series(0, SeriesPart::Name), "=B1");
        let full = d.result(&book, sheet).unwrap();
        let read = &full.plots[0].series[0];
        for (source, formula) in [
            (&full.title, "Sheet1!$A$1"),
            (&read.values, "Sheet1!$B$2:$B$3"),
            (&read.name, "Sheet1!$B$1"),
        ] {
            let read = source.as_ref().and_then(|s| s.formula.as_deref());
            assert_eq!(read, Some(formula));
        }

        type_in(&mut d, Field::Series(0, SeriesPart::Values), "=SUM(1)");
        assert!(d.result(&book, sheet).is_err(), "not a range");
        d.buffer = TextBuffer::new(String::new());
        assert!(d.result(&book, sheet).is_err(), "values are needed");
    }

    #[test]
    fn a_kind_that_loses_something_warns_and_trying_it_loses_nothing() {
        let book = book();
        let sheet = book.first_sheet();
        let mut chart = chart(&book);
        chart.plots[0].series[0].extras.trendlines = 1;
        let mut d = ChartDialog::new(DrawingId(1), Book::new().first_sheet(), chart.clone());
        assert_eq!(d.warning(), None);
        d.set_type(ChartType::Pie);
        assert!(d.warning().unwrap().contains("trendlines"));
        assert_eq!(d.chart.plots[0].series[0].extras.trendlines, 0);
        // Picked back, the chart is as it was, the legend as picked.
        d.set_legend(None);
        d.set_type(ChartType::Column);
        assert_eq!(d.warning(), None);
        let back = d.result(&book, sheet).unwrap();
        assert_eq!(back.plots[0].series[0].extras.trendlines, 1);
        assert_eq!(back.legend, None);
    }

    #[test]
    fn series_are_added_removed_and_coloured_through_a_change_of_kind() {
        let book = book();
        let sheet = book.first_sheet();
        let mut d = ChartDialog::new(DrawingId(1), Book::new().first_sheet(), chart(&book));
        d.add_series();
        // Typing goes to the new series' values; its categories are the
        // chart's.
        assert_eq!(d.fields[d.current].0, Field::Series(1, SeriesPart::Values));
        let cats = &d.fields[at(&d, Field::Series(1, SeriesPart::Categories))].1;
        assert_eq!(cats, "=Sheet1!$A$2:$A$3");
        let err = d.result(&book, sheet).unwrap_err();
        assert_eq!(err, "Series 2: type or pick the cells of its values");
        d.buffer = TextBuffer::new("=Sheet1!$C$2:$C$3".to_owned());
        type_in(&mut d, Field::Series(1, SeriesPart::Name), "=Sheet1!$C$1");
        d.set_color(1, Some(0xFF0000));
        // A colour picked for columns is a line's on a line chart.
        d.set_type(ChartType::Line);
        d.set_width(1, Some(3.));
        d.set_markers(1, true);
        let chart = d.result(&book, sheet).unwrap();
        let added = &chart.plots[0].series[1];
        assert_eq!(added.index, 1);
        assert_eq!(added.line, Some(0xFF0000));
        assert_eq!((added.line_width, added.markers), (Some(3.), Some(true)));
        assert_eq!(
            added.values.as_ref().unwrap().formula.as_deref(),
            Some("Sheet1!$C$2:$C$3")
        );
        assert_eq!(
            added.name.as_ref().unwrap().formula.as_deref(),
            Some("Sheet1!$C$1")
        );
        // Back to columns, the colour is the fill.
        d.set_type(ChartType::Column);
        let columns = d.result(&book, sheet).unwrap();
        assert_eq!(columns.plots[0].series[1].fill, Some(0xFF0000));

        // The first goes, its fields with it; the last cannot.
        d.remove_series(0).unwrap();
        assert!(
            d.field_index(Field::Series(0, SeriesPart::Values))
                .is_none()
        );
        let one = d.result(&book, sheet).unwrap();
        let indexes: Vec<u32> = one.all_series().map(|s| s.index).collect();
        assert_eq!(indexes, [1]);
        assert!(d.remove_series(1).is_err());
    }

    #[test]
    fn axes_are_typed_into_where_the_kind_has_them() {
        let book = book();
        let sheet = book.first_sheet();
        let mut d = ChartDialog::new(DrawingId(1), Book::new().first_sheet(), chart(&book));
        let field = |a, f| Field::Axis(a, f);
        assert!(d.shows(field(AxisPart::Value, AxisField::Min)));
        assert!(!d.shows(field(AxisPart::Category, AxisField::Min)));
        type_in(&mut d, field(AxisPart::Value, AxisField::Title), "Amount");
        type_in(&mut d, field(AxisPart::Value, AxisField::Max), "10");
        type_in(&mut d, field(AxisPart::Category, AxisField::Format), "mmm");
        d.toggle_gridlines();
        let chart = d.result(&book, sheet).unwrap();
        assert_eq!(
            chart
                .value_axis
                .title
                .as_ref()
                .map(|t| t.input())
                .as_deref(),
            Some("Amount")
        );
        assert_eq!(chart.value_axis.max, Some(10.));
        assert!(!chart.value_axis.gridlines);
        assert_eq!(chart.category_axis.format.as_deref(), Some("mmm"));
        type_in(&mut d, field(AxisPart::Value, AxisField::Min), "x");
        assert_eq!(
            d.result(&book, sheet).unwrap_err(),
            "Value axis: Type a number, or leave it empty for automatic"
        );
        // What is not shown is not drawn, so Tab passes over it: a
        // category axis has a title and a format but no bounds.
        assert!(!d.shows(field(AxisPart::Category, AxisField::Min)));
        assert!(d.shows(field(AxisPart::Category, AxisField::Format)));
        // A scatter chart's x axis has bounds; a pie has no axes.
        d.set_type(ChartType::Scatter);
        assert!(d.shows(field(AxisPart::Category, AxisField::Min)));
        d.set_type(ChartType::Pie);
        assert!(!d.shows(field(AxisPart::Value, AxisField::Min)));
    }

    #[test]
    fn a_range_picked_on_the_grid_goes_into_the_field() {
        let book = book();
        let sheet = book.first_sheet();
        let mut d = ChartDialog::new(DrawingId(1), Book::new().first_sheet(), chart(&book));
        let values = at(&d, Field::Series(0, SeriesPart::Values));
        d.begin_pick(values);
        assert!(d.picking());
        assert_eq!(d.label(values), "Series 1 values");
        d.pick_range(
            "Sheet1",
            CellRange::new(CellRef::new(1, 2), CellRef::new(2, 2)),
        );
        assert_eq!(d.buffer.text(), "=Sheet1!$C$2:$C$3");
        // Esc puts the field back.
        d.end_pick(false);
        assert!(!d.picking());
        assert_eq!(d.fields[values].1, "=Sheet1!$B$2:$B$3");
        // Enter keeps the range, on a sheet whose name needs quoting too.
        d.begin_pick(values);
        d.pick_range(
            "My data",
            CellRange::new(CellRef::new(1, 2), CellRef::new(2, 2)),
        );
        d.end_pick(true);
        assert_eq!(d.fields[values].1, "='My data'!$C$2:$C$3");
        d.begin_pick(values);
        d.pick_range(
            "Sheet1",
            CellRange::new(CellRef::new(1, 2), CellRef::new(2, 2)),
        );
        d.end_pick(true);
        let chart = d.result(&book, sheet).unwrap();
        assert_eq!(
            chart.plots[0].series[0]
                .values
                .as_ref()
                .unwrap()
                .formula
                .as_deref(),
            Some("Sheet1!$C$2:$C$3")
        );
        // A name picks a single cell.
        let name = at(&d, Field::Series(0, SeriesPart::Name));
        d.begin_pick(name);
        d.pick_range("Sheet1", CellRange::single(CellRef::new(0, 2)));
        d.end_pick(true);
        assert_eq!(d.fields[name].1, "=Sheet1!$C$1");
    }

    #[test]
    fn the_dialog_gives_the_chart_a_style_of_its_gallery() {
        let book = book();
        let sheet = book.first_sheet();
        let chart = zcel_io::chart_in_its_style(&chart(&book), &book, sheet);
        assert_eq!(chart.style, Some(201));
        assert_eq!(chart.styles().len(), 14, "Excel's gallery");
        let mut d = ChartDialog::new(DrawingId(1), Book::new().first_sheet(), chart.clone());
        // Style 2 (202) puts the legend on top, labels the columns and
        // takes the value axis away.
        d.set_palette(12);
        d.set_style(202, &book, sheet);
        let styled = d.result(&book, sheet).unwrap();
        assert_eq!(styled.style, Some(202));
        assert_eq!(styled.palette, 12, "picked before, kept");
        assert_eq!(styled.legend, Some(LegendPos::Top));
        assert!(styled.value_axis.deleted && !styled.value_axis.gridlines);
        assert!(styled.plots[0].series[0].detail.labels.is_some());
        // Picks after it change the styled chart.
        d.set_legend(Some(LegendPos::Bottom));
        let moved = d.result(&book, sheet).unwrap();
        assert_eq!(moved.legend, Some(LegendPos::Bottom));
        assert!(moved.value_axis.deleted);
        // A new kind draws its lines as the gallery's first line style
        // does, its style the first of that gallery.
        d.set_type(ChartType::Line);
        d.adapt_kind(&book, sheet);
        let lines = d.result(&book, sheet).unwrap();
        assert_eq!(lines.style, Some(227));
        assert_eq!(lines.plots[0].series[0].line_width, Some(2.25));
        assert_eq!(lines.plots[0].series[0].markers, Some(false));
    }

    #[test]
    fn the_dialog_sets_the_palette_point_colours_and_the_secondary_axis() {
        use zcel_core::chart::{Plot, Series};
        let book = book();
        let sheet = book.first_sheet();
        let mut chart = chart(&book);
        let d = ChartDialog::new(DrawingId(1), Book::new().first_sheet(), chart.clone());
        let secondary = |f| Field::Axis(AxisPart::SecondaryValue, f);
        assert!(!d.shows(secondary(AxisField::Max)), "no plot on it");
        chart.plots.push(Plot {
            kind: ChartType::Line.plot_kind(),
            series: vec![Series {
                index: 1,
                values: Some(Source::reading("Sheet1!$C$2:$C$3")),
                ..Series::default()
            }],
            vary_colors: false,
            secondary: true,
            lines: Default::default(),
        });
        let mut d = ChartDialog::new(DrawingId(1), Book::new().first_sheet(), chart);
        assert!(d.shows(secondary(AxisField::Max)));
        type_in(&mut d, secondary(AxisField::Max), "8");
        type_in(&mut d, secondary(AxisField::Title), "Costs");
        // A title read from a cell is typed as one, and shown with its
        // text.
        type_in(
            &mut d,
            Field::Axis(AxisPart::Value, AxisField::Title),
            "=Sheet1!$C$1",
        );
        d.set_palette(14);
        d.pick_point(0, 1);
        assert_eq!(d.point(0), 1);
        d.set_point_color(0, d.point(0), Some(0xFF0000));
        let edited = d.result(&book, sheet).unwrap();
        assert_eq!(edited.palette, 14);
        assert_eq!(edited.secondary_value_axis.max, Some(8.));
        assert_eq!(
            edited.axis_input(AxisPart::SecondaryValue, AxisField::Title),
            "Costs"
        );
        let title = edited.value_axis.title.as_ref().unwrap();
        assert_eq!(title.formula.as_deref(), Some("Sheet1!$C$1"));
        assert_eq!(
            book.chart_data(sheet, &edited).axis_titles[1].as_deref(),
            Some("Costs")
        );
        assert_eq!(edited.plots[0].series[0].point_fills, [(1, 0xFF0000)]);
        // Back to automatic, the point takes the series' colour again.
        d.set_point_color(0, 1, None);
        let back = d.result(&book, sheet).unwrap();
        assert!(back.plots[0].series[0].point_fills.is_empty());
        // Untouched, a title read from a cell stays as it was.
        let mut again = ChartDialog::new(DrawingId(1), Book::new().first_sheet(), edited.clone());
        assert_eq!(again.result(&book, sheet).unwrap(), edited);
    }

    /// A PivotChart's series are its table's, as in Excel, whose Select
    /// Data Source greys Add, Edit and Remove for one.
    #[test]
    fn a_pivot_charts_series_are_not_read_from_other_cells() {
        let book = book();
        let sheet = book.first_sheet();
        let mut chart = chart(&book);
        let values = Field::Series(0, SeriesPart::Values);
        let plain = ChartDialog::new(DrawingId(1), sheet, chart.clone());
        assert!(plain.shows(values) && !plain.follows_table());

        chart.pivot = Some(zcel_core::chart::PivotLink::new(sheet, "PivotTable1", 0));
        let mut d = ChartDialog::new(DrawingId(1), sheet, chart.clone());
        assert!(d.follows_table());
        for part in [SeriesPart::Name, SeriesPart::Categories, SeriesPart::Values] {
            assert!(!d.shows(Field::Series(0, part)));
        }
        // Nor does a field that is not shown change what they read.
        let at = at(&d, values);
        d.fields[at].1 = "=Sheet1!$C$2:$C$3".to_owned();
        assert_eq!(d.result(&book, sheet).unwrap(), chart);
    }

    #[gpui::test]
    fn a_pivot_chart_has_no_buttons_for_adding_and_removing_series(cx: &mut gpui::TestAppContext) {
        use gpui::accesskit::Role;

        use crate::workbook::a11y_shell::seen;

        cx.update(|cx| cx.bind_keys(crate::workbook::key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| s.insert_chart(ChartForm::ClusteredColumn).unwrap());
        });
        let buttons = |vcx: &mut gpui::VisualTestContext| -> Vec<String> {
            vcx.dispatch_action(EditChart);
            vcx.run_until_parked();
            let frame = seen::last_frame().into_iter();
            let names = frame
                .filter(|a| a.role == Role::Button)
                .map(|a| a.label.to_string());
            let names = names.collect();
            vcx.simulate_keystrokes("escape");
            vcx.run_until_parked();
            names
        };
        let plain = buttons(vcx);
        assert!(plain.iter().any(|n| n == "Add Series") && plain.iter().any(|n| n == "Remove"));
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                let sheet = s.sheet();
                let (id, chart) = s.selected_chart().unwrap();
                let mut chart = Chart::clone(&chart);
                chart.pivot = Some(zcel_core::chart::PivotLink::new(sheet, "PivotTable1", 0));
                assert!(s.book.set_chart(sheet, id, chart));
            });
        });
        let of_table = buttons(vcx);
        assert!(!of_table.iter().any(|n| n == "Add Series" || n == "Remove"));
        assert!(of_table.iter().any(|n| n == "OK"));
    }

    #[test]
    fn a_chart_with_depth_is_turned_in_the_dialog() {
        let book = book();
        let sheet = book.first_sheet();
        let mut flat = chart(&book);
        let d = ChartDialog::new(DrawingId(1), sheet, flat.clone());
        assert!(!d.shows(Field::View(ViewField::X)));

        flat.set_form(ChartForm::Clustered3dColumn);
        let mut d = ChartDialog::new(DrawingId(1), sheet, flat.clone());
        assert_eq!(d.result(&book, sheet).unwrap(), flat);
        assert!(!d.shows(Field::View(ViewField::Perspective)));
        d.toggle_right_angle();
        d.toggle_autoscale();
        d.set_bar_shape(BarShape::Cylinder);
        type_in(&mut d, Field::View(ViewField::X), "130");
        type_in(&mut d, Field::View(ViewField::Perspective), "40");
        type_in(&mut d, Field::View(ViewField::Height), "60");
        let view = d.result(&book, sheet).unwrap().view.unwrap();
        assert_eq!((view.turn, view.tip, view.perspective), (130., 15., 80.));
        assert_eq!((view.right_angle, view.height), (false, Some(60.)));
        assert_eq!(view.shape, BarShape::Cylinder);

        type_in(&mut d, Field::View(ViewField::X), "400");
        assert_eq!(
            d.result(&book, sheet).unwrap_err(),
            "X Rotation: Type a number from 0 to 360"
        );
        // Back to how Excel turns a new one, its shape and height kept.
        d.reset_rotation();
        let view = d.result(&book, sheet).unwrap().view.unwrap();
        assert_eq!((view.turn, view.right_angle), (20., true));
        assert_eq!(view.height, Some(60.));
    }

    #[gpui::test]
    fn turning_a_chart_is_one_step_and_its_controls_say_what_they_are(
        cx: &mut gpui::TestAppContext,
    ) {
        use gpui::accesskit::Role;

        use crate::workbook::a11y_shell::seen;

        cx.update(|cx| cx.bind_keys(crate::workbook::key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.insert_chart(ChartForm::Clustered3dColumn).unwrap()
            });
        });
        let view = |vcx: &mut gpui::VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let sheet = wb.state.book.first_sheet();
                let drawings = wb.state.book.drawings(sheet);
                match &drawings.last().unwrap().kind {
                    zcel_core::DrawingKind::Chart(chart) => chart.view,
                    _ => panic!("not a chart"),
                }
            })
        };
        let before = view(vcx).unwrap();
        vcx.dispatch_action(EditChart);
        vcx.run_until_parked();
        let of = |role: Role, name: &str| {
            seen::last_frame()
                .into_iter()
                .find(|a| a.role == role && a.label == name)
                .unwrap_or_else(|| panic!("no {name}"))
        };
        of(Role::TextInput, "X Rotation");
        of(Role::TextInput, "Depth (% of base)");
        of(Role::CheckBox, "Right Angle Axes");
        of(Role::CheckBox, "Autoscale");
        of(Role::Button, "Default Rotation");
        of(Role::ComboBox, "Column Shape");
        wb.update(vcx, |wb, cx| {
            wb.chart_dialog_mut(cx, |d| {
                type_in(d, Field::View(ViewField::X), "70");
                type_in(d, Field::View(ViewField::Y), "30");
            });
        });
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let turned = view(vcx).unwrap();
        assert_eq!((turned.turn, turned.tip), (70., 30.));
        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.undo()));
        assert_eq!(view(vcx), Some(before));
    }
}
