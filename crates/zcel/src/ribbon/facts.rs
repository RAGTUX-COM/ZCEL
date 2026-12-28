//! What the ribbon's controls show: the facts of a frame, read from
//! `GridState` once, and the functions that turn them into the state of
//! a control. Nothing here knows about a window.

use gpui::SharedString;
use zcel_core::chart::{
    AxisPart, Chart, ChartElement, DataTable, ErrorChoice, FieldButtons, LabelChoice, LabelPos,
    LegendPos, PlotKind, PlotLine, TitlePlace, TrendChoice,
};
use zcel_core::diagram::NodeEdit;
use zcel_core::{DrawingKind, HAlign, NumberFormat, Rotation, SparklineKind, Underline, VAlign};
use zcel_io::diagrams::DesignNow;

use super::model::{Context, ControlState};
use super::tabs::Objects;
use crate::state::{
    GridState, PivotDesign, PivotStyleOption, SlicerMeasure, SparklinePoint, TableOption,
    ThemeChoice,
};
use crate::workbook::ribbon_actions::{self as ra, CalcMode, FocusCell, PageFacts, WindowFacts};

/// The facts of a frame.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    /// An entry is in progress, in the cell or the formula bar.
    pub editing: bool,
    /// The entry is text, whose characters take fonts of their own.
    pub editing_text: bool,
    /// The font the active cell shows, or the characters being typed:
    /// its family (the workbook's when it has none of its own) and its
    /// size in points.
    pub font: SharedString,
    pub font_size: SharedString,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub align: HAlign,
    pub v_align: VAlign,
    pub wrap: bool,
    /// How the active cell's text is turned.
    pub rotation: Rotation,
    /// The active cell is part of a merged cell.
    pub merged: bool,
    /// What the number format box calls the active cell's format.
    pub number_format: &'static str,
    /// The contextual tabs' contexts the selection brings.
    pub contexts: Vec<Context>,
    /// How many tables, charts and the like there are, by which the
    /// ribbon tells one just made (`tabs.rs`).
    pub objects: Objects,
    /// A picture, a chart or another drawing is selected.
    pub drawing: bool,
    /// How many are selected, and whether they can be made a group or
    /// taken apart.
    pub objects_selected: usize,
    pub can_group: bool,
    /// The shape selected can hold text: it is no line.
    pub shape_text: bool,
    pub can_ungroup: bool,
    /// A selected drawing was in a group taken apart.
    pub can_regroup: bool,
    /// Cells of this book are copied that a picture can be pasted of.
    pub cells_to_picture: bool,
    /// What a dragged drawing snaps to.
    pub snaps: crate::state::Snaps,
    /// The height and the width of the selected object, as the Size boxes
    /// show them.
    pub object_size: Option<(SharedString, SharedString)>,
    /// A text box is waited for: the next drag on the sheet draws it.
    pub draws_text_box: bool,
    /// Select Objects is on: the pointer selects drawings, not cells.
    pub selects_objects: bool,
    /// The Selection pane is open in the dock.
    pub selection_open: bool,
    /// The selected chart, if one is.
    pub chart: Option<ChartFacts>,
    /// It is a PivotChart with more than one field on its axis.
    pub chart_levels: bool,
    /// The selected diagram, if one is.
    pub diagram: Option<DiagramFacts>,
    /// The selected slicer, if one is.
    pub slicer: Option<SlicerFacts>,
    /// The selected timeline, if one is.
    pub timeline: Option<TimelineFacts>,
    /// The table the active cell is in.
    pub table: Option<TableFacts>,
    /// The layout choices that hold for the PivotTable the active cell
    /// is in (empty outside one).
    pub pivot_design: Vec<PivotDesign>,
    /// The active cell is in a PivotTable's values, not on a field's
    /// label: Field Settings is then Value Field Settings, as in Excel.
    pub pivot_value: bool,
    /// The field at the active cell has another under it, so its items
    /// can be expanded and collapsed.
    pub pivot_collapses: bool,
    /// What the PivotTable and the field at the active cell are called.
    pub pivot_name: String,
    /// A value clicked in a formula is written as GETPIVOTDATA.
    pub pivot_formulas: bool,
    /// The PivotTable has a report filter.
    pub pivot_pages: bool,
    /// The first cells on circular references and what they are called:
    /// with their sheet where it is another than the one shown.
    pub circular: Vec<(zcel_core::SheetId, zcel_core::CellRef, SharedString)>,
    /// Whether the PivotTable in hand has a slicer or a timeline it is or
    /// can be connected to.
    pub pivot_filters: bool,
    pub pivot_field_name: String,
    /// The PivotTable shows its + and - buttons, and its field headers.
    pub pivot_buttons: bool,
    pub pivot_headers: bool,
    /// Its Row Headers, Column Headers, Banded Rows and Banded Columns.
    pub pivot_style: [bool; 4],
    /// The sparkline group of the selection.
    pub sparkline: Option<SparklineFacts>,
    /// The header or footer being typed in Page Layout view.
    pub header_footer: Option<HeaderFacts>,
    /// The equation the caret is in, in the text of a shape.
    pub equation: Option<EquationFacts>,
    /// The active cell is in a range with filter buttons.
    pub filtered: bool,
    /// A filter hides rows by something, which Clear takes off.
    pub can_clear_filter: bool,
    /// There are criteria to filter by again.
    pub can_reapply_filter: bool,
    pub frozen: bool,
    pub split: bool,
    pub gridlines: bool,
    pub headings: bool,
    pub right_to_left: bool,
    /// The formula bar is in the window. The view knows it, not the state.
    pub formula_bar: bool,
    /// Whether View > Ruler is ticked.
    pub ruler: bool,
    /// Focus Cell and its choices, the view's too.
    pub focus_cell: FocusCell,
    /// Formulas are shown in place of their values.
    pub formulas: bool,
    /// The view the sheet is drawn in.
    pub view_mode: zcel_core::SheetViewMode,
    /// A chart sheet is shown, which has no pages of cells to preview.
    pub on_chart_sheet: bool,
    /// The Format Painter holds formats.
    pub painter: bool,
    pub sheet_protected: bool,
    pub workbook_protected: bool,
    /// The workbook is marked as final.
    pub is_final: bool,
    /// The built-in theme, colours, fonts and effects the workbook is in, those
    /// it is in.
    pub theme: Vec<ThemeChoice>,
    /// The theme's heading font and its body font.
    pub theme_fonts: (String, String),
    /// The PivotTable Fields pane is open. The workbook's view sets it:
    /// `GridState` does not know.
    pub field_list_open: bool,
    /// The Comments pane is open in the dock.
    pub comments_open: bool,
    /// The Watch Window is open in the dock.
    pub watch_open: bool,
    /// The Accessibility Assistant, Alt Text and Workbook Performance
    /// panes are.
    pub accessibility_open: bool,
    pub alt_text_open: bool,
    /// A picture is being cropped by hand.
    pub cropping: bool,
    /// The sheet has a picture behind its cells.
    pub has_background: bool,
    pub performance_open: bool,
    /// So is the Workbook Links pane, and the workbook has links to show
    /// in it.
    pub links_open: bool,
    pub has_book_links: bool,
    /// So is the Clipboard pane.
    pub clipboard_open: bool,
    /// The Navigation pane is.
    pub navigation_open: bool,
    /// The other windows, as the view last saw them.
    pub windows: WindowFacts,
    /// A dialog has the window, so no command of the ribbon runs. Set by
    /// the view too.
    pub modal: bool,
    /// The names Use in Formula lists.
    pub names: Vec<SharedString>,
    /// How the sheet prints, for Page Layout.
    pub page: PageFacts,
    /// How the workbook calculates.
    pub calculation: CalcMode,
    /// Every note of the workbook is kept in sight.
    pub all_notes_shown: bool,
    /// Whether sheets are grouped, which Fill > Across Worksheets needs.
    pub grouped: bool,
}

/// What the SmartArt Design tab shows of the selected diagram.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DiagramFacts {
    pub design: DesignNow,
    /// Its layout is one of who is under whom.
    pub is_hierarchy: bool,
    /// One of its shapes is selected, and what can be done with that.
    pub on_shape: bool,
    pub edits: Vec<NodeEdit>,
}

impl DiagramFacts {
    pub fn read(state: &GridState) -> Option<Self> {
        let (_, _, read) = state.read_diagram()?;
        Some(Self {
            design: read.design,
            is_hierarchy: read.shown.is_hierarchy,
            on_shape: state.diagram_node().is_some(),
            edits: state.diagram_node_edits(),
        })
    }
}

/// What the Slicer tab shows of the selected slicer, its lengths in
/// inches.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SlicerFacts {
    pub caption: SharedString,
    pub columns: SharedString,
    pub button: (SharedString, SharedString),
    pub size: (SharedString, SharedString),
    /// It filters PivotTables, which it can be connected to.
    pub of_pivot: bool,
}

impl SlicerFacts {
    fn read(state: &GridState) -> Option<Self> {
        let (id, slicer) = state.selected_slicer()?;
        let value = |what| -> SharedString {
            let value = state.slicer_measure(id, what).unwrap_or_default();
            what.show(value).into()
        };
        Some(Self {
            caption: slicer.caption.clone().into(),
            columns: value(SlicerMeasure::Columns),
            button: (
                value(SlicerMeasure::ButtonHeight),
                value(SlicerMeasure::ButtonWidth),
            ),
            size: (value(SlicerMeasure::Height), value(SlicerMeasure::Width)),
            of_pivot: state
                .slicer_cache_of(id)
                .is_some_and(|c| c.source == zcel_core::SlicerSource::Pivot),
        })
    }
}

/// What the Timeline tab shows of the selected timeline, its lengths in
/// inches.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TimelineFacts {
    pub caption: SharedString,
    pub size: (SharedString, SharedString),
    pub header: bool,
    pub label: bool,
    pub scrollbar: bool,
    pub level: bool,
}

impl TimelineFacts {
    fn read(state: &GridState) -> Option<Self> {
        let (id, timeline) = state.selected_timeline()?;
        let value = |what: SlicerMeasure| -> SharedString {
            what.show(state.slicer_measure(id, what).unwrap_or_default())
                .into()
        };
        Some(Self {
            caption: timeline.caption.clone().into(),
            size: (value(SlicerMeasure::Height), value(SlicerMeasure::Width)),
            header: timeline.show_header,
            label: timeline.show_label,
            scrollbar: timeline.show_bar,
            level: timeline.show_level,
        })
    }
}

/// A table's name and the options of its Table Style Options group.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TableFacts {
    pub name: SharedString,
    pub header_row: bool,
    pub total_row: bool,
    pub banded_rows: bool,
    pub banded_columns: bool,
    pub first_column: bool,
    pub last_column: bool,
    pub filter_buttons: bool,
}

/// What Add Chart Element's menu shows of a chart.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChartFacts {
    /// Its bars run sideways: the horizontal axis is the values'.
    pub sideways: bool,
    /// The menu's elements the chart's kind can have, and those it shows.
    pub takes: Vec<ChartElement>,
    pub shows: Vec<ChartElement>,
    /// It has plots on the secondary axes.
    pub secondary: bool,
    /// What each of Quick Layout's layouts for its kind shows.
    pub layouts: Vec<SharedString>,
    /// It is of a kind Excel 2016 brought.
    pub newer: bool,
    /// Its kind has a gallery of styles.
    pub styled: bool,
    /// What it is called.
    pub name: String,
    /// The buttons a PivotChart shows.
    pub field_buttons: Option<FieldButtons>,
    /// The parts the Chart Elements box lists, which of them is selected
    /// and what the box says: the name of the selected part, a point or
    /// a legend entry too.
    pub parts: Vec<SharedString>,
    pub part: Option<usize>,
    pub part_name: SharedString,
    /// The part that is selected (the chart's area when none is) takes a
    /// fill, an outline, and can be put back as the chart's style has it.
    pub fills: bool,
    pub outlines: bool,
    pub resets: bool,
}

impl ChartFacts {
    pub fn read(chart: &Chart) -> Self {
        let mut facts = Self {
            sideways: chart.plots.iter().any(|p| {
                matches!(
                    p.kind,
                    PlotKind::Bar {
                        horizontal: true,
                        ..
                    }
                )
            }),
            secondary: chart.has_secondary_axis(),
            field_buttons: chart.pivot.as_ref().map(|link| link.buttons),
            newer: chart
                .plots
                .iter()
                .any(|p| matches!(p.kind, PlotKind::Extended(_))),
            styled: !chart.styles().is_empty(),
            layouts: (1..=chart.layout_count())
                .map(|n| chart.layout_shows(n).join(", ").into())
                .collect(),
            ..Self::default()
        };
        for element in CHART_ELEMENTS {
            if chart.takes_element(element) {
                facts.takes.push(element);
                if chart.shows_element(element) {
                    facts.shows.push(element);
                }
            }
        }
        facts
    }
}

/// How many cells the Circular References list names.
const MOST_CIRCULAR: usize = 20;

fn circular(state: &GridState) -> Vec<(zcel_core::SheetId, zcel_core::CellRef, SharedString)> {
    let mut all = state.circular_references();
    // Those of the sheet shown come first.
    all.sort_by_key(|(sheet, _)| *sheet != state.sheet());
    all.truncate(MOST_CIRCULAR);
    all.into_iter()
        .map(|(sheet, at)| {
            let cell = format!("${}${}", zcel_core::column_name(at.col), at.row + 1);
            let name = match sheet == state.sheet() {
                true => cell,
                false => {
                    let of = zcel_core::formula::quote_sheet_name(state.book.sheet_name(sheet));
                    format!("{of}!{cell}")
                }
            };
            (sheet, at, name.into())
        })
        .collect()
}

/// Every element of Add Chart Element's menu.
const CHART_ELEMENTS: [ChartElement; 54] = {
    use ChartElement::{
        Axis, AxisTitle, DataLabels, ErrorBars, Gridlines, Legend, Lines, MinorGridlines, Title,
        Trendline, UpDownBars,
    };
    use LabelChoice::{At, Shown};
    [
        Axis(AxisPart::SecondaryCategory),
        Axis(AxisPart::SecondaryValue),
        AxisTitle(AxisPart::SecondaryCategory),
        AxisTitle(AxisPart::SecondaryValue),
        Gridlines(AxisPart::SecondaryCategory),
        Gridlines(AxisPart::SecondaryValue),
        MinorGridlines(AxisPart::Category),
        MinorGridlines(AxisPart::Value),
        MinorGridlines(AxisPart::SecondaryCategory),
        MinorGridlines(AxisPart::SecondaryValue),
        DataLabels(None),
        DataLabels(Some(Shown)),
        DataLabels(Some(LabelChoice::Callout)),
        DataLabels(Some(At(LabelPos::Center))),
        DataLabels(Some(At(LabelPos::InsideEnd))),
        DataLabels(Some(At(LabelPos::InsideBase))),
        DataLabels(Some(At(LabelPos::OutsideEnd))),
        DataLabels(Some(At(LabelPos::BestFit))),
        DataLabels(Some(At(LabelPos::Left))),
        DataLabels(Some(At(LabelPos::Right))),
        DataLabels(Some(At(LabelPos::Above))),
        DataLabels(Some(At(LabelPos::Below))),
        ErrorBars(None),
        ErrorBars(Some(ErrorChoice::StandardError)),
        ErrorBars(Some(ErrorChoice::Percentage)),
        ErrorBars(Some(ErrorChoice::StandardDeviation)),
        Trendline(None),
        Trendline(Some(TrendChoice::Linear)),
        Trendline(Some(TrendChoice::Exponential)),
        Trendline(Some(TrendChoice::LinearForecast)),
        Trendline(Some(TrendChoice::MovingAverage)),
        Lines(PlotLine::Series),
        Axis(AxisPart::Category),
        Axis(AxisPart::Value),
        AxisTitle(AxisPart::Category),
        AxisTitle(AxisPart::Value),
        Gridlines(AxisPart::Category),
        Gridlines(AxisPart::Value),
        Title(None),
        Title(Some(TitlePlace::Above)),
        Title(Some(TitlePlace::Overlay)),
        ChartElement::DataTable(None),
        ChartElement::DataTable(Some(DataTable { keys: true })),
        ChartElement::DataTable(Some(DataTable { keys: false })),
        Legend(None),
        Legend(Some(LegendPos::Right)),
        Legend(Some(LegendPos::Top)),
        Legend(Some(LegendPos::Left)),
        Legend(Some(LegendPos::Bottom)),
        Lines(PlotLine::None),
        Lines(PlotLine::Drop),
        Lines(PlotLine::HighLow),
        UpDownBars(false),
        UpDownBars(true),
    ]
};

/// A sparkline group's kind and the points it picks out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SparklineFacts {
    pub kind: SparklineKind,
    pub high: bool,
    pub low: bool,
    pub negative: bool,
    pub first: bool,
    pub last: bool,
    pub markers: bool,
}

/// The places in the Themes, Colors, Fonts and Effects lists of what the
/// workbook's theme is in.
fn theme_choices(state: &GridState) -> Vec<ThemeChoice> {
    use zcel_core::theme::{COLOR_SETS, FONT_SETS, THEMES};
    let themes = (0..THEMES.len()).map(ThemeChoice::Theme);
    let colors = (0..COLOR_SETS.len()).map(ThemeChoice::Colors);
    let fonts = (0..FONT_SETS.len()).map(ThemeChoice::Fonts);
    let effects = (0..zcel_io::themes::EFFECT_LABELS.len()).map(ThemeChoice::Effects);
    let all = themes.chain(colors).chain(fonts).chain(effects);
    all.filter(|c| state.theme_is(*c)).collect()
}

const PIVOT_STYLE_OPTIONS: [PivotStyleOption; 4] = [
    PivotStyleOption::RowHeaders,
    PivotStyleOption::ColumnHeaders,
    PivotStyleOption::BandedRows,
    PivotStyleOption::BandedColumns,
];

/// Every layout choice of the PivotTable Design tab's menus.
const PIVOT_DESIGNS: [PivotDesign; 14] = {
    use PivotDesign::{BlankRows, GrandTotals, Layout, RepeatLabels, Subtotals};
    use zcel_core::{PivotLayout, PivotSubtotals};
    [
        Layout(PivotLayout::Compact),
        Layout(PivotLayout::Outline),
        Layout(PivotLayout::Tabular),
        RepeatLabels(true),
        RepeatLabels(false),
        BlankRows(true),
        BlankRows(false),
        Subtotals(PivotSubtotals::Hidden),
        Subtotals(PivotSubtotals::Bottom),
        Subtotals(PivotSubtotals::Top),
        GrandTotals {
            rows: false,
            cols: false,
        },
        GrandTotals {
            rows: true,
            cols: true,
        },
        GrandTotals {
            rows: true,
            cols: false,
        },
        GrandTotals {
            rows: false,
            cols: true,
        },
    ]
};

/// What the number format box calls `format`.
pub fn format_label(format: Option<&NumberFormat>) -> &'static str {
    let Some(format) = format else {
        return "General";
    };
    match format.code() {
        "" | "General" => "General",
        "#,##0.00" | "0.00" | "#,##0" | "0" => "Number",
        "$#,##0.00" => "Currency",
        "0%" | "0.00%" => "Percent",
        "0.00E+00" => "Scientific",
        "yyyy-mm-dd" => "Date",
        "h:mm:ss" | "h:mm" | "h:mm AM/PM" => "Time",
        _ if format.is_date() => "Date",
        _ => "Custom",
    }
}

impl Facts {
    /// The facts of `state` as it is now.
    pub fn read(state: &GridState) -> Self {
        let active = state.active();
        let mut style = state.style_at(active);
        let entry_font = state.entry_font();
        // While text is edited the font controls show the characters' font.
        if let Some(font) = &entry_font {
            let cell = style;
            style = font.over(&cell);
            if cell.font_family.is_none()
                && style.font_family == Some(state.book.default_font().family)
            {
                style.font_family = None;
            }
        }
        // A cell with no font of its own is in the workbook's, which the
        // box names as Excel's does.
        let font = style
            .font_family
            .unwrap_or(state.book.default_font().family)
            .name();
        let size = state.book.default_font().points_of(style.font_size);

        // The Font group shows the text of a selected shape.
        let (font, size) = match state.shape_look() {
            Some(look) => {
                style.bold = look.bold;
                style.italic = look.italic;
                style.underline = match look.underline {
                    zcel_core::shape::text::Underline::None => Underline::None,
                    _ => Underline::Single,
                };
                let theme = &state.book.theme().fonts;
                let font = match look.family.as_deref() {
                    None | Some("+mn-lt") => theme.minor.clone(),
                    Some("+mj-lt") => theme.major.clone(),
                    Some(name) => name.to_owned(),
                };
                (font, look.size as f32)
            }
            None => (font.to_string(), size),
        };
        // And the text of a selected part of a chart.
        let (font, size) = match state.chart_part_text() {
            Some(text) => {
                style.bold = text.face.bold;
                style.italic = text.face.italic;
                style.underline = if text.face.underline {
                    Underline::Single
                } else {
                    Underline::None
                };
                let theme = &state.book.theme().fonts.minor;
                let family = text.face.family.map(|f| f.name().to_owned());
                (
                    family.unwrap_or_else(|| theme.clone()),
                    text.size * 72. / 96.,
                )
            }
            None => (font, size),
        };
        if let Some((across, down)) = state.shape_lay() {
            use zcel_core::shape::text::{TextAlign, TextAnchor};
            style.h_align = match across {
                TextAlign::Left => HAlign::Left,
                TextAlign::Center => HAlign::Center,
                TextAlign::Right => HAlign::Right,
                _ => HAlign::General,
            };
            style.v_align = match down {
                TextAnchor::Top => VAlign::Top,
                TextAnchor::Middle => VAlign::Center,
                TextAnchor::Bottom => VAlign::Bottom,
            };
        }

        let drawing = state.selected_drawing().map(|d| &d.kind);
        let table = state.active_table().map(|t| {
            let on = |option| state.table_option(option) == Some(true);
            TableFacts {
                name: t.name.clone().into(),
                header_row: on(TableOption::HeaderRow),
                total_row: on(TableOption::TotalRow),
                banded_rows: on(TableOption::BandedRows),
                banded_columns: on(TableOption::BandedColumns),
                first_column: on(TableOption::FirstColumn),
                last_column: on(TableOption::LastColumn),
                filter_buttons: on(TableOption::FilterButtons),
            }
        });
        let pivot = state.active_pivot().is_some();
        let sparkline = state.selected_sparkline_group().map(|g| SparklineFacts {
            kind: g.kind,
            high: SparklinePoint::High.is_shown(&g),
            low: SparklinePoint::Low.is_shown(&g),
            negative: SparklinePoint::Negative.is_shown(&g),
            first: SparklinePoint::First.is_shown(&g),
            last: SparklinePoint::Last.is_shown(&g),
            markers: SparklinePoint::Markers.is_shown(&g),
        });

        // A selected drawing takes the place of the cell under it: its
        // tabs show, and the table's or PivotTable's do not.
        let mut contexts = Vec::new();
        match drawing {
            Some(DrawingKind::Chart(_)) => {
                if state.chart_pivot().is_some() {
                    contexts.push(Context::PivotChart);
                }
                contexts.push(Context::Chart);
            }
            Some(DrawingKind::Picture(_)) => contexts.push(Context::Picture),
            Some(DrawingKind::Shape(_)) => contexts.push(Context::Shape),
            Some(DrawingKind::Diagram(_)) => contexts.push(Context::Diagram),
            Some(DrawingKind::Slicer(_)) => contexts.push(Context::Slicer),
            Some(DrawingKind::Timeline(_)) => contexts.push(Context::Timeline),
            Some(
                DrawingKind::Control(_)
                | DrawingKind::Embedded(_)
                | DrawingKind::Signature(_)
                | DrawingKind::Other(_),
            ) => {}
            None => {
                if table.is_some() {
                    contexts.push(Context::Table);
                }
                if pivot {
                    contexts.push(Context::PivotTable);
                }
                if sparkline.is_some() {
                    contexts.push(Context::Sparkline);
                }
            }
        }

        let (mut charts, mut pictures, mut shapes, mut diagrams) = (0, 0, 0, 0);
        let (mut slicers, mut timelines) = (0, 0);
        let mut pivot_charts = 0;
        for d in state.drawings() {
            match &d.kind {
                DrawingKind::Chart(chart) => {
                    charts += 1;
                    pivot_charts += usize::from(chart.pivot.is_some());
                }
                DrawingKind::Picture(_) => pictures += 1,
                DrawingKind::Shape(_) => shapes += 1,
                DrawingKind::Diagram(_) => diagrams += 1,
                DrawingKind::Slicer(_) => slicers += 1,
                DrawingKind::Timeline(_) => timelines += 1,
                DrawingKind::Control(_)
                | DrawingKind::Embedded(_)
                | DrawingKind::Signature(_)
                | DrawingKind::Other(_) => {}
            }
        }
        let objects = Objects {
            sheet: state.book.sheet_index(state.sheet()).unwrap_or_default(),
            tables: state.book.tables().len(),
            pivots: state.book.pivot_tables().len(),
            charts,
            pivot_charts,
            pictures,
            shapes,
            diagrams,
            slicers,
            timelines,
            sparklines: state
                .book
                .sparklines(state.sheet())
                .map_or(0, |s| s.groups().len()),
        };
        let frozen = state.frozen();
        Self {
            editing: state.editor().is_some(),
            editing_text: entry_font.is_some(),
            font: font.into(),
            font_size: format!("{size}").into(),
            bold: style.bold,
            italic: style.italic,
            underline: style.underline != Underline::None,
            align: style.h_align,
            v_align: style.v_align,
            wrap: style.wrap,
            rotation: style.rotation,
            merged: state.merge_at(active).is_some(),
            number_format: format_label(state.format_at(active)),
            contexts,
            objects,
            drawing: drawing.is_some(),
            objects_selected: state.selected_drawings().len(),
            can_group: state.can_group(),
            shape_text: state.shape_has_text(),
            can_ungroup: state.can_ungroup(),
            can_regroup: state.can_regroup(),
            cells_to_picture: state.can_edit_objects()
                && state.clip().is_some_and(|c| c.pictured().is_some()),
            snaps: crate::state::Snaps::default(),
            object_size: state
                .object_size()
                .map(|(w, h)| (ra::inches(h).into(), ra::inches(w).into())),
            draws_text_box: false,
            selects_objects: false,
            selection_open: false,
            chart: match drawing {
                Some(DrawingKind::Chart(chart)) => {
                    let mut facts = ChartFacts::read(chart);
                    let name = state.selected_drawing().map(|d| d.name.clone());
                    facts.name = name.unwrap_or_default();
                    let (parts, part) = state.chart_part_names();
                    facts.parts = parts.into_iter().map(Into::into).collect();
                    facts.part = part;
                    facts.part_name = state.chart_part_name().unwrap_or_default().into();
                    let takes = state.chart_part_takes();
                    facts.fills = takes.fill;
                    facts.outlines = takes.line;
                    let any = takes.fill || takes.line || takes.text;
                    facts.resets = any && facts.styled && chart.style.is_some();
                    Some(facts)
                }
                _ => None,
            },
            chart_levels: state
                .chart_pivot()
                .is_some_and(|i| state.book.pivot_tables()[i].rows.len() > 1),
            diagram: DiagramFacts::read(state),
            slicer: SlicerFacts::read(state),
            timeline: TimelineFacts::read(state),
            table,
            pivot_design: PIVOT_DESIGNS
                .into_iter()
                .filter(|d| state.pivot_design_is(*d) == Some(true))
                .collect(),
            pivot_collapses: state.active_pivot_field_can_collapse(),
            pivot_name: state
                .active_pivot()
                .map(|i| state.book.pivot_tables()[i].name.clone())
                .unwrap_or_default(),
            pivot_formulas: state.pivot_formulas(),
            pivot_pages: state.has_pivot_pages(),
            circular: circular(state),
            pivot_filters: !state.filter_connections().is_empty(),
            pivot_field_name: state.active_pivot_field_name().unwrap_or_default(),
            pivot_buttons: state
                .active_pivot()
                .is_some_and(|i| state.book.pivot_tables()[i].show_buttons),
            pivot_headers: state
                .active_pivot()
                .is_some_and(|i| state.book.pivot_tables()[i].show_headers),
            pivot_style: PIVOT_STYLE_OPTIONS.map(|o| state.pivot_style_option(o) == Some(true)),
            pivot_value: state.active_pivot().is_some_and(|i| {
                let table = &state.book.pivot_tables()[i];
                let start = table.range.start;
                !table.data.is_empty()
                    && active.row >= start.row + table.header_rows
                    && active.col >= start.col + table.label_cols
            }),
            sparkline,
            filtered: state.filter_at(active).is_some(),
            can_clear_filter: state.can_clear_filter(),
            can_reapply_filter: state.can_reapply_filter(),
            frozen: frozen.rows > 0 || frozen.cols > 0,
            split: state.split().is_some(),
            gridlines: state.show_gridlines(),
            headings: state.show_headings(),
            right_to_left: state.right_to_left(),
            formula_bar: true,
            ruler: state.show_rulers(),
            // The workbook's: `Workbook::header_facts`.
            header_footer: None,
            // The workbook's too: `Workbook::equation_facts`.
            equation: None,
            focus_cell: FocusCell::default(),
            formulas: state.show_formulas(),
            view_mode: state.view_mode(),
            on_chart_sheet: state.on_chart_sheet(),
            painter: state.format_painter().is_some(),
            sheet_protected: state.sheet_protection().is_some(),
            workbook_protected: state.workbook_protected(),
            is_final: state.is_final(),
            theme: theme_choices(state),
            theme_fonts: {
                let fonts = &state.book.theme().fonts;
                (fonts.major.clone(), fonts.minor.clone())
            },
            field_list_open: false,
            comments_open: false,
            watch_open: false,
            accessibility_open: false,
            alt_text_open: false,
            cropping: false,
            has_background: state.book.background(state.sheet()).is_some(),
            performance_open: false,
            links_open: false,
            has_book_links: false,
            clipboard_open: false,
            navigation_open: false,
            windows: WindowFacts::default(),
            modal: false,
            names: state.names_to_use().into_iter().map(Into::into).collect(),
            page: PageFacts::read(state.page_setup()),
            calculation: CalcMode::of(&state.calc_settings()),
            all_notes_shown: state.all_notes_shown(),
            grouped: state.is_grouped(),
        }
    }

    /// The contexts of the selection: the contextual tabs to show.
    pub fn contexts(&self) -> &[Context] {
        &self.contexts
    }

    pub fn has(&self, context: Context) -> bool {
        self.contexts.contains(&context)
    }

    /// Whether a command on cells can run: no dialog has the window and
    /// no entry is in progress. Excel greys out most of its ribbon while
    /// a cell is edited.
    fn idle(&self) -> bool {
        !self.modal && !self.editing
    }

    /// Whether a font command can run: on cells, and on the characters
    /// of text being typed (not on a formula's).
    fn fonts(&self) -> bool {
        !self.modal && (!self.editing || self.editing_text)
    }
}

// The state functions `content.rs` names. Each reads the facts and says
// whether its control is enabled, toggled, and what it shows.

/// A command on cells.
pub fn idle(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle())
}

/// A command that runs while a cell is edited too: the clipboard's.
pub fn always(f: &Facts) -> ControlState {
    ControlState::enabled(!f.modal)
}

/// Calculate Now and Calculate Sheet, which Excel greys in a workbook
/// marked as final.
pub fn calculates(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && !f.is_final)
}

/// What the file keeps of how a sheet is shown, which Excel greys in a
/// workbook marked as final (Normal, the panes and the zoom stay).
pub fn look(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && !f.is_final)
}

/// A data tool over any cells, which Excel greys on a protected sheet,
/// as it does the themes, Define Name, Create from Selection and
/// PivotTable.
pub fn data_tool(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && !f.sheet_protected)
}

/// A data tool that puts rows in or takes them out, which Excel greys
/// on a protected sheet and in a table.
pub fn list_tool(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && !f.sheet_protected && f.table.is_none())
}

/// A command zcel lacks.
pub fn missing(_: &Facts) -> ControlState {
    ControlState::enabled(false)
}

/// A font command with nothing to show.
pub fn fonts(f: &Facts) -> ControlState {
    ControlState::enabled(f.fonts())
}

pub fn font(f: &Facts) -> ControlState {
    fonts(f).value(f.font.clone())
}

pub fn font_size(f: &Facts) -> ControlState {
    fonts(f).value(f.font_size.clone())
}

pub fn bold(f: &Facts) -> ControlState {
    fonts(f).toggled(f.bold)
}

pub fn italic(f: &Facts) -> ControlState {
    fonts(f).toggled(f.italic)
}

pub fn underline(f: &Facts) -> ControlState {
    fonts(f).toggled(f.underline)
}

pub fn align_left(f: &Facts) -> ControlState {
    idle(f).toggled(f.align == HAlign::Left)
}

pub fn align_center(f: &Facts) -> ControlState {
    idle(f).toggled(f.align == HAlign::Center)
}

pub fn align_right(f: &Facts) -> ControlState {
    idle(f).toggled(f.align == HAlign::Right)
}

pub fn align_top(f: &Facts) -> ControlState {
    idle(f).toggled(f.v_align == VAlign::Top)
}

pub fn align_middle(f: &Facts) -> ControlState {
    idle(f).toggled(f.v_align == VAlign::Center)
}

pub fn align_bottom(f: &Facts) -> ControlState {
    idle(f).toggled(f.v_align == VAlign::Bottom)
}

pub fn wrap(f: &Facts) -> ControlState {
    idle(f).toggled(f.wrap)
}

pub fn merged(f: &Facts) -> ControlState {
    idle(f).toggled(f.merged)
}

pub fn number_format(f: &Facts) -> ControlState {
    idle(f).value(f.number_format)
}

pub fn gridlines(f: &Facts) -> ControlState {
    look(f).toggled(f.gridlines)
}

/// Whether the gridlines print, and the headings.
pub fn print_gridlines(f: &Facts) -> ControlState {
    idle(f).toggled(f.page.gridlines)
}

pub fn print_headings(f: &Facts) -> ControlState {
    idle(f).toggled(f.page.headings)
}

/// Scale to Fit's Width and Height boxes.
pub fn fit_wide(f: &Facts) -> ControlState {
    idle(f).value(PageFacts::fit_label(f.page.wide))
}

pub fn fit_tall(f: &Facts) -> ControlState {
    idle(f).value(PageFacts::fit_label(f.page.tall))
}

/// Scale to Fit's Scale, which Excel greys while the sheet is fitted to
/// pages.
pub fn print_scale(f: &Facts) -> ControlState {
    let fitted = f.page.wide.is_some() || f.page.tall.is_some();
    ControlState::enabled(f.idle() && !fitted).value(format!("{}%", f.page.scale))
}

pub fn painter(f: &Facts) -> ControlState {
    idle(f).toggled(f.painter)
}

/// The view the sheet is in: Normal, pressed while it is.
pub fn normal_view(f: &Facts) -> ControlState {
    idle(f).toggled(f.view_mode == zcel_core::SheetViewMode::Normal)
}

/// Page Break Preview, which a chart sheet has not.
pub fn break_preview(f: &Facts) -> ControlState {
    ControlState::enabled(look(f).enabled && !f.on_chart_sheet)
        .toggled(f.view_mode == zcel_core::SheetViewMode::PageBreakPreview)
}

/// The header or footer being typed in place, for the Header & Footer
/// tab.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HeaderFacts {
    /// It is a footer.
    pub in_footer: bool,
    pub different_first: bool,
    pub different_odd_even: bool,
    pub scale_with_document: bool,
    pub align_with_margins: bool,
    /// The section typed in shows a picture.
    pub pictured: bool,
    /// The ready-made headers as this sheet would show them.
    pub presets: Vec<String>,
}

/// The equation being typed in, for the Equation tab.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EquationFacts {
    /// The letters at the caret are ordinary text.
    pub normal: bool,
    /// Something of it is selected.
    pub selected: bool,
}

/// A command of the Equation tab: while the caret is in an equation.
pub fn equation(f: &Facts) -> ControlState {
    ControlState::enabled(!f.modal && f.equation.is_some())
}

/// Normal Text: for what is selected of the equation.
pub fn equation_normal(f: &Facts) -> ControlState {
    let on = f.equation.is_some_and(|e| e.normal);
    ControlState::enabled(!f.modal && f.equation.is_some_and(|e| e.selected)).toggled(on)
}

/// A command of the Header & Footer tab: while one is typed, also
/// during the typing.
pub fn header_footer(f: &Facts) -> ControlState {
    ControlState::enabled(!f.modal && f.header_footer.is_some())
}

fn header_fact(f: &Facts, of: fn(&HeaderFacts) -> bool) -> bool {
    f.header_footer.as_ref().is_some_and(of)
}

pub fn format_header_picture(f: &Facts) -> ControlState {
    ControlState::enabled(!f.modal && header_fact(f, |h| h.pictured))
}

pub fn go_to_header(f: &Facts) -> ControlState {
    ControlState::enabled(!f.modal && header_fact(f, |h| h.in_footer))
}

pub fn go_to_footer(f: &Facts) -> ControlState {
    ControlState::enabled(!f.modal && header_fact(f, |h| !h.in_footer))
}

pub fn header_different_first(f: &Facts) -> ControlState {
    header_footer(f).toggled(header_fact(f, |h| h.different_first))
}

pub fn header_different_odd_even(f: &Facts) -> ControlState {
    header_footer(f).toggled(header_fact(f, |h| h.different_odd_even))
}

pub fn header_scales(f: &Facts) -> ControlState {
    header_footer(f).toggled(header_fact(f, |h| h.scale_with_document))
}

pub fn header_aligns(f: &Facts) -> ControlState {
    header_footer(f).toggled(header_fact(f, |h| h.align_with_margins))
}

/// Insert > Header & Footer, which a chart sheet has not.
pub fn cells_sheet(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && !f.on_chart_sheet)
}

/// Page Layout, which a chart sheet has not.
pub fn page_layout_view(f: &Facts) -> ControlState {
    ControlState::enabled(look(f).enabled && !f.on_chart_sheet)
        .toggled(f.view_mode == zcel_core::SheetViewMode::PageLayout)
}

/// Freeze Panes, which Page Layout view has not.
pub fn panes(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && f.view_mode != zcel_core::SheetViewMode::PageLayout)
}

/// Custom Views, which Excel greys in a workbook with a table.
pub fn custom_views(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && f.objects.tables == 0)
}

pub fn headings(f: &Facts) -> ControlState {
    look(f).toggled(f.headings)
}

/// Whether the sheet runs from right to left.
pub fn right_to_left(f: &Facts) -> ControlState {
    look(f).toggled(f.right_to_left)
}

pub fn formula_bar(f: &Facts) -> ControlState {
    idle(f).toggled(f.formula_bar)
}

pub fn focus_cell(f: &Facts) -> ControlState {
    idle(f).toggled(f.focus_cell.on)
}

/// The ruler belongs to Page Layout view: in the other views Excel
/// shows it greyed.
pub fn ruler(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && f.view_mode == zcel_core::SheetViewMode::PageLayout)
        .toggled(f.ruler)
}

pub fn formulas(f: &Facts) -> ControlState {
    look(f).toggled(f.formulas)
}

pub fn clear_filter(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && f.can_clear_filter)
}

pub fn reapply_filter(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && f.can_reapply_filter)
}

pub fn filter(f: &Facts) -> ControlState {
    idle(f).toggled(f.filtered)
}

/// Arrange All and Hide: where zcel can move and hide its windows.
pub fn place_windows(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && f.windows.can_place)
}

pub fn unhide_window(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && f.windows.can_place && f.windows.hidden)
}

/// View Side by Side, which takes two windows.
pub fn side_by_side(f: &Facts) -> ControlState {
    let two = f.windows.shown.len() > 1;
    ControlState::enabled(f.idle() && f.windows.can_place && two).toggled(f.windows.paired)
}

pub fn scroll_together(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && f.windows.paired).toggled(f.windows.scrolls)
}

pub fn reset_position(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && f.windows.paired)
}

pub fn split(f: &Facts) -> ControlState {
    panes(f).toggled(f.split)
}

/// Protect Sheet, which reads Unprotect Sheet on a protected one.
pub fn protect_sheet(f: &Facts) -> ControlState {
    let state = idle(f);
    if f.sheet_protected {
        state.label("Unprotect Sheet")
    } else {
        state
    }
}

/// Background, which reads Delete Background on a sheet with one.
pub fn background(f: &Facts) -> ControlState {
    let state = ControlState::enabled(f.idle() && !f.sheet_protected);
    if f.has_background {
        state.label("Delete Background")
    } else {
        state
    }
}

pub fn protect_workbook(f: &Facts) -> ControlState {
    idle(f).toggled(f.workbook_protected)
}

/// A command on the selected picture, chart or other drawing.
pub fn drawing(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && f.drawing)
}

/// A command on the selected shape.
pub fn shape(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && f.has(Context::Shape))
}

/// What colours a shape's text, which a line has not got.
pub fn shape_text(f: &Facts) -> ControlState {
    ControlState::enabled(shape(f).enabled && f.shape_text)
}

/// Rotate, for what turns: a shape or a picture.
pub fn turned(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && (f.has(Context::Shape) || f.has(Context::Picture)))
}

/// A command on the selected picture.
pub fn picture(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && f.has(Context::Picture))
}

/// Crop: on while a picture is being cropped by hand.
pub fn crop(f: &Facts) -> ControlState {
    picture(f).toggled(f.cropping)
}

pub fn group(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && (f.can_group || f.can_ungroup || f.can_regroup))
}

/// Align, which has the snaps and the gridlines with nothing selected.
pub fn align(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && !f.on_chart_sheet)
}

pub fn selection_pane(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle()).toggled(f.selection_open)
}

pub fn drawing_text_box(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle()).toggled(f.draws_text_box)
}

/// WordArt and a signature line, which go wherever a shape can be drawn.
pub fn insert_wordart(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle())
}

pub fn object_height(f: &Facts) -> ControlState {
    let size = f.object_size.as_ref().map(|(h, _)| h.clone());
    drawing(f).value(size.unwrap_or_default())
}

pub fn object_width(f: &Facts) -> ControlState {
    let size = f.object_size.as_ref().map(|(_, w)| w.clone());
    drawing(f).value(size.unwrap_or_default())
}

/// A command on the selected slicer.
pub fn slicer(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && f.slicer.is_some())
}

fn slicer_value(f: &Facts, value: fn(&SlicerFacts) -> &SharedString) -> ControlState {
    slicer(f).value(f.slicer.as_ref().map(value).cloned().unwrap_or_default())
}

pub fn slicer_caption(f: &Facts) -> ControlState {
    slicer_value(f, |s| &s.caption)
}

pub fn slicer_columns(f: &Facts) -> ControlState {
    slicer_value(f, |s| &s.columns)
}

pub fn slicer_button_height(f: &Facts) -> ControlState {
    slicer_value(f, |s| &s.button.0)
}

pub fn slicer_button_width(f: &Facts) -> ControlState {
    slicer_value(f, |s| &s.button.1)
}

pub fn slicer_height(f: &Facts) -> ControlState {
    slicer_value(f, |s| &s.size.0)
}

pub fn slicer_width(f: &Facts) -> ControlState {
    slicer_value(f, |s| &s.size.1)
}

/// A command on the selected timeline.
pub fn timeline(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && f.timeline.is_some())
}

fn timeline_value(f: &Facts, value: fn(&TimelineFacts) -> &SharedString) -> ControlState {
    timeline(f).value(f.timeline.as_ref().map(value).cloned().unwrap_or_default())
}

pub fn timeline_caption(f: &Facts) -> ControlState {
    timeline_value(f, |t| &t.caption)
}

pub fn timeline_height(f: &Facts) -> ControlState {
    timeline_value(f, |t| &t.size.0)
}

pub fn timeline_width(f: &Facts) -> ControlState {
    timeline_value(f, |t| &t.size.1)
}

fn timeline_part(f: &Facts, part: fn(&TimelineFacts) -> bool) -> ControlState {
    timeline(f).toggled(f.timeline.as_ref().is_some_and(part))
}

pub fn timeline_header(f: &Facts) -> ControlState {
    timeline_part(f, |t| t.header)
}

pub fn timeline_label(f: &Facts) -> ControlState {
    timeline_part(f, |t| t.label)
}

pub fn timeline_scrollbar(f: &Facts) -> ControlState {
    timeline_part(f, |t| t.scrollbar)
}

pub fn timeline_level(f: &Facts) -> ControlState {
    timeline_part(f, |t| t.level)
}

/// Report Connections, which a table's slicer has none of.
pub fn slicer_connections(f: &Facts) -> ControlState {
    let of_pivot = f.slicer.as_ref().is_some_and(|s| s.of_pivot);
    ControlState::enabled(f.idle() && of_pivot)
}

/// A command on the table of the active cell.
pub fn table(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && f.table.is_some())
}

pub fn table_name(f: &Facts) -> ControlState {
    let name = f.table.as_ref().map(|t| t.name.clone());
    table(f).value(name.unwrap_or_default())
}

fn table_option(f: &Facts, on: fn(&TableFacts) -> bool) -> ControlState {
    table(f).toggled(f.table.as_ref().is_some_and(on))
}

pub fn header_row(f: &Facts) -> ControlState {
    table_option(f, |t| t.header_row)
}

pub fn total_row(f: &Facts) -> ControlState {
    table_option(f, |t| t.total_row)
}

pub fn banded_rows(f: &Facts) -> ControlState {
    table_option(f, |t| t.banded_rows)
}

pub fn banded_columns(f: &Facts) -> ControlState {
    table_option(f, |t| t.banded_columns)
}

pub fn first_column(f: &Facts) -> ControlState {
    table_option(f, |t| t.first_column)
}

pub fn last_column(f: &Facts) -> ControlState {
    table_option(f, |t| t.last_column)
}

pub fn filter_buttons(f: &Facts) -> ControlState {
    table_option(f, |t| t.filter_buttons)
}

/// A command on the PivotTable of the active cell.
pub fn pivot(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && f.has(Context::PivotTable))
}

/// Filter Connections: on while the PivotTable, or the PivotChart's, has
/// a slicer or a timeline to connect to, as in Excel.
pub fn pivot_filters(f: &Facts) -> ControlState {
    ControlState::enabled((pivot(f).enabled || pivot_chart(f).enabled) && f.pivot_filters)
}

pub fn pivot_row_headers(f: &Facts) -> ControlState {
    pivot(f).toggled(f.pivot_style[0])
}

pub fn pivot_column_headers(f: &Facts) -> ControlState {
    pivot(f).toggled(f.pivot_style[1])
}

pub fn pivot_banded_rows(f: &Facts) -> ControlState {
    pivot(f).toggled(f.pivot_style[2])
}

pub fn pivot_banded_columns(f: &Facts) -> ControlState {
    pivot(f).toggled(f.pivot_style[3])
}

pub fn pivot_name(f: &Facts) -> ControlState {
    pivot(f).value(f.pivot_name.clone())
}

pub fn pivot_field_name(f: &Facts) -> ControlState {
    pivot(f).value(f.pivot_field_name.clone())
}

/// Show Details, on a value of a PivotTable.
pub fn pivot_details(f: &Facts) -> ControlState {
    ControlState::enabled(pivot(f).enabled && f.pivot_value)
}

/// Expand Field and Collapse Field.
pub fn pivot_expand(f: &Facts) -> ControlState {
    ControlState::enabled(pivot(f).enabled && f.pivot_collapses)
}

pub fn pivot_buttons(f: &Facts) -> ControlState {
    pivot(f).toggled(f.pivot_buttons)
}

pub fn pivot_headers(f: &Facts) -> ControlState {
    pivot(f).toggled(f.pivot_headers)
}

pub fn field_list(f: &Facts) -> ControlState {
    pivot(f).toggled(f.field_list_open)
}

/// A command on the PivotTable of the selected PivotChart.
pub fn pivot_chart(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && f.has(Context::PivotChart))
}

pub fn pivot_chart_name(f: &Facts) -> ControlState {
    let name = f.chart.as_ref().map(|c| c.name.clone());
    pivot_chart(f).value(name.unwrap_or_default())
}

pub fn pivot_chart_levels(f: &Facts) -> ControlState {
    ControlState::enabled(pivot_chart(f).enabled && f.chart_levels)
}

pub fn pivot_chart_field_list(f: &Facts) -> ControlState {
    pivot_chart(f).toggled(f.field_list_open)
}

/// Review > Show Comments: on while the Comments pane is open.
pub fn show_comments(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle()).toggled(f.comments_open)
}

/// Formulas > Watch Window: on while the Watch Window is open.
pub fn watch_window(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle()).toggled(f.watch_open)
}

/// Review > Check Accessibility: on while the assistant is open.
pub fn check_accessibility(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle()).toggled(f.accessibility_open)
}

/// Review > Check Performance: on while its pane is open.
pub fn check_performance(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle()).toggled(f.performance_open)
}

/// Data > Workbook Links: on while its pane is open, and for a workbook
/// that has links alone.
pub fn workbook_links(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && f.has_book_links).toggled(f.links_open)
}

/// Home > Clipboard's launcher: on while the pane is open. It pastes
/// into an entry too, so an open one does not disable it.
pub fn office_clipboard(f: &Facts) -> ControlState {
    always(f).toggled(f.clipboard_open)
}

/// Alt Text of a picture or chart: on while its pane is open.
pub fn alt_text(f: &Facts) -> ControlState {
    drawing(f).toggled(f.alt_text_open)
}

/// View > Navigation: on while the Navigation pane is open.
pub fn navigation(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle()).toggled(f.navigation_open)
}

/// A command on the selected chart.
pub fn chart(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && f.has(Context::Chart))
}

/// A command on the selected diagram.
pub fn diagram(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && f.has(Context::Diagram))
}

/// Add Shape: to the whole diagram, or beside the shape selected where
/// there is room for one.
pub fn diagram_adds(f: &Facts) -> ControlState {
    let adds = |d: &DiagramFacts| !d.on_shape || d.edits.contains(&NodeEdit::AddAfter);
    ControlState::enabled(diagram(f).enabled && f.diagram.as_ref().is_some_and(adds))
}

/// Add Bullet: in a shape of a layout that writes the lower levels in the
/// shapes of the first.
pub fn diagram_bullet(f: &Facts) -> ControlState {
    let takes = |d: &DiagramFacts| d.on_shape && !d.is_hierarchy;
    ControlState::enabled(diagram(f).enabled && f.diagram.as_ref().is_some_and(takes))
}

/// What is done to the shape of the diagram that is selected.
pub fn diagram_edit(f: &Facts, edit: NodeEdit) -> ControlState {
    let can = |d: &DiagramFacts| d.edits.contains(&edit);
    ControlState::enabled(diagram(f).enabled && f.diagram.as_ref().is_some_and(can))
}

pub fn diagram_right_to_left(f: &Facts) -> ControlState {
    let is_back = f.diagram.as_ref().is_some_and(|d| d.design.right_to_left);
    diagram(f).toggled(is_back)
}

/// The Chart Elements box: the part of the chart that is selected.
pub fn chart_part(f: &Facts) -> ControlState {
    let name = f.chart.as_ref().map(|c| c.part_name.clone());
    chart(f).value(name.unwrap_or_default())
}

/// Shape Fill, Shape Outline and Reset to Match Style on a chart: for a
/// part that takes them.
pub fn chart_fill(f: &Facts) -> ControlState {
    ControlState::enabled(chart(f).enabled && f.chart.as_ref().is_some_and(|c| c.fills))
}

pub fn chart_line(f: &Facts) -> ControlState {
    ControlState::enabled(chart(f).enabled && f.chart.as_ref().is_some_and(|c| c.outlines))
}

pub fn chart_reset(f: &Facts) -> ControlState {
    ControlState::enabled(chart(f).enabled && f.chart.as_ref().is_some_and(|c| c.resets))
}

/// Quick Layout, for the kinds that have layouts.
pub fn chart_with_layouts(f: &Facts) -> ControlState {
    let laid_out = f.chart.as_ref().is_none_or(|c| !c.layouts.is_empty());
    ControlState::enabled(chart(f).enabled && laid_out)
}

/// Chart Styles, for the kinds that have a gallery.
pub fn chart_with_styles(f: &Facts) -> ControlState {
    let styled = f.chart.as_ref().is_none_or(|c| c.styled);
    ControlState::enabled(chart(f).enabled && styled)
}

/// Switch Row/Column, which Excel greys for the kinds it brought in 2016.
pub fn chart_of_before_2016(f: &Facts) -> ControlState {
    let newer = f.chart.as_ref().is_some_and(|c| c.newer);
    ControlState::enabled(chart(f).enabled && !newer)
}

/// A command on the sparkline group of the selection.
pub fn sparkline(f: &Facts) -> ControlState {
    ControlState::enabled(f.idle() && f.sparkline.is_some())
}

fn sparkline_is(f: &Facts, on: fn(&SparklineFacts) -> bool) -> ControlState {
    sparkline(f).toggled(f.sparkline.as_ref().is_some_and(on))
}

pub fn sparkline_line(f: &Facts) -> ControlState {
    sparkline_is(f, |s| s.kind == SparklineKind::Line)
}

pub fn sparkline_column(f: &Facts) -> ControlState {
    sparkline_is(f, |s| s.kind == SparklineKind::Column)
}

pub fn sparkline_win_loss(f: &Facts) -> ControlState {
    sparkline_is(f, |s| s.kind == SparklineKind::WinLoss)
}

pub fn high_point(f: &Facts) -> ControlState {
    sparkline_is(f, |s| s.high)
}

pub fn low_point(f: &Facts) -> ControlState {
    sparkline_is(f, |s| s.low)
}

pub fn negative_points(f: &Facts) -> ControlState {
    sparkline_is(f, |s| s.negative)
}

pub fn first_point(f: &Facts) -> ControlState {
    sparkline_is(f, |s| s.first)
}

pub fn last_point(f: &Facts) -> ControlState {
    sparkline_is(f, |s| s.last)
}

pub fn markers(f: &Facts) -> ControlState {
    sparkline_is(f, |s| s.markers)
}

#[cfg(test)]
mod tests {
    use zcel_core::chart::ChartType;
    use zcel_core::{Book, CellRange, CellRef, SheetProtection, StylePatch};

    use super::*;
    use crate::ribbon::content;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// A sheet with a heading row and two rows of data in B2:C4.
    fn state() -> GridState {
        let mut state = GridState::new(Book::new());
        for (cell, text) in [
            ("B2", "Month"),
            ("C2", "Amount"),
            ("B3", "Jan"),
            ("C3", "5"),
            ("B4", "Feb"),
            ("C4", "7"),
        ] {
            state.set_cell(at(cell), text).unwrap();
        }
        state
    }

    /// The state the control `id` shows with `facts`.
    fn shown(id: &str, facts: &Facts) -> ControlState {
        content::control(id)
            .unwrap_or_else(|| panic!("no control {id}"))
            .state_in(facts)
    }

    #[test]
    fn a_plain_cell_brings_no_contextual_tab() {
        let facts = Facts::read(&state());
        assert!(facts.contexts().is_empty());
        assert!(!facts.editing);
        assert_eq!(facts.font, "Calibri");
        assert_eq!(facts.number_format, "General");
        assert!(facts.gridlines);
    }

    #[test]
    fn a_cell_of_a_table_brings_table_design_with_the_tables_options() {
        let mut state = state();
        state
            .insert_table(CellRange::new(at("B2"), at("C4")), true)
            .unwrap();
        state.select(at("B3"), false);
        let facts = Facts::read(&state);
        assert_eq!(facts.contexts(), [Context::Table]);
        let table = facts.table.as_ref().unwrap();
        assert!(table.header_row && !table.total_row);
        assert_eq!(
            shown("table_design.table_style_options.header_row", &facts).toggled,
            Some(true)
        );
        assert_eq!(
            shown("table_design.properties.table_name", &facts).value,
            Some(table.name.clone())
        );

        state.select(at("E9"), false);
        let outside = Facts::read(&state);
        assert!(outside.contexts().is_empty());
        assert!(!shown("table_design.table_style_options.header_row", &outside).enabled);
    }

    #[test]
    fn a_cell_of_a_pivot_table_brings_its_two_tabs_context() {
        let mut state = state();
        state.select(at("B2"), false);
        state.insert_pivot_table().unwrap();
        let facts = Facts::read(&state);
        assert_eq!(facts.contexts(), [Context::PivotTable]);
        assert!(
            !facts.pivot_design.is_empty(),
            "the layout choices that hold are known, for the menus' ticks"
        );
        assert!(shown("pivot_analyze.data.refresh", &facts).enabled);
    }

    #[test]
    fn a_pivot_tables_value_cell_is_told_from_a_fields_label() {
        let mut state = state();
        state.select(at("B2"), false);
        state.insert_pivot_table().unwrap();
        // Somewhere in the table is a field's label, and somewhere a value.
        let (mut labels, mut values) = (0, 0);
        for row in 0..40 {
            for col in 0..12 {
                state.select(zcel_core::CellRef::new(row, col), false);
                if state.active_pivot().is_none() {
                    continue;
                }
                match Facts::read(&state).pivot_value {
                    true => values += 1,
                    false => labels += 1,
                }
            }
        }
        assert!(labels > 0 && values > 0, "{labels} labels, {values} values");
    }

    #[test]
    fn a_selected_chart_brings_chart_and_not_the_table_under_it() {
        let mut state = state();
        state
            .insert_table(CellRange::new(at("B2"), at("C4")), true)
            .unwrap();
        state.select(at("C3"), false);
        state.insert_chart(ChartType::Line).unwrap();
        assert!(state.selected_chart().is_some());
        let facts = Facts::read(&state);
        assert_eq!(facts.contexts(), [Context::Chart]);
        assert!(facts.drawing);
        assert!(shown("chart_design.type.change_chart_type", &facts).enabled);
        assert!(shown("chart_format.arrange.bring_forward", &facts).enabled);
        let older = [
            "chart_design.chart_layouts.quick_layout",
            "chart_design.data.switch_row_column",
        ];
        assert!(older.iter().all(|id| shown(id, &facts).enabled));
        // The kinds of 2016 have layouts alone.
        state
            .insert_chart(zcel_core::chart::ChartForm::Funnel)
            .unwrap();
        let facts = Facts::read(&state);
        assert_eq!(older.map(|id| shown(id, &facts).enabled), [true, false]);
        assert!(shown("chart_design.type.change_chart_type", &facts).enabled);

        state.select_drawing(None);
        assert_eq!(Facts::read(&state).contexts(), [Context::Table]);
    }

    #[test]
    fn a_cell_with_a_sparkline_brings_sparkline_with_its_kind_and_points() {
        let mut state = state();
        for (cell, text) in [("F2", "1"), ("G2", "3"), ("F3", "4"), ("G3", "2")] {
            state.set_cell(at(cell), text).unwrap();
        }
        state.select(at("F2"), false);
        state.select(at("G3"), true);
        state.insert_sparklines(SparklineKind::Column).unwrap();
        // One for each row, in the column to the right of the data.
        state.select(at("H2"), false);
        let facts = Facts::read(&state);
        assert_eq!(facts.contexts(), [Context::Sparkline]);
        assert_eq!(shown("sparkline.type.column", &facts).toggled, Some(true));
        assert_eq!(shown("sparkline.type.line", &facts).toggled, Some(false));
        assert_eq!(
            shown("sparkline.show.high_point", &facts).toggled,
            Some(false)
        );

        assert!(state.toggle_sparkline_point(SparklinePoint::High));
        let facts = Facts::read(&state);
        assert_eq!(
            shown("sparkline.show.high_point", &facts).toggled,
            Some(true)
        );
    }

    #[test]
    fn bold_text_toggles_bold_and_the_font_boxes_show_the_cells_font() {
        let mut state = state();
        state.select(at("B2"), false);
        let plain = Facts::read(&state);
        assert_eq!(shown("home.font.bold", &plain).toggled, Some(false));
        state.set_style(StylePatch {
            bold: Some(true),
            ..StylePatch::default()
        });
        let facts = Facts::read(&state);
        assert!(facts.bold);
        let bold = shown("home.font.bold", &facts);
        assert!(bold.enabled);
        assert_eq!(bold.toggled, Some(true));
        assert_eq!(shown("home.font.italic", &facts).toggled, Some(false));
        assert_eq!(
            shown("home.font.font_size", &facts).value,
            Some(facts.font_size.clone())
        );
    }

    #[test]
    fn a_protected_sheet_relabels_protect_sheet() {
        let mut state = state();
        let open = Facts::read(&state);
        assert_eq!(shown("review.protect.protect_sheet", &open).label, None);
        state.protect_sheet(SheetProtection::default(), "");
        let facts = Facts::read(&state);
        assert!(facts.sheet_protected);
        assert_eq!(
            shown("review.protect.protect_sheet", &facts).label,
            Some("Unprotect Sheet")
        );
    }

    /// Read from Excel 365's ribbon over UI Automation, on a workbook
    /// marked as final and on a sheet protected as its dialog proposes.
    #[test]
    fn a_final_workbook_and_a_protected_sheet_grey_what_excel_does() {
        let ids = [
            "view.workbook_views.page_break_preview",
            "view.workbook_views.page_layout",
            "view.show.gridlines",
            "view.show.headings",
            "page_layout.sheet_options.gridlines_view",
            "page_layout.sheet_options.headings_view",
            "formulas.formula_auditing.show_formulas",
        ];
        let on_both = [
            "view.workbook_views.normal",
            "view.window.freeze_panes",
            "view.zoom.zoom",
            "view.show.formula_bar",
        ];
        let mut state = state();
        state.set_final(true);
        let is_final = Facts::read(&state);
        state.set_final(false);
        state.protect_sheet(SheetProtection::default(), "");
        let protected = Facts::read(&state);
        for id in ids {
            assert!(!shown(id, &is_final).enabled, "{id}");
            assert!(shown(id, &protected).enabled, "{id}");
        }
        for id in on_both {
            assert!(shown(id, &is_final).enabled, "{id}");
            assert!(shown(id, &protected).enabled, "{id}");
        }
        for id in [
            "page_layout.themes.themes",
            "page_layout.themes.colors",
            "page_layout.themes.fonts",
            "formulas.defined_names.define_name",
            "formulas.defined_names.create_from_selection",
            "insert.tables.pivottable",
        ] {
            assert!(!shown(id, &protected).enabled, "{id}");
        }
        assert!(shown("formulas.defined_names.name_manager", &protected).enabled);
    }

    #[test]
    fn while_a_cell_is_edited_only_the_clipboard_and_the_fonts_stay() {
        let mut state = state();
        state.select(at("E5"), false);
        state.type_text("abc");
        let text = Facts::read(&state);
        assert!(text.editing && text.editing_text);
        assert!(shown("home.clipboard.cut", &text).enabled);
        assert!(shown("home.font.bold", &text).enabled);
        assert!(!shown("home.alignment.wrap_text", &text).enabled);
        assert!(!shown("insert.tables.table", &text).enabled);

        state.cancel();
        state.type_text("=1+");
        let formula = Facts::read(&state);
        assert!(formula.editing && !formula.editing_text);
        assert!(!shown("home.font.bold", &formula).enabled);
        assert!(shown("home.clipboard.paste", &formula).enabled);
    }

    #[test]
    fn a_command_zcel_lacks_is_never_enabled() {
        let facts = Facts::read(&state());
        for tab in content::TABS {
            for control in tab.groups.iter().flat_map(|g| g.controls) {
                let has_menu = matches!(control.kind, crate::ribbon::model::Kind::Split { .. });
                if matches!(control.run, crate::ribbon::model::Run::Missing) && !has_menu {
                    assert!(!control.state_in(&facts).enabled, "{}", control.id);
                }
            }
        }
    }

    #[test]
    fn the_format_painter_shows_pressed_while_it_holds_formats() {
        let mut state = state();
        let id = "home.clipboard.format_painter";
        assert_eq!(shown(id, &Facts::read(&state)).toggled, Some(false));
        state.toggle_format_painter(false);
        let held = shown(id, &Facts::read(&state));
        assert!(held.enabled && held.toggled == Some(true));
    }

    #[test]
    fn a_dialog_over_the_window_disables_everything() {
        let mut facts = Facts::read(&state());
        facts.modal = true;
        for tab in content::TABS {
            for group in tab.groups {
                for control in group.controls {
                    assert!(!control.state_in(&facts).enabled, "{}", control.id);
                }
            }
        }
    }
}
