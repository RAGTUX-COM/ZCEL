//! Grid interaction state: selection, editing modes and the scroll viewport.
//!
//! Deliberately free of GPUI so the keyboard and mouse behaviour can be unit
//! tested. The view in `workbook.rs` only translates events into calls here.

#[cfg(test)]
mod apostrophes;
mod areas;
mod autosum;
mod book_links;
mod book_settings;
mod chart_design;
mod chart_parts;
mod chart_sheets;
pub use book_settings::BookSettings;
pub use chart_design::ChartPlace;
mod autocorrect;
mod by_cell;
mod fill;
mod helpers;
mod insert_dragged;
pub use by_cell::CellTrait;
pub use fill::FillHow;
pub use helpers::{Choice, Done, FillChoice, InsertLook, PasteChoice, fills_down};
pub use insert_dragged::DropAs;
mod final_mark;
pub use final_mark::SIGNED;
mod format_painter;
mod functions;
mod group;
mod justify;
mod keys;
mod rule_manager;
mod scenarios;
mod series;
mod solver;
pub use format_painter::Painter;
pub use functions::CallPlace;
pub use group::FillAcross;
pub(crate) use notes::comment_author;
pub use scenarios::cells_reference;
pub use series::SeriesRequest;
pub use solver::solver_reference;

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use zcel_core::formula::{FormulaLocale, Mended};
use zcel_core::{
    Axis, Book, CalcSettings, CellInput, CellRange, CellRef, CellStyle, CellValue, ColWidth,
    Direction, KeptFormula, LineEdit, LinesError, LinesUndo, MAX_COLS, MAX_ROWS, NumberFormat,
    RemovedSheet, RichText, Rotation, RowHeight, SheetError, SheetId, StyleEdit, StylePatch,
    TextBuffer,
};

mod find;

pub use cell_styles::NORMAL;
pub use diagrams::{LEVEL, typed_lines};
pub use find::Replaced;

mod advanced_filter;
mod apply_names;
mod consolidate;
mod custom_views;
mod data;
mod data_tables;
mod data_tools;
pub mod direction;
pub use direction::mirrored;
#[cfg(test)]
mod formula_formats;
mod outline;
pub use outline::{BarRect, BarShape, OutlineBar};

use data::DataStep;
pub use data::FilterKind;
pub use sort_warning::SortScope;

mod panes;
mod scroll;
pub use page_layout::{
    HeaderElement, HeaderOption, HeaderPlace, MarginGrip, Paper, PaperMargins, Ruler, slot_of,
};
pub use scroll::ScrollBar;
mod view;

pub use panes::FreezeError;

mod styling;

mod conditional;

mod create_names;
#[cfg(test)]
mod cut_over;
mod name_manager;
mod names;
mod navigation;
#[cfg(test)]
mod sort_keys;
mod sort_warning;

pub use create_names::NamesMade;
pub use name_manager::{ListedName, NameFilter};
pub use names::NameInfo;
use names::NameStep;
pub use navigation::{NavRow, SheetLists};
pub use range_pick::{BoxStyle, Home, Picked, RangePick, Reach, Writing};
pub use renames::Renamed;
pub use repeat::Again;
pub use rule_manager::RuleDraft;

mod edit_ranges;
mod excess;
mod hidden;
mod inspect;
mod links;
pub use edit_ranges::{EditRange, NewPassword, PROTECTED as EDIT_RANGES_PROTECTED, RangeAccess};
mod signature_lines;
mod sizes;
pub use sizes::{format_size, parse_size};
mod merges;
mod move_copy;
use move_copy::MoveSide;
pub use move_copy::{ENTRY_OPEN, Moved};
mod validation;
pub use links::Followed;
use links::LinkStep;
mod copy_drawings;
mod diagram_nodes;
mod diagrams;
mod drawings;
mod linked_pictures;
pub mod metrics;
mod notes;
mod past_filter;
mod pivot_charts;
mod pivot_drill;
pub mod pivot_fields;
mod pivot_pages;
mod pivot_recommend;
mod pivot_sort;
mod pivots;
mod properties;
mod protection;
mod range_pick;
mod renames;
mod repeat;
mod rich;
mod shift;
mod slicers;
mod snapping;
mod sparklines;
mod table_styles;
mod tables;
mod theme;
mod timelines;
pub use copy_drawings::CopiedDrawing;
use drawings::DrawingStep;
pub use drawings::{CHART_SIZE, Handle, Rect};
pub use metrics::FontMetrics;
use notes::NoteStep;
pub(crate) use notes::{account_name, set_user_name};
pub use notes::{complete_mention, mention_query};
pub use pivot_recommend::PivotPreview;
use pivots::PivotStep;
pub use pivots::{
    FilterChoice, PivotChoices, PivotDesign, PivotStyleOption, ValueSettings, value_field_name,
};
pub use print::too_much;
pub use shapes::{AlignWay, LetterStyle, SHAPE_SIDE};
pub use slicers::{
    FilterConnection, SlicerConnection, SlicerKeys, SlicerMeasure, SlicerSettings, SlicerSpot,
    SlicerView,
};
pub use snapping::Snaps;
pub use sparklines::SparklinePoint;
use sparklines::SparklineStep;
pub use tables::TableOption;
pub use theme::ThemeChoice;
pub use timelines::{TimelineFocus, TimelinePart, TimelineStep, TimelineView};
mod cell_styles;
mod checkboxes;
mod clipboard;
mod copied;
mod form_controls;
mod formula_aids;
mod preview;
mod print;
mod quick_analysis;
pub use quick_analysis::QuickChoice;
mod shared;
pub use shared::DocStamp;
mod split;
pub use spelling::{SpellCheck, Step as SpellingStep};
pub use split::{SPLIT_BAR, Split};
mod break_preview;
mod entry_width;
mod error_checks;
mod flash_fill;
mod forecast_sheet;
pub mod format_object;
pub mod page_layout;
pub mod pictures;
mod shapes;
mod shortcuts;
mod spelling;
mod stats;
mod toolpak;
mod tracing;
mod watches;
mod what_if;
mod zoom;
pub use clipboard::{Clip, Copied, Operation, PasteItem, PasteSpecial, PasteWhat};
pub use formula_aids::Completion;

pub use break_preview::{BreakGrip, BreakSegment, PageLabel};

pub use areas::{MULTIPLE_SELECTIONS, OVERLAPPING_SELECTIONS};
pub use error_checks::ErrorFix;
pub use forecast_sheet::ForecastRanges;
pub use justify::JUSTIFY_BELOW;
pub use merges::MergeKind;
pub use toolpak::{ToolEnd, ToolJob, ToolMade, ToolOutput};
pub use tracing::{TraceArrow, TraceDirection, TraceEnd};
pub use validation::AlertChoice;
use validation::{Resume, ValidationStep};
pub use watches::Watch;
pub use what_if::GoalSeekRefusal;

use styling::FormatLayers;
pub use styling::{DEFAULT_FONT_POINTS, Edges, FontToggle, Line, Zone};

/// What a cell spends besides its text, in pixels: two of padding on each
/// side plus the gridline, as in Excel.
pub const CELL_CHROME: f32 = 5.;
/// Columns cannot be narrower than this at 100% and above; below, the
/// limit shrinks with the sheet (see [`GridState::min_col_width`]).
pub const MIN_COL_WIDTH: f32 = 8.;
/// Height of a row nobody has resized, in pixels, in a book whose default
/// font is Calibri 11 or a font with its metrics: Excel's 20, which is
/// `DEFAULT_ROW_POINTS`. A row follows the default font's line height
/// (see [`metrics::row_px`]).
pub const DEFAULT_ROW_H: f32 = 20.;
/// Rows cannot be shorter than this.
pub const MIN_ROW_H: f32 = 2.;
/// The zoom range, as a factor.
pub const MIN_ZOOM: f32 = 0.1;
pub const MAX_ZOOM: f32 = 4.;
/// A width no line of text reaches, for measuring text that does not wrap.
pub const UNWRAPPED_WIDTH: f32 = 1e6;

/// Pastes that would write more cells than this paste once instead of tiling.
const MAX_TILED_EDITS: u64 = 1_000_000;

const PART_OF_ARRAY: &str = "You can't change part of an array";

/// One undoable step.
#[derive(Debug, Clone)]
struct Change {
    /// Inputs that reverse the step, formulas kept from a file included.
    edits: Vec<(SheetId, CellRef, CellInput)>,
    /// Number format and style layers to restore on the step's sheet, for
    /// format changes.
    formats: Option<FormatStep>,
    /// The formats and sizes are those rows, columns or cells inserted
    /// come with, which goes by the protection of inserting them.
    of_insertion: bool,
    /// Rows or columns inserted or deleted, to reverse.
    lines: Option<LinesStep>,
    /// A sort or filter change, to reverse.
    data: Option<DataStep>,
    /// Defined names, to put back (in the order they were changed).
    names: Vec<NameStep>,
    /// A name or a table renamed, with what uses it, to take back.
    renamed: Option<Box<renames::RenameStep>>,
    /// Validation rules, to put back.
    validation: Option<ValidationStep>,
    /// Sheets' conditional formats a cut rewrote, to put back.
    rules: Vec<(SheetId, Vec<zcel_core::ConditionalRule>)>,
    /// Hyperlinks, to put back.
    links: Option<LinkStep>,
    /// Notes, to put back.
    notes: Option<NoteStep>,
    /// Drawings, to put back.
    drawings: Option<DrawingStep>,
    /// Sparklines, to put back.
    sparklines: Option<SparklineStep>,
    /// Pivot tables, to put back.
    pivots: Option<PivotStep>,
    /// Data tables, to put back.
    data_tables: Option<data_tables::DataTablesStep>,
    /// What a data tool did (Subtotal), to reverse.
    batch: Option<zcel_core::BatchUndo>,
    /// A data table made, with what its results wrote over, to reverse.
    table_made: Option<zcel_core::DataTableEdit>,
    /// The errors a sheet ignored, to put back.
    ignored: Option<(SheetId, Vec<zcel_core::IgnoredError>)>,
    /// The cells sheets watched, to put back.
    watches: Vec<(SheetId, Vec<CellRef>)>,
    /// Row and column groups, to put back.
    outline: Option<outline::OutlineStep>,
    /// A row or column size, lines hidden or shown, or frozen panes, to
    /// put back.
    size: Option<SizeStep>,
    /// A sheet added, taken out or renamed, to reverse.
    sheet: Option<SheetStep>,
    /// The steps a command took for each of several areas selected, in
    /// the order taken, when the step is made of them: it then holds
    /// nothing else.
    parts: Vec<Change>,
    /// The custom views, or what showing one changed, to put back.
    custom_views: Option<custom_views::ViewsStep>,
    /// The document properties, to put back.
    properties: Option<Box<zcel_core::DocProperties>>,
    /// The links to other workbooks, to put back.
    book_links: Option<std::sync::Arc<zcel_core::Links>>,
    /// The workbook's settings, to put back.
    settings: Option<book_settings::SettingsStep>,
    /// The numbers new formats rounded, to put back.
    rounded: Option<book_settings::RoundedStep>,
    /// The sheet and selection before the step, restored by undo and redo.
    view: View,
}

impl Change {
    /// A step that changes nothing yet, made on the sheet and selection
    /// in `view`.
    fn at(view: View) -> Self {
        Self {
            edits: Vec::new(),
            formats: None,
            of_insertion: false,
            lines: None,
            data: None,
            names: Vec::new(),
            renamed: None,
            validation: None,
            rules: Vec::new(),
            links: None,
            notes: None,
            drawings: None,
            sparklines: None,
            pivots: None,
            data_tables: None,
            batch: None,
            table_made: None,
            ignored: None,
            watches: Vec::new(),
            outline: None,
            size: None,
            sheet: None,
            parts: Vec::new(),
            custom_views: None,
            properties: None,
            book_links: None,
            settings: None,
            rounded: None,
            view,
        }
    }

    /// Whether the step, or a part of it, is something `touches` holds
    /// of.
    fn any(&self, touches: &impl Fn(&Self) -> bool) -> bool {
        touches(self) || self.parts.iter().any(|part| part.any(touches))
    }
}

/// Reversing a change to a sheet's formatting: either all of its layers
/// as they were, or just what one style edit did (the common case, which
/// keeps undo from copying every layer per step).
#[derive(Debug, Clone)]
enum FormatStep {
    Layers(FormatLayers),
    Style(StyleStep),
    /// The number formats of any sheets, to put back.
    Numbers(Vec<zcel_core::SheetFormats>),
    /// The book's named styles, and the sheets a change of them touched.
    Names(zcel_core::StylesSnapshot),
    /// How a sheet's cells and rows looked before formatting nothing needs
    /// was taken off.
    Looks(Box<zcel_core::SheetLooks>),
    /// The book's theme, and everything a change of it restyled.
    Theme(Box<zcel_core::ThemeSnapshot>),
    /// The book's own table styles, and the styles its tables were in.
    TableStyles(Box<zcel_core::TableStylesSnapshot>),
    /// The steps of a command made of several, the first to be reversed
    /// first.
    Several(Vec<FormatStep>),
}

impl FormatStep {
    /// The step that reverses `self` and, before it, the `later` one.
    fn then(self, later: Self) -> Self {
        match self {
            // All the layers as they were: what came after goes with them,
            // but for another sheet's.
            Self::Layers(_) if !later.beyond_the_sheet() => self,
            Self::Several(mut steps) => {
                steps.insert(0, later);
                Self::Several(steps)
            }
            first => Self::Several(vec![later, first]),
        }
    }

    fn beyond_the_sheet(&self) -> bool {
        match self {
            Self::Numbers(_)
            | Self::Names(_)
            | Self::Looks(_)
            | Self::Theme(_)
            | Self::TableStyles(_) => true,
            Self::Several(steps) => steps.iter().any(Self::beyond_the_sheet),
            _ => false,
        }
    }

    /// The layers the step puts back, if it puts any.
    fn layers(&self) -> Option<&FormatLayers> {
        match self {
            Self::Layers(layers) => Some(layers),
            Self::Several(steps) => steps.iter().rev().find_map(Self::layers),
            _ => None,
        }
    }

    /// Reverses the step on `sheet`; returns the step that does it again.
    fn restore(self, book: &mut Book, sheet: SheetId) -> Self {
        match self {
            Self::Layers(layers) => Self::Layers(layers.restore(book, sheet)),
            Self::Style(StyleStep::Undo(edit)) => {
                let (ranges, patch) = (edit.ranges().to_vec(), edit.patch());
                book.undo_style(edit);
                Self::Style(StyleStep::Redo(ranges, patch))
            }
            Self::Style(StyleStep::Redo(ranges, patch)) => {
                Self::Style(StyleStep::Undo(book.set_style_on(sheet, &ranges, patch)))
            }
            Self::Numbers(formats) => Self::Numbers(book.swap_sheet_formats(formats)),
            Self::Names(was) => Self::Names(book.swap_named_styles(was)),
            Self::Looks(was) => Self::Looks(Box::new(book.swap_looks(*was))),
            Self::Theme(was) => Self::Theme(Box::new(book.swap_theme(*was))),
            Self::TableStyles(was) => Self::TableStyles(Box::new(book.swap_table_styles(*was))),
            Self::Several(steps) => {
                let restored = steps.into_iter().map(|s| s.restore(book, sheet));
                let mut back: Vec<Self> = restored.collect();
                back.reverse();
                Self::Several(back)
            }
        }
    }
}

#[derive(Debug, Clone)]
enum StyleStep {
    /// Reverse this edit.
    Undo(StyleEdit),
    /// Apply this patch to these ranges again.
    Redo(Vec<CellRange>, StylePatch),
}

/// Reversing a change to the book's sheets.
#[derive(Debug, Clone)]
enum SheetStep {
    /// A sheet was added: take it out (keeping it, to put back).
    Added(SheetId),
    /// A sheet was taken out by undo: put it back.
    Removed(Box<RemovedSheet>),
    /// A sheet was renamed from this name: name it so again.
    Renamed(SheetId, String),
    /// A sheet was moved from this position in tab order: put it back.
    Moved(SheetId, usize),
    /// The sheets were in this order: put them so again.
    Ordered(Vec<SheetId>),
    /// Sheets were copied, or came from another workbook or went to it: for
    /// those moved, which of the two.
    Copied(Box<zcel_core::SheetsUndo>, Option<MoveSide>),
    /// A sheet was hidden or shown: give it this visibility again.
    Visibility(SheetId, zcel_core::SheetVisibility),
    /// A sheet's tab had this colour: colour it so again.
    TabColor(SheetId, Option<zcel_core::Color>),
    /// The picture behind a sheet's cells, to put back.
    Background(SheetId, Option<std::sync::Arc<zcel_core::Picture>>),
}

/// How many steps undo keeps, as other spreadsheets do.
const MAX_UNDO: usize = 100;

/// Reversing a change to one row's height or one column's width (the
/// setting it had before, in the book's units), or to which lines are
/// hidden (each line and whether it was hidden before).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SizeStep {
    Row(u32, Option<RowHeight>),
    Col(u32, Option<ColWidth>),
    /// Several columns' widths at once (pasted column widths).
    Cols(Vec<(u32, Option<ColWidth>)>),
    /// Several rows' heights at once, and the sheet's own default row
    /// height when it was set too (all its rows were sized).
    Rows(Vec<(u32, Option<RowHeight>)>, Option<Option<f32>>),
    /// Several steps taken as one (lines sized and shown again), put back
    /// last first.
    Steps(Vec<SizeStep>),
    Hidden(Axis, Vec<(u32, bool)>),
    Frozen(panes::FrozenStep),
    /// The width the sheet's columns without one of their own had.
    DefaultWidth(zcel_core::DefaultColWidth),
}

impl SizeStep {
    /// The axes whose lines the step sizes, hides or shows (none for
    /// frozen panes), for protection to judge.
    fn axes(&self) -> Vec<Axis> {
        match self {
            Self::Row(..) | Self::Rows(..) | Self::Hidden(Axis::Rows, _) => vec![Axis::Rows],
            Self::Col(..) | Self::Cols(_) | Self::Hidden(Axis::Cols, _) | Self::DefaultWidth(_) => {
                vec![Axis::Cols]
            }
            Self::Steps(steps) => steps.iter().flat_map(Self::axes).collect(),
            Self::Frozen(_) => Vec::new(),
        }
    }
}

/// The rows zcel fitted to their wrapped text on a sheet, and the state
/// of the sheet they fit.
#[derive(Debug, Clone, Default)]
struct Fitted {
    /// The revision, resize count and digit width the heights were
    /// computed for.
    key: (u64, u64, u32, u32, u32),
    rows: Vec<u32>,
    /// What each cell's text measured, to measure only what changed.
    measured: HashMap<CellRef, Measured>,
    /// The rows with turned text, whoever set their height.
    turned: HashSet<u32>,
}

/// A cell of turned text, to be measured if its row is fitted.
struct Tall {
    at: CellRef,
    /// What it shows.
    text: String,
    style: CellStyle,
    /// What decides its height, itself not yet known.
    now: Measured,
}

/// What a row's cells need: pixels at the zoom, and the points of the
/// tallest when they are known.
#[derive(Debug, Clone, Copy, Default)]
struct Need {
    pixels: f32,
    points: Option<f32>,
}

impl Need {
    fn pixels(&mut self, pixels: f32) {
        if pixels > self.pixels {
            *self = Self {
                pixels,
                points: None,
            };
        }
    }

    fn points(&mut self, points: f32, pixels: f32) {
        if pixels > self.pixels || self.points.is_some_and(|p| points > p) {
            *self = Self {
                pixels,
                points: Some(points),
            };
        }
    }
}

/// Whether a cell of turned text takes the height of its turned lines.
/// Text wrapped at a slant takes that of the same text level, as in
/// Excel.
pub(crate) fn fits_turned(value: &CellValue, style: &CellStyle) -> bool {
    match style.turn() {
        Rotation::None => false,
        Rotation::Stacked | Rotation::Degrees(90 | -90) => true,
        Rotation::Degrees(_) => !(style.wraps() && matches!(value, CellValue::Text(_))),
    }
}

/// The input an entry makes, its text as [`GridState::entered_input`] gives
/// it: only an apostrophe that was typed marks the cell.
pub(super) fn entered(text: String, quoted: bool) -> CellInput {
    match quoted {
        true => CellInput::Typed(text),
        false => CellInput::made(text),
    }
}

/// The heights rows were fitted to, and what they held then. A row's is
/// measured once: by the program that made the file, or by zcel when
/// something in the row changes. It is not measured again for being shown,
/// at whatever zoom.
#[derive(Debug, Clone, Default)]
struct Settled {
    /// The sheet has been shown: until then its rows have the heights of
    /// its file.
    shown: bool,
    /// The heights rows holding this have been fitted to.
    heights: HashMap<u64, Vec<Option<RowHeight>>>,
    /// The height a row had when it last held this.
    rows: HashMap<(u32, u64), Option<RowHeight>>,
    /// Rows to be measured all the same: the user asked to fit them.
    asked: HashSet<u32>,
}

impl Settled {
    fn settle(&mut self, row: u32, holds: u64, height: Option<RowHeight>) {
        let heights = self.heights.entry(holds).or_default();
        if !heights.contains(&height) {
            heights.push(height);
        }
        self.rows.insert((row, holds), height);
    }

    /// The height row `row`, now `height` tall, has for what it holds.
    fn height(&self, row: u32, holds: u64, height: Option<RowHeight>) -> Option<Option<RowHeight>> {
        let known = self.heights.get(&holds)?;
        if known.contains(&height) {
            return Some(height);
        }
        self.rows
            .get(&(row, holds))
            .or_else(|| known.last())
            .copied()
    }
}

/// A measured height of a cell's text and what it was measured for.
#[derive(Debug, Clone, Copy)]
struct Measured {
    text: u64,
    style: CellStyle,
    width: u32,
    height: f32,
}

impl Measured {
    fn of(text: &str, style: &CellStyle, width: f32) -> Self {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut hasher);
        Self {
            text: hasher.finish(),
            style: *style,
            width: width.to_bits(),
            height: 0.,
        }
    }

    fn same(&self, other: &Self) -> bool {
        self.text == other.text && self.width == other.width && self.style == other.style
    }
}

/// Reversing an insertion or deletion of rows or columns.
#[derive(Debug, Clone)]
enum LinesStep {
    /// Put the book back as it was before the edit.
    Undo(Box<LinesUndo>),
    /// Make the edits again.
    Redo(SheetId, Vec<LineEdit>),
}

/// Where the user is on a sheet: selection and scroll position.
#[derive(Debug, Clone, PartialEq, Eq)]
struct View {
    sheet: SheetId,
    active: CellRef,
    anchor: CellRef,
    extent: CellRef,
    /// The areas selected besides the one `anchor` and `extent` give,
    /// with where that one stands among them, when several are.
    areas: Option<Rc<(Vec<CellRange>, usize)>>,
    /// The scroll position, of the bottom-right pane when split.
    origin: CellRef,
    split: Option<Split>,
    /// The pane last worked in, when split.
    pane: zcel_core::PaneId,
    /// The drawings selected, which only undo and redo go back to.
    drawings: Vec<zcel_core::DrawingId>,
}

/// How an in-progress edit was started, which decides what arrow keys do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKind {
    /// Started by typing over a cell: arrow keys commit and move.
    Enter,
    /// Started with F2, a double-click or the formula bar: arrow keys move the caret.
    Edit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Editor {
    pub buffer: TextBuffer,
    pub kind: EditKind,
    /// A reference being chosen with the arrow keys or mouse ("Point" mode).
    pub point: Option<Point>,
    /// The sheet and cell being edited, which the view may leave while a
    /// formula points at another sheet.
    home: (SheetId, CellRef),
}

impl Editor {
    fn with_buffer(buffer: TextBuffer, kind: EditKind, home: (SheetId, CellRef)) -> Self {
        Self {
            buffer,
            kind,
            point: None,
            home,
        }
    }

    /// Whether the entry is a formula, which may point at other sheets.
    fn is_formula(&self) -> bool {
        self.buffer.text().starts_with('=')
    }

    /// Whether the entry may turn out to be a formula: begun with `=`, or
    /// with a sign or `@`, which Excel gives the `=` when it is entered.
    fn may_be_formula(&self) -> bool {
        self.buffer.text().starts_with(['=', '+', '-', '@'])
    }

    /// Whether a reference may be inserted at the caret: inside a formula,
    /// right after an operator, `(` or a list separator (`,` or `;`).
    fn wants_reference(&self) -> bool {
        let (before, _) = self.buffer.split_at_cursor();
        let before = before.trim_end();
        self.may_be_formula()
            && (before == "@"
                || before.ends_with(['=', '(', ',', ';', '+', '-', '*', '/', '^', '&', '<', '>']))
    }

    /// Points at `range` on `sheet` (`None`: the entry's own sheet):
    /// replaces the reference being pointed at, or inserts a new one at
    /// the caret. On another sheet the reference carries its name.
    /// `in_style` writes it in the workbook's reference style.
    fn point_at(
        &mut self,
        anchor: CellRef,
        extent: CellRef,
        sheet: Option<(SheetId, &str)>,
        in_style: fn(&str, CellRef) -> String,
    ) {
        let text = CellRange::new(anchor, extent).to_string();
        let mut text = in_style(&text, self.home.1);
        if let Some((_, name)) = sheet {
            text = format!("{}!{text}", zcel_core::formula::quote_sheet_name(name));
        }
        let on = sheet.map_or(self.home.0, |(id, _)| id);
        self.point_with(anchor, extent, on, &text);
    }

    /// Points at the cells between `anchor` and `extent` of sheet `on` with
    /// `text`, a reference to them or a formula that reads them.
    fn point_with(&mut self, anchor: CellRef, extent: CellRef, on: SheetId, text: &str) {
        let at = match &self.point {
            Some(p) => p.start..p.end,
            None => self.buffer.cursor()..self.buffer.cursor(),
        };
        let end = at.start + text.len();
        // Each reference pointed at is a step to undo, with what is typed
        // after it.
        self.buffer.end_step();
        self.buffer.replace(at.clone(), text);
        self.point = Some(Point {
            start: at.start,
            end,
            anchor,
            extent,
            sheet: on,
        });
    }
}

/// The reference inserted by pointing: where its text sits in the buffer and
/// which cells it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    start: usize,
    end: usize,
    anchor: CellRef,
    extent: CellRef,
    /// The sheet the cells are on.
    sheet: SheetId,
}

impl Point {
    pub fn range(&self) -> CellRange {
        CellRange::new(self.anchor, self.extent)
    }
}

#[derive(Debug)]
pub struct GridState {
    pub book: Book,
    /// The sheet on screen.
    sheet: SheetId,
    /// Selection and scroll position of the other sheets, for switching back.
    views: HashMap<SheetId, View>,
    /// The cell that receives input. It stays put while a selection is extended,
    /// and Enter/Tab move it around inside a multi-cell selection.
    active: CellRef,
    /// The drawing that is selected, on the sheet on screen.
    drawing: Option<zcel_core::DrawingId>,
    /// The drawings selected besides one, and which one: they count only
    /// while that is the drawing selected.
    also_drawings: (zcel_core::DrawingId, Vec<zcel_core::DrawingId>),
    /// The members of each group taken apart, for Regroup. Those that
    /// have gone since, or into another group, are not on their sheet.
    old_groups: Vec<Vec<zcel_core::DrawingId>>,
    /// The part selected of a chart, and which chart: it counts only
    /// while that chart is the one drawing selected.
    chart_part: Option<(zcel_core::DrawingId, zcel_core::chart::Part)>,
    /// The parts of the selected chart as last asked for.
    chart_parts: std::cell::RefCell<Option<chart_parts::PartsFor>>,
    /// The line of the selected diagram whose shape is selected, by the
    /// line's id (`state/diagram_nodes.rs`).
    diagram_node: Option<(zcel_core::DrawingId, String)>,
    /// The diagrams over lines that were sized, to be laid out anew.
    sized_diagrams: diagrams::Sized,
    /// What the parts of the diagram last selected say, as last read.
    diagram_read: std::cell::RefCell<Option<diagram_nodes::ReadFor>>,
    /// The shape last typed in, with how many steps there were to undo
    /// and the revision that made: typing on goes into the same step.
    typing_step: Option<(zcel_core::DrawingId, usize, u64)>,
    /// What this window remembers of the slicers it shows.
    slicing: slicers::SlicerSession,
    /// And of the timelines.
    timing: timelines::TimelineSession,
    /// The fixed corner of the selection.
    anchor: CellRef,
    /// The far corner of the selection, moved by shift-navigation.
    extent: CellRef,
    editor: Option<Editor>,
    /// Column where a run of Tab presses started, so Enter returns to it.
    tab_origin: Option<u32>,
    /// Why the last commit was refused, e.g. a formula syntax error.
    error: Option<String>,
    undo: shared::History,
    redo: shared::History,
    clip: Option<Clip>,
    /// What was renamed and the workbooks that read this one do not know.
    renamed: Vec<Renamed>,
    /// Formats picked up by the Format Painter (see `format_painter.rs`).
    painter: Option<Painter>,
    /// Bumped by every change to the sheet, so views can tell when the
    /// document differs from what was last saved.
    revision: u64,
    linked_pictures: linked_pictures::LinkedPictures,
    /// A theme the workbook is shown in and does not have, what a command
    /// would make of it shown in its place, and how many of either there
    /// have been.
    theme_preview: Option<Box<theme::ThemePreview>>,
    book_preview: Option<Box<preview::BookPreview>>,
    previews: u64,
    /// Bumped by each step of dragging a row or column to a new size,
    /// which changes where things sit but not what the cells hold, so
    /// only what depends on sizes is worked out again while dragging.
    /// The finished drag is recorded as a change like any other.
    resizes: u64,
    /// Top-left cell of the scrolling part of the view: below and right
    /// of any frozen rows and columns, which are always shown.
    origin: CellRef,
    /// Height of the cell area, in pixels, frozen rows included.
    viewport_height: f32,
    /// Width of the cell area, in pixels.
    viewport_width: f32,
    /// Rows fitted to wrapped text, per sheet (see
    /// [`GridState::fit_rows`]).
    fitted: HashMap<SheetId, Fitted>,
    /// The heights the rows of each sheet shown were fitted to.
    settled: HashMap<SheetId, Settled>,
    /// Pivot tables worked out whose columns are still to be fitted, by
    /// index (see [`GridState::fit_pivots`]).
    pivots_to_fit: Vec<usize>,
    /// The table Show Details just made, its columns still to be fitted.
    details_to_fit: Option<(SheetId, CellRange)>,
    /// The labels with + and - buttons on the sheet last drawn.
    drills: pivot_drill::DrillCache,
    /// Cells entered whose columns may have to widen (see
    /// [`GridState::widen_for_entries`]).
    entered: Vec<entry_width::Entered>,
    /// The lists the fill handle steps words through.
    custom_lists: Vec<Vec<String>>,
    /// What is corrected and done as entries are typed.
    autocorrect: zcel_core::autocorrect::AutoCorrect,
    /// Set while an input method composes ([`GridState::set_composing`]).
    composing: bool,
    /// How much larger than their natural size the cells of the sheet on
    /// screen are drawn.
    zoom: f32,
    /// The zoom this window last gave each sheet; the others have the
    /// file's (see [`GridState::take_zoom`]).
    zooms: HashMap<SheetId, f32>,
    /// Width of the widest digit of the book's default font at 100 %
    /// zoom, in whole pixels of the screen: converts column widths,
    /// which files store in characters, to pixels.
    digit_width: f32,
    /// The same on a screen at 100 %, which paper is laid out by.
    page_digit: f32,
    /// Pixels of the screen to a logical one. The state counts in
    /// logical pixels; only columns are whole on the screen.
    scale: f32,
    /// Height of a row of the book's default font, in pixels at 100 %:
    /// the height of the column headers.
    font_row: f32,
    /// How many digits the row headers have room for (see
    /// [`GridState::fit_row_header`]).
    header_digits: u32,
    /// A validation alert waiting for an answer, and circled cells.
    validating: validation::Validating,
    /// What conditional formats do to the cells drawn, until the sheet
    /// changes.
    conditional: std::cell::RefCell<conditional::LookCache>,
    /// What the status bar last added up (see `stats.rs`).
    stats: std::cell::RefCell<stats::StatsCache>,
    /// The view's split into panes, with each band's scroll position as
    /// last filed (see `split.rs`).
    split: Option<Split>,
    /// The pane `origin` and the viewport are that of now, and the one the
    /// keyboard works in.
    pane: zcel_core::PaneId,
    active_pane: zcel_core::PaneId,
    /// The whole cell area, height and width, before a split cuts it.
    full_view: (f32, f32),
    /// Table styles and stripes of the cells drawn, until the sheet
    /// changes (see `tables.rs`).
    table_looks: std::cell::RefCell<tables::TableLookCache>,
    /// The pages of the sheet shown in Page Layout view, until the sheet
    /// or the view changes (see `page_layout.rs`).
    page_axes: page_layout::AxesCache,
    /// What protection last refused, for the window to say, and how many
    /// times it has (see `protection.rs`).
    refusal: Option<String>,
    refusals: u64,
    /// What F4 repeats, and the steps made so far (see `repeat.rs`).
    repeats: repeat::Repeats,
    /// What the button at the cells offers (see `helpers.rs`).
    offer: Option<helpers::Offer>,
    steps_made: u64,
    /// The areas selected besides the current one (see `areas.rs`).
    areas: areas::Areas,
    /// The sheets selected with the one shown.
    group: group::Group,
    /// The data tables as they were before a cut moved them, for the
    /// step the cut is about to push.
    moving_data_tables: Option<data_tables::DataTablesStep>,
    /// The arrows between formulas and what they read.
    traces: tracing::Traces,
    /// The rules of error checking switched on, and the cells they mark.
    error_options: zcel_core::ErrorCheckOptions,
    /// A PivotTable's value clicked while typing a formula is written as
    /// GETPIVOTDATA rather than a reference (Generate GetPivotData).
    pivot_formulas: bool,
    error_marks: std::cell::RefCell<error_checks::MarkCache>,
    /// An editable range whose password the window should ask for, and
    /// what to do once it is given (see `protection.rs`).
    unlock_asked: Option<String>,
    unlock_then: Option<protection::AfterUnlock>,
    /// The language formulas are shown and typed in; cells keep them in
    /// the invariant (en-US) form.
    formula_locale: FormulaLocale,
    /// Which workbooks linked to are open, and which are to be read (see
    /// `book_links.rs`).
    link_reads: book_links::LinkReads,
    /// End mode and what other keys leave behind (see `keys.rs`).
    key_modes: keys::KeyModes,
}

/// The number format a cell had, and whether it was `applied` to it, not
/// implied by what it held.
struct HadFormat {
    at: CellRef,
    format: NumberFormat,
    applied: bool,
}

impl GridState {
    /// A grid showing `book` where it was left: on the sheet it had in
    /// front, with each sheet's selection and scroll position as the file
    /// remembered them.
    pub fn new(book: Book) -> Self {
        let sheet = book
            .active_sheet()
            .filter(|s| book.sheet_visibility(*s) == zcel_core::SheetVisibility::Visible)
            .unwrap_or_else(|| book.first_visible_sheet());
        let mut views: HashMap<SheetId, View> = book
            .sheet_ids()
            .into_iter()
            .filter_map(|s| {
                book.sheet_view(s)?;
                Some((s, View::stored(&book, s)))
            })
            .collect();
        let start = views
            .remove(&sheet)
            .unwrap_or_else(|| View::stored(&book, sheet));
        let mut state = Self {
            sheet,
            book,
            views,
            active: start.active,
            anchor: start.anchor,
            drawing: None,
            also_drawings: (zcel_core::DrawingId(0), Vec::new()),
            old_groups: Vec::new(),
            chart_part: None,
            chart_parts: Default::default(),
            diagram_node: None,
            sized_diagrams: Default::default(),
            diagram_read: Default::default(),
            typing_step: None,
            slicing: slicers::SlicerSession::default(),
            timing: timelines::TimelineSession::default(),
            extent: start.extent,
            editor: None,
            tab_origin: None,
            error: None,
            undo: shared::History::default(),
            redo: shared::History::default(),
            clip: None,
            renamed: Vec::new(),
            painter: None,
            revision: 0,
            linked_pictures: Default::default(),
            theme_preview: None,
            book_preview: None,
            previews: 0,
            resizes: 0,
            origin: start.origin,
            viewport_height: DEFAULT_ROW_H,
            viewport_width: 100.,
            fitted: HashMap::new(),
            settled: HashMap::new(),
            pivots_to_fit: Vec::new(),
            details_to_fit: None,
            drills: pivot_drill::DrillCache::default(),
            entered: Vec::new(),
            custom_lists: zcel_core::fill::default_lists(),
            autocorrect: zcel_core::autocorrect::AutoCorrect::default(),
            composing: false,
            zoom: 1.,
            zooms: HashMap::new(),
            digit_width: 7.,
            page_digit: 7.,
            scale: 1.,
            font_row: DEFAULT_ROW_H,
            header_digits: 3,
            formula_locale: FormulaLocale::default(),
            link_reads: book_links::LinkReads::default(),
            key_modes: keys::KeyModes::default(),
            validating: validation::Validating::default(),
            conditional: Default::default(),
            stats: Default::default(),
            split: None,
            pane: zcel_core::PaneId::BottomRight,
            active_pane: zcel_core::PaneId::BottomRight,
            full_view: (DEFAULT_ROW_H, 100.),
            table_looks: Default::default(),
            page_axes: Default::default(),
            refusal: None,
            refusals: 0,
            repeats: repeat::Repeats::default(),
            offer: None,
            steps_made: 0,
            areas: areas::Areas::default(),
            group: group::Group::default(),
            moving_data_tables: None,
            traces: tracing::Traces::default(),
            error_options: zcel_core::ErrorCheckOptions::default(),
            pivot_formulas: true,
            error_marks: Default::default(),
            unlock_asked: None,
            unlock_then: None,
        };
        if let Some(areas) = &start.areas {
            state.keep_areas(areas.as_ref().clone());
        }
        state.take_zoom();
        state.take_file_splits();
        state.origin = state.clamp_origin(state.origin);
        state
    }

    /// Takes up the splits the book has for its sheets, in this view's
    /// pixels.
    fn take_file_splits(&mut self) {
        for sheet in self.book.sheet_ids() {
            let Some(file) = self.book.sheet_split(sheet) else {
                continue;
            };
            if !self.book.frozen(sheet).is_none() {
                continue;
            }
            if sheet == self.sheet {
                self.split = self.split_from_file(sheet, &file, self.origin);
                self.active_pane = file.active;
            } else if let Some(view) = self.views.get(&sheet).cloned() {
                self.zoom = self.zoom_of(sheet);
                let split = self.split_from_file(sheet, &file, view.origin);
                self.take_zoom();
                self.views.insert(
                    sheet,
                    View {
                        split,
                        pane: file.active,
                        ..view
                    },
                );
            }
        }
    }

    /// Hands the book where every sheet was left and which is in front, so
    /// a save writes it. Not a change to the document.
    pub fn store_views(&mut self) {
        let mut views = self.views.clone();
        views.insert(self.sheet, self.view());
        for (sheet, v) in views {
            self.book.set_sheet_view(
                sheet,
                Some(zcel_core::SheetView {
                    active: v.active,
                    selection: CellRange::new(v.anchor, v.extent),
                    top_left: v.origin,
                }),
            );
            let mut areas = Vec::new();
            if let Some(held) = &v.areas {
                let (others, slot) = held.as_ref();
                areas.clone_from(others);
                areas.insert((*slot).min(areas.len()), CellRange::new(v.anchor, v.extent));
            }
            self.book.set_selection_areas(sheet, areas);
            // The bars are in the pixels of the sheet's own zoom.
            self.zoom = self.zoom_of(sheet);
            let split = v.split.map(|s| self.split_to_file(sheet, &s, v.pane));
            self.book.set_sheet_split(sheet, split);
        }
        self.take_zoom();
        for (&sheet, zoom) in &self.zooms {
            let percent = (zoom * 100.).round() as u16;
            let mode = self.view_mode_of(sheet);
            self.book.set_view_zoom(sheet, mode, Some(percent));
        }
        self.book.set_active_sheet(Some(self.sheet));
    }

    // ---- The current sheet ---------------------------------------------

    pub fn sheet(&self) -> SheetId {
        self.sheet
    }

    pub fn value(&self, at: CellRef) -> Option<&CellValue> {
        self.book.get(self.sheet, at)
    }

    /// What the formula bar shows of a cell and editing it starts from.
    pub fn input(&self, at: CellRef) -> Option<std::borrow::Cow<'_, str>> {
        self.book.edit_text(self.sheet, at)
    }

    /// The formula a file stored in a cell that zcel cannot calculate, which
    /// shows the value the file saved. Editing the cell replaces it.
    pub fn kept_formula(&self, at: CellRef) -> Option<&KeptFormula> {
        self.book.kept_formula(self.sheet, at)
    }

    /// What a cell shows, its value in the number format it shows in.
    pub fn display(&self, at: CellRef) -> Option<String> {
        self.book
            .shown_in(self.sheet, at, self.shown_format(at).as_ref())
    }

    /// The number format a cell shows in: one its conditional formats
    /// give it, else its own.
    pub fn shown_format(&self, at: CellRef) -> Option<NumberFormat> {
        self.conditional_look(at)
            .and_then(|look| look.number_format)
            .or_else(|| self.format_at(at).cloned())
    }

    /// How a cell shows a value other than a number: error values in the
    /// formula language (`#NV` for `#N/A` in German), as Excel's
    /// localised versions show them.
    pub fn value_text(&self, value: &CellValue) -> String {
        match value {
            CellValue::Error(e) => self.formula_locale.error_value(*e).to_owned(),
            other => other.to_string(),
        }
    }

    pub fn format_at(&self, at: CellRef) -> Option<&NumberFormat> {
        self.book.format_at(self.sheet, at)
    }

    pub fn is_occupied(&self, at: CellRef) -> bool {
        self.book.is_occupied(self.sheet, at)
    }

    /// The nearest cell that holds something in the row of `at`, before it
    /// or `after` it.
    pub fn next_in_row(&self, at: CellRef, after: bool) -> Option<u32> {
        self.book.next_in_row(self.sheet, at, after)
    }

    pub fn values_in(&self, range: CellRange) -> impl Iterator<Item = (CellRef, &CellValue)> {
        self.book.values_in(self.sheet, range)
    }

    /// Sets a cell directly, bypassing undo (for tests and setup).
    #[cfg(test)]
    pub fn set_cell(&mut self, at: CellRef, input: &str) -> Result<(), zcel_core::FormulaError> {
        self.book.set_input(self.sheet, at, input)
    }

    fn view(&self) -> View {
        let split = self.split();
        View {
            sheet: self.sheet,
            active: self.active,
            anchor: self.anchor,
            extent: self.extent,
            areas: self.several_areas().then(|| Rc::new(self.held_areas())),
            origin: split.map_or(self.origin, |s| CellRef::new(s.rows[1], s.cols[1])),
            split,
            pane: self.active_pane,
            drawings: self.selected_drawings(),
        }
    }

    /// Goes back to `view`. On the sheet shown a split stays as it is
    /// (undo puts back the selection, not the panes).
    fn restore(&mut self, view: View) {
        let keep_panes = view.sheet == self.sheet && self.split.is_some();
        self.drop_areas();
        // A sheet outside the group ends it.
        self.leave_group_for(view.sheet);
        self.sheet = view.sheet;
        self.take_zoom();
        self.active = view.active;
        self.anchor = view.anchor;
        self.extent = view.extent;
        if let Some(areas) = &view.areas {
            self.keep_areas(areas.as_ref().clone());
        }
        if keep_panes {
            self.origin = self.clamp_origin(self.origin);
        } else {
            self.split = view.split;
            self.pane = zcel_core::PaneId::BottomRight;
            self.origin = view.origin;
            let (height, width) = self.full_view;
            self.set_full_view(height, width);
            self.origin = self.clamp_origin(self.origin);
            self.activate_pane(view.pane);
        }
        self.tab_origin = None;
        self.drawing = None;
    }

    // ---- Sheets ------------------------------------------------------------

    /// Shows another sheet, where the user last left it. A formula being
    /// typed stays open, so cells on that sheet can be pointed at; any
    /// other entry is committed first.
    pub fn switch_sheet(&mut self, sheet: SheetId) {
        if sheet == self.sheet || !self.book.contains_sheet(sheet) {
            return;
        }
        let formula = self.editor.as_ref().is_some_and(Editor::is_formula);
        if !formula && !self.commit() {
            return;
        }
        if formula && let Some(e) = &mut self.editor {
            e.point = None;
        }
        self.views.insert(self.sheet, self.view());
        let a1 = CellRef::new(0, 0);
        let view = self.views.get(&sheet).cloned().unwrap_or(View {
            sheet,
            active: a1,
            anchor: a1,
            extent: a1,
            areas: None,
            origin: a1,
            split: None,
            pane: zcel_core::PaneId::BottomRight,
            drawings: Vec::new(),
        });
        self.restore(view);
    }

    /// Moves to the sheet `delta` tabs away, wrapping around and skipping
    /// hidden sheets.
    pub fn cycle_sheet(&mut self, delta: isize) {
        let ids = self.book.visible_sheet_ids();
        let here = ids.iter().position(|&s| s == self.sheet).unwrap_or(0) as isize;
        let next = (here + delta).rem_euclid(ids.len() as isize) as usize;
        self.switch_sheet(ids[next]);
    }

    /// Adds a sheet after the current one and shows it, as one undoable
    /// step (undo takes the sheet out; redo brings the same sheet back).
    pub fn add_sheet(&mut self) {
        if self.repeated(Self::add_sheet).is_some() {
            return;
        }
        if self.refuse_structure() {
            return;
        }
        if !self.commit() {
            return;
        }
        let view = self.view();
        if let Ok(sheet) = self.book.add_sheet(None, Some(self.sheet)) {
            self.revision += 1;
            self.push_change(Change {
                sheet: Some(SheetStep::Added(sheet)),
                ..Change::at(view)
            });
            self.switch_sheet(sheet);
        }
    }

    /// Records a sheet step as one undoable change.
    fn record_sheet(&mut self, step: SheetStep, view: View) {
        self.revision += 1;
        self.push_change(Change {
            sheet: Some(step),
            ..Change::at(view)
        });
    }

    /// Moves `sheet` to position `index` in tab order, as one undoable
    /// step.
    pub fn move_sheet(&mut self, sheet: SheetId, index: usize) {
        if self.refuse_structure() {
            return;
        }
        let ids = self.book.sheet_ids();
        let Some(from) = ids.iter().position(|s| *s == sheet) else {
            return;
        };
        let index = index.min(ids.len() - 1);
        if from == index || !self.commit() {
            return;
        }
        let view = self.view();
        self.book.move_sheet(sheet, index);
        self.record_sheet(SheetStep::Moved(sheet, from), view);
    }

    /// Hides the current sheet, showing a neighbour, as one undoable step.
    pub fn hide_sheet(&mut self) -> Result<(), SheetError> {
        if self.refuse_structure() {
            return Ok(());
        }
        if !self.commit() {
            return Ok(());
        }
        // Every sheet of a group is hidden, as in Excel.
        if let Some(result) = self.each_grouped_sheet(Self::hide_sheet) {
            return result;
        }
        let gone = self.sheet;
        let view = self.view();
        self.book
            .set_sheet_visibility(gone, zcel_core::SheetVisibility::Hidden)?;
        let next = self.neighbour_tab(gone);
        self.views.insert(gone, view.clone());
        self.leave_sheet(gone, next);
        self.record_sheet(
            SheetStep::Visibility(gone, zcel_core::SheetVisibility::Visible),
            view,
        );
        Ok(())
    }

    /// Shows a hidden sheet again and switches to it, as one undoable step.
    pub fn unhide_sheet(&mut self, sheet: SheetId) {
        if self.refuse_structure() {
            return;
        }
        if !self.commit() {
            return;
        }
        let before = self.book.sheet_visibility(sheet);
        if before == zcel_core::SheetVisibility::Visible {
            return;
        }
        let view = self.view();
        if self
            .book
            .set_sheet_visibility(sheet, zcel_core::SheetVisibility::Visible)
            .is_ok()
        {
            self.record_sheet(SheetStep::Visibility(sheet, before), view);
            self.switch_sheet(sheet);
        }
    }

    /// The sheets without tabs, in order, with their names.
    pub fn hidden_sheets(&self) -> Vec<(SheetId, String)> {
        self.book
            .sheet_ids()
            .into_iter()
            .filter(|s| self.book.sheet_visibility(*s) == zcel_core::SheetVisibility::Hidden)
            .map(|s| (s, self.book.sheet_name(s).to_owned()))
            .collect()
    }

    /// Colours the current sheet's tab (`None` takes the colour off), as
    /// one undoable step.
    pub fn set_tab_color(&mut self, color: Option<zcel_core::Color>) {
        if self.repeated(move |s| s.set_tab_color(color)).is_some() {
            return;
        }
        if self.refuse_structure() {
            return;
        }
        if !self.commit() || self.over_tabs(|s| s.set_tab_color(color)) {
            return;
        }
        let before = self.book.tab_color(self.sheet);
        if before == color {
            return;
        }
        let view = self.view();
        self.book.set_tab_color(self.sheet, color);
        self.record_sheet(SheetStep::TabColor(self.sheet, before), view);
    }

    /// Puts a picture behind the current sheet's cells, or takes it away,
    /// as one undoable step.
    pub fn set_background(&mut self, picture: Option<std::sync::Arc<zcel_core::Picture>>) {
        if !self.commit() || self.book.background(self.sheet) == picture.as_ref() {
            return;
        }
        if self.on_chart_sheet() || self.book.active_protection(self.sheet).is_some() {
            return;
        }
        let view = self.view();
        let before = self.book.set_background(self.sheet, picture);
        self.record_sheet(SheetStep::Background(self.sheet, before), view);
    }

    /// Renames the current sheet, as one undoable step. Formulas naming it
    /// are rewritten; older steps keep the old name, which is the name
    /// again by the time they are undone.
    pub fn rename_sheet(&mut self, name: &str) -> Result<(), SheetError> {
        if self.refuse_structure() {
            return Ok(());
        }
        let old = self.book.sheet_name(self.sheet).to_owned();
        if old == name {
            return Ok(());
        }
        self.book.rename_sheet(self.sheet, name)?;
        self.revision += 1;
        self.push_change(Change {
            sheet: Some(SheetStep::Renamed(self.sheet, old)),
            ..Change::at(self.view())
        });
        Ok(())
    }

    /// Deletes the current sheet and shows its neighbour. This cannot be
    /// undone; the steps that touched the sheet leave the history and the
    /// rest stay.
    pub fn remove_sheet(&mut self) -> Result<(), SheetError> {
        if self.refuse_structure() {
            return Ok(());
        }
        // Every sheet of a group goes, as in Excel.
        if let Some(result) = self.each_grouped_sheet(Self::remove_sheet) {
            return result;
        }
        let gone = self.sheet;
        let next = self.neighbour_tab(gone);
        self.editor = None;
        self.error = None;
        self.book.remove_sheet(gone)?;
        // What slicers on it filtered elsewhere is as if they were deleted.
        for index in self.book.release_pivots() {
            if let Err(e) = self.book.refresh_pivot(index) {
                self.refuse(&e.to_string());
            }
        }
        self.book.settle_slicers();
        self.leave_sheet(gone, next);
        self.forget_sheet_history(gone);
        Ok(())
    }

    /// The tab shown when `sheet` goes: the one after it, or the last, or
    /// `None` when no other sheet has a tab (and the book refuses to lose
    /// this one).
    fn neighbour_tab(&self, sheet: SheetId) -> Option<SheetId> {
        let tabs = self.book.visible_sheet_ids();
        let index = tabs.iter().position(|&s| s == sheet).unwrap_or(0);
        let others: Vec<SheetId> = tabs.into_iter().filter(|&s| s != sheet).collect();
        others
            .get(index.min(others.len().saturating_sub(1)))
            .copied()
    }

    /// Shows `next` after `gone` left the book.
    fn leave_sheet(&mut self, gone: SheetId, next: Option<SheetId>) {
        self.views.remove(&gone);
        self.fitted.remove(&gone);
        self.settled.remove(&gone);
        if self.sheet == gone
            && let Some(next) = next
        {
            self.sheet = gone; // switch_sheet ignores a switch to the same id
            self.switch_sheet(next);
        }
    }

    /// Drops the steps that touched `gone`, which no longer exists.
    fn forget_sheet_history(&mut self, gone: SheetId) {
        let touches = |c: &Change| {
            c.view.sheet == gone
                || c.edits.iter().any(|(s, _, _)| *s == gone)
                || match &c.sheet {
                    Some(
                        SheetStep::Added(s)
                        | SheetStep::Renamed(s, _)
                        | SheetStep::Moved(s, _)
                        | SheetStep::Visibility(s, _)
                        | SheetStep::TabColor(s, _)
                        | SheetStep::Background(s, _),
                    ) => *s == gone,
                    Some(SheetStep::Removed(r)) => r.id() == gone,
                    Some(SheetStep::Copied(undo, _)) => undo.touches(gone),
                    Some(SheetStep::Ordered(_)) | None => false,
                }
        };
        self.undo.retain(|c| !c.any(&touches));
        self.redo.retain(|c| !c.any(&touches));
        self.clip = None;
        self.revision += 1;
    }

    /// Records a step, keeping the last [`MAX_UNDO`]; a new step makes the
    /// undone ones unreachable.
    fn push_change(&mut self, mut change: Change) {
        // A cut that moved data tables: undoing its step puts them back.
        if let Some(step) = self.moving_data_tables.take() {
            change.data_tables.get_or_insert(step);
        }
        self.settle_slicers(&mut change);
        // The one way changes are recorded is where protection stops
        // them: a step it does not allow is put back at once.
        let refusal = self
            .final_refusal(&change)
            .or_else(|| self.protection_refusal(&change))
            .or_else(|| self.chart_sheet_refusal(&change));
        if let Some(reason) = refusal {
            // A locked cell an editable range's password would open: the
            // password is asked for, and the step can be tried again.
            let range = (reason == protection::LOCKED)
                .then(|| self.range_to_unlock_in(&change))
                .flatten();
            let _ = self.revert(change);
            match range {
                Some(name) => self.ask_unlock(name, protection::AfterUnlock::Nothing),
                None => self.refuse(reason),
            }
            return;
        }
        // A pivot table's cells are its own to fill: a step that writes
        // into one without being the table's own doing is put back too.
        if change.pivots.is_none()
            && change
                .edits
                .iter()
                .any(|(sheet, at, _)| self.book.pivot_at(*sheet, *at).is_some())
        {
            let _ = self.revert(change);
            self.refuse("You can\u{2019}t change this part of a PivotTable");
            return;
        }
        // A data table's results change all at once or not at all.
        if let Err(e) = self.keep_data_tables_whole(&mut change) {
            let _ = self.revert(change);
            self.refuse(e.message());
            return;
        }
        self.settle_columns(&mut change);
        if change.lines.is_none()
            && let Some(size) = change.size.take()
        {
            change.size = Some(self.note_sized(size, change.view.sheet));
            // One of several steps that are to be one waits for the others.
            if !self.areas.taking_steps()
                && !self.group.spreading()
                && let Some(before) = self.lay_out_noted()
            {
                change.drawings.get_or_insert(before);
            }
        }
        self.settle_arrows(&change);
        self.touch_links(&change);
        if !self.on_chart_sheet() {
            let selected = self.selected_in_order();
            if let Some(step) = &mut change.drawings {
                step.2 = selected;
                step.3[1] = self.diagram_node.clone();
            }
        }
        self.undo.push(change);
        self.count_step();
        self.trim_undo();
        self.redo.clear();
    }

    /// Keeps the last [`MAX_UNDO`] steps, but waits while a command takes
    /// steps that are to be one.
    fn trim_undo(&mut self) {
        if !self.areas.taking_steps() {
            self.undo.trim(MAX_UNDO);
        }
    }

    pub fn active(&self) -> CellRef {
        self.active
    }

    /// The selected cells, grown to take in the merged cells they touch.
    pub fn selection(&self) -> CellRange {
        self.selected(self.anchor, self.extent)
    }

    pub fn editor(&self) -> Option<&Editor> {
        self.editor.as_ref()
    }

    pub fn origin(&self) -> CellRef {
        self.origin
    }

    /// Text for the formula bar: the edit buffer, or the active cell's raw
    /// input. A formula entered with Ctrl+Shift+Enter shows in braces,
    /// `{=A1:A3*2}`, from every cell of its block.
    pub fn formula_text(&self) -> Cow<'_, str> {
        if let Some(e) = &self.editor {
            return Cow::Borrowed(e.buffer.text());
        }
        // A protected sheet keeps a hidden formula out of sight.
        if self.formula_hidden(self.active) && self.book.is_formula(self.sheet, self.active) {
            return Cow::Borrowed("");
        }
        if let Some(block) = self.book.fixed_array(self.sheet, self.active) {
            let formula = self.input(block.start).unwrap_or_default();
            let formula = self.shown_input(&formula, block.start);
            return Cow::Owned(format!("{{{formula}}}"));
        }
        if let Some(table) = self.book.data_table_at(self.sheet, self.active) {
            return Cow::Owned(data_tables::formula_text(table));
        }
        let input = self.input(self.active).unwrap_or_default();
        match self.shown_input(&input, self.active) {
            Cow::Owned(text) => Cow::Owned(text),
            Cow::Borrowed(_) => input,
        }
    }

    /// The language formulas are shown and typed in, for the dialogs
    /// that take formulas.
    pub fn formula_locale(&self) -> FormulaLocale {
        self.formula_locale
    }

    /// Shows and takes formulas in `locale` from now on. An entry in
    /// progress is carried over into it.
    pub fn set_formula_locale(&mut self, locale: FormulaLocale) {
        if locale == self.formula_locale {
            return;
        }
        if let Some(e) = &mut self.editor
            && e.is_formula()
        {
            let invariant = self.formula_locale.delocalize_input(e.buffer.text());
            let text = locale.localize_input(&invariant).into_owned();
            // What was typed before is in the other language: no undo.
            e.buffer = TextBuffer::new(text).joining();
            e.point = None;
        }
        self.formula_locale = locale;
    }

    /// The entry being typed as a cell's input: a formula in the
    /// invariant form, whatever language it was typed in.
    pub(super) fn entry_input(&self) -> Option<String> {
        let e = self.editor.as_ref()?;
        Some(self.typed_input(e.buffer.text(), e.home.1))
    }

    /// The entry being typed as the input it puts in the cell: text in a
    /// cell formatted as Text, a formula when a sign or `@` begins one
    /// (`+A1`), and else what it reads as.
    pub(super) fn entered_input(&self) -> Option<String> {
        let (sheet, at) = self.editor.as_ref()?.home;
        Some(self.entered_on(sheet, at, self.entry_input()?))
    }

    /// Whether the entry in progress begins with an apostrophe the user
    /// typed, rather than one [`GridState::entered_input`] put there to say
    /// that a cell formatted as Text keeps it as text.
    pub(super) fn apostrophe_typed(&self) -> bool {
        self.entry_input().is_some_and(|t| t.starts_with('\''))
    }

    /// Whether the cell holds the entry `text` already, its apostrophe
    /// typed or not (see [`entered`]).
    pub(super) fn holds_typed(
        &self,
        sheet: SheetId,
        at: CellRef,
        text: &str,
        quoted: bool,
    ) -> bool {
        let bare = text.strip_prefix('\'').filter(|_| !quoted);
        self.book.holds_entry(sheet, at, bare.unwrap_or(text))
    }

    /// What `typed`, an entry as [`GridState::entry_input`] gives it, puts
    /// in the cell `at` of `sheet`: text in a cell formatted as Text begins
    /// with an apostrophe, typed or not.
    fn entered_on(&self, sheet: SheetId, at: CellRef, typed: String) -> String {
        if self.book.keeps_text(sheet, at) {
            return match typed.starts_with('\'') || typed.is_empty() {
                true => typed,
                false => format!("'{typed}"),
            };
        }
        // `-1/8%` is a number where percentages are shown.
        let fraction = self.percent_fraction(sheet, at, &typed);
        if fraction != typed {
            return fraction;
        }
        self.signed_input(&typed, at).unwrap_or(typed)
    }

    /// What the entry in progress, `text` on its own sheet, is on each
    /// sheet grouped with it: as in Excel each reads it by the format of
    /// its own active cell, where one is Text and another is not.
    pub(super) fn entered_on_others(&self, text: &str) -> Vec<(SheetId, String)> {
        let (sheet, at) = (self.sheet, self.active);
        let is_text = self.book.keeps_text(sheet, at);
        (self.group_others().into_iter())
            .map(|other| match self.entry_input() {
                Some(typed) if self.book.keeps_text(other, at) != is_text => {
                    (other, self.entered_on(other, at, typed))
                }
                _ => (other, text.to_owned()),
            })
            .collect()
    }

    /// The formula `typed`, begun with a sign or `@`, makes in the
    /// language formulas are typed in (see [`Book::signed_formula`]).
    fn signed_input(&self, typed: &str, at: CellRef) -> Option<String> {
        let is_text = matches!(CellValue::parse_input(typed), Some(CellValue::Text(_)));
        if !is_text || !typed.starts_with(['+', '-', '@']) {
            return None;
        }
        let formula = format!("={typed}");
        // The `c` of `- a b c` is a word where references are in A1.
        if !self.is_r1c1() && self.typed_in_a1_at(&formula, at) != formula {
            return None;
        }
        let invariant = self.typed_input(&formula, at);
        let typed = invariant.strip_prefix('=')?;
        self.book.signed_formula(typed).or_else(|| {
            // `+SUM(A1` lacks what `=SUM(A1` may lack too.
            match self.book.mend_formula(typed)? {
                Mended::Closed(whole) => self.book.signed_formula(&whole),
                Mended::Offered(_) => None,
            }
        })
    }

    /// Whether `at` is in a block a Ctrl+Shift+Enter formula fills whose
    /// cells `range` does not all cover: such a block changes only as a
    /// whole, as in Excel. A block on a sheet grouped with this one, which
    /// takes the same entry, counts too.
    fn breaks_array(&self, at: CellRef, range: CellRange) -> bool {
        let mut sheets = self.group_others();
        sheets.push(self.sheet);
        sheets.into_iter().any(|sheet| {
            self.book
                .fixed_array(sheet, at)
                .is_some_and(|block| !(range.contains(block.start) && range.contains(block.end)))
        })
    }

    /// Whether an entry over all of `areas` would change some cells of a
    /// Ctrl+Shift+Enter block and not others, on the sheet shown or on one
    /// grouped with it.
    fn splits_arrays(&self, areas: &[CellRange]) -> bool {
        let mut sheets = self.group_others();
        sheets.push(self.sheet);
        let covered =
            |block: &CellRange, by: &CellRange| by.contains(block.start) && by.contains(block.end);
        sheets.into_iter().any(|sheet| {
            areas.iter().any(|area| {
                let blocks = self.book.fixed_arrays_in(sheet, *area);
                blocks.iter().any(|b| !areas.iter().any(|a| covered(b, a)))
            })
        })
    }

    /// Turns down the entry in progress with `why`, leaving it open to be
    /// changed.
    fn refuse_typed(&mut self, why: &str) {
        if let Some(editor) = &mut self.editor {
            editor.kind = EditKind::Edit;
            editor.point = None;
        }
        self.error = Some(why.to_owned());
    }

    /// Ctrl+Shift+Enter: enters the formula being edited over the whole
    /// selection as one array, the way older spreadsheets entered array
    /// formulas; its result fills the block whatever its size. The sheets
    /// grouped with this one take it too, as in Excel. Without an entry in
    /// progress it is just Enter.
    pub fn confirm_array(&mut self) {
        self.go_home_to_edit();
        self.correct_entry();
        let Some(text) = self.entered_input() else {
            self.confirm(true);
            return;
        };
        if !text.starts_with('=') || text == "=" {
            self.confirm(true);
            return;
        }
        let Some(text) = self.mended_entry(text) else {
            self.refused(Resume::Array);
            return;
        };
        let (sheet, range) = (self.sheet, self.selection());
        if range.start != self.active {
            self.error = Some("Select the block from its top-left cell to enter an array".into());
            return;
        }
        if self.splits_arrays(&[range]) {
            self.refuse_typed(PART_OF_ARRAY);
            return;
        }
        let view = self.view();
        if let Err(e) = self.type_links(&text) {
            self.error = Some(e);
            return;
        }
        match self.book.set_array_formula(sheet, range, &text) {
            Ok(mut inverse) => {
                // What parses for one sheet parses for all.
                for other in self.group_others() {
                    if let Ok(more) = self.book.set_array_formula(other, range, &text) {
                        inverse.extend(more);
                    }
                }
                self.editor = None;
                self.error = None;
                self.clip = None;
                self.revision += 1;
                self.push_change(Change {
                    edits: inverse,
                    ..Change::at(view)
                });
            }
            Err(e) => self.refuse_typed(&e.to_string()),
        }
    }

    /// Why the edit could not be committed, if it could not.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn mode_label(&self) -> &'static str {
        match &self.editor {
            // Shift+F8's mode, as Excel's status bar names it.
            None if self.adding_to_selection() => "Add or Remove Selection",
            // F8's mode likewise.
            None if self.extending_selection() => "Extend Selection",
            None if self.end_mode() => "End Mode",
            None => "Ready",
            Some(e) if e.point.is_some() => "Point",
            Some(e) if e.kind == EditKind::Enter => "Enter",
            Some(_) => "Edit",
        }
    }

    /// The range a formula reference is being pointed at, if any.
    pub fn point_range(&self) -> Option<CellRange> {
        self.editor
            .as_ref()?
            .point
            .filter(|p| p.sheet == self.sheet)
            .map(|p| p.range())
    }

    /// The cells of the array spilling over the active cell, which are
    /// outlined while the active cell is among them.
    pub fn spill_range(&self) -> Option<CellRange> {
        self.book.spill_range(self.sheet, self.active)
    }

    // ---- Calculation -------------------------------------------------------

    pub fn calc_settings(&self) -> CalcSettings {
        self.book.calc_settings()
    }

    /// Changes the calculation options; the document counts as changed.
    pub fn set_calc_settings(&mut self, settings: CalcSettings) {
        if settings == self.book.calc_settings() {
            return;
        }
        self.book.set_calc_settings(settings);
        self.revision += 1;
    }

    /// F9: computes what waits while calculation is manual. As in Excel,
    /// nothing is calculated on request in a workbook marked as final.
    pub fn calculate_now(&mut self) {
        if !self.commit() || self.is_final() {
            return;
        }
        self.book.calculate_now();
        self.revision += 1;
    }

    /// Shift+F9: computes what waits on the sheet shown.
    pub fn calculate_sheet(&mut self) {
        if !self.commit() || self.is_final() {
            return;
        }
        self.book.calculate_sheet(self.sheet);
        self.revision += 1;
    }

    /// Ctrl+Alt+F9: recomputes every formula.
    pub fn calculate_all(&mut self) {
        if !self.commit() || self.is_final() {
            return;
        }
        self.book.calculate_all();
        self.revision += 1;
    }

    /// Puts in place what calculating the book as it `was` at `revision`
    /// found, in `calculated`; nothing when the workbook has changed since.
    /// What was there is in `calculated` then.
    pub fn take_results(&mut self, revision: u64, was: &Book, calculated: &mut Book) {
        if self.revision == revision && self.book.take_results(was, calculated) {
            self.book.settle_slicers();
            self.revision += 1;
        }
    }

    /// Esc: what a calculation left waits for F9 or the next change.
    pub fn leave_calculation(&mut self) {
        self.book.leave_calculation();
    }

    /// Goes on with what waits since [`Self::leave_calculation`].
    pub fn take_up_calculation(&mut self) {
        self.book.take_up_calculation();
    }

    pub fn has_pending_calculation(&self) -> bool {
        self.book.has_pending_calculation()
    }

    /// The cells on reference cycles, in sheet and cell order.
    pub fn circular_references(&self) -> Vec<(SheetId, CellRef)> {
        self.book.circular_references()
    }

    /// Tells the state how tall and wide the cell area is, in pixels,
    /// frozen rows and columns included.
    pub fn set_viewport(&mut self, height: f32, width: f32) {
        self.set_full_view(height.max(MIN_ROW_H), width.max(MIN_COL_WIDTH));
        self.origin = self.clamp_origin(self.origin);
    }

    // ---- Columns ---------------------------------------------------------

    /// Tells the state how wide the widest digit of the book's default
    /// font is on a screen at 100 %, in whole pixels.
    #[cfg(test)]
    pub fn set_digit_width(&mut self, width: f32) {
        self.set_digits(width, width, 1.);
    }

    /// Tells the state the widest digit's width in whole pixels on the
    /// screen, `scale` of which make a logical one, and on one at 100 %.
    fn set_digits(&mut self, screen: f32, page: f32, scale: f32) {
        let now = (self.digit_width, self.page_digit, self.scale);
        if screen > 0. && page > 0. && scale > 0. && (screen, page, scale) != now {
            (self.digit_width, self.page_digit, self.scale) = (screen, page, scale);
            self.origin = self.clamp_origin(self.origin);
        }
    }

    /// The digit columns are counted in, and the pixels of it that make
    /// a logical one: those of the screen, or in Page Layout view, where
    /// the cells must fill the paper as they will be printed, those of a
    /// screen at 100 %.
    fn col_units(&self) -> (f32, f32) {
        if self.in_page_layout() {
            (self.page_digit, 1.)
        } else {
            (self.digit_width, self.scale)
        }
    }

    /// The digit columns are counted in; see [`GridState::col_units`].
    fn digit(&self) -> f32 {
        self.col_units().0
    }

    /// Tells the state the metrics of the font the book's default font
    /// is drawn in. Columns are then counted in its digit and rows
    /// nobody resized are as tall as a line of it, as Excel sizes them,
    /// whatever height the screen the file was last saved on gave them.
    /// Like fitting rows, this is how the sheet is shown and not a change
    /// to the document.
    ///
    /// `scale` is how many pixels of the screen make a logical one.
    /// Columns are whole pixels of the screen, as Excel's are, so that
    /// they are a little wider at some scales than at others.
    pub fn set_font_metrics(&mut self, font: FontMetrics, scale: f32) {
        let default = self.book.default_font();
        let points = default.size.points();
        self.set_digits(
            metrics::digit_px(font, points, scale),
            metrics::digit_px(font, points, 1.),
            scale,
        );
        let row = metrics::row_px(font, points, metrics::PX_PER_POINT);
        let natural = metrics::px_to_points(row);
        if row != self.font_row || default.row_points != natural {
            self.font_row = row;
            self.book.set_default_font(zcel_core::DefaultFont {
                row_points: natural,
                ..default
            });
            self.resizes += 1;
            self.origin = self.clamp_origin(self.origin);
        }
    }

    /// Pixels for a stored width, by Excel's rule (see
    /// [`metrics::stored_to_px`]).
    fn chars_to_pixels(&self, chars: f32) -> f32 {
        self.drawn_col_width(metrics::stored_to_px(chars, self.digit()), self.zoom)
    }

    /// The logical pixels a column takes at `zoom` that takes `natural`
    /// pixels of the screen at 100 %.
    fn drawn_col_width(&self, natural: f32, zoom: f32) -> f32 {
        let (_, scale) = self.col_units();
        ((natural * zoom).round() / scale).max(Self::min_col_width(zoom)) * self.formula_widening()
    }

    /// The narrowest a column is drawn at `zoom`.
    fn min_col_width(zoom: f32) -> f32 {
        (MIN_COL_WIDTH * zoom.min(1.)).round().max(1.)
    }

    fn pixels_to_chars(&self, pixels: f32) -> f32 {
        let (digit, scale) = self.col_units();
        let pixels = pixels * scale / self.formula_widening();
        metrics::px_to_stored((pixels / self.zoom).round(), digit)
    }

    /// Height of the column headers, in pixels: a row of the book's
    /// default font, as in Excel, or nothing on a sheet without headings.
    pub fn header_height(&self) -> f32 {
        if self.show_headings() {
            self.header_row_height()
        } else {
            0.
        }
    }

    /// Height the column headers have where they show, which the outline
    /// bar's buttons go by.
    pub(super) fn header_row_height(&self) -> f32 {
        (self.font_row * self.zoom).round().max(MIN_ROW_H)
    }

    /// Width of the row headers, in pixels: room for three digits of the
    /// default font, or for as many as the last row on screen has. A
    /// sheet without headings has none.
    pub fn header_width(&self) -> f32 {
        if !self.show_headings() {
            return 0.;
        }
        self.header_width_at(self.zoom)
    }

    /// The width the row headers have at `zoom` where they show.
    fn header_width_at(&self, zoom: f32) -> f32 {
        let (digit, scale) = self.col_units();
        (metrics::header_px(self.header_digits, digit) * zoom).round() / scale
    }

    /// Gives the row headers room for the number of the last row on
    /// screen, in any pane, as Excel widens them while the sheet scrolls
    /// down. Called once the cell area's height is known.
    pub fn fit_row_header(&mut self) {
        // The last row drawn, hidden rows skipped, below the frozen ones;
        // with a split, the lower of the two bands' last rows.
        let below = |from: u32, height: f32| self.last_row_from(from, height);
        let last = match self.split() {
            Some(s) if s.y > 0 => {
                let top = self.pane_bounds(zcel_core::PaneId::TopLeft).height;
                let bottom = self.pane_bounds(zcel_core::PaneId::BottomLeft).height;
                below(s.rows[0], top).max(below(s.rows[1], bottom))
            }
            _ => below(
                self.origin.row,
                (self.viewport_height - self.frozen_height()).max(0.),
            )
            .max(self.frozen().rows.saturating_sub(1)),
        };
        self.header_digits = metrics::header_digits((last + 1).min(MAX_ROWS));
    }

    /// The last row drawn in `height` pixels from row `from` down, hidden
    /// rows skipped, as [`GridState::rows_on_screen`] draws them.
    fn last_row_from(&self, from: u32, height: f32) -> u32 {
        let mut row = self.book.step_visible_rows(self.sheet, from, 0);
        let mut filled = self.page_own_lead(Axis::Rows, row) + self.row_height(row);
        while filled < height {
            let next = self.book.step_visible_rows(self.sheet, row, 1);
            if next == row {
                break;
            }
            filled += self.page_leads(Axis::Rows, row, next);
            row = next;
            filled += self.row_height(row);
        }
        row
    }

    /// How much larger than natural the cells are drawn: 1 is 100%.
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Takes up the zoom of the sheet on screen: what this window last
    /// gave it, else the file's, else 100%.
    fn take_zoom(&mut self) {
        self.zoom = self.zoom_of(self.sheet);
    }

    /// The zoom this window shows `sheet` at, in the view it is in.
    fn zoom_of(&self, sheet: SheetId) -> f32 {
        let zoom = self.zooms.get(&sheet).copied().unwrap_or_else(|| {
            let mode = self.view_mode_of(sheet);
            let kept = self.book.view_zoom(sheet, mode);
            f32::from(kept.unwrap_or(mode.first_zoom())) / 100.
        });
        zoom.clamp(MIN_ZOOM, MAX_ZOOM)
    }

    /// Draws the sheet's cells `zoom` times their natural size, between a
    /// tenth and four times, keeping the top-left cell where it is.
    pub fn set_zoom(&mut self, zoom: f32) {
        let zoom = (zoom.clamp(MIN_ZOOM, MAX_ZOOM) * 100.).round() / 100.;
        self.zooms.insert(self.sheet, zoom);
        // Every sheet of a group takes the zoom, as in Excel.
        for sheet in self.grouped_sheets() {
            self.zooms.insert(sheet, zoom);
        }
        if zoom != self.zoom {
            self.zoom = zoom;
            self.fitted.clear();
            self.origin = self.clamp_origin(self.origin);
        }
    }

    /// Zooms in or out by a step of ten percent.
    pub fn zoom_by(&mut self, steps: i32) {
        self.set_zoom(self.zoom + 0.1 * steps as f32);
    }

    /// Width of a column nobody has resized, in pixels: eight digits of
    /// the default font and their padding, rounded up to a multiple of
    /// eight pixels, as Excel makes a new sheet's columns; or what the
    /// sheet's file says instead (see [`zcel_core::DefaultColWidth`]).
    pub fn default_col_width(&self) -> f32 {
        self.drawn_col_width(self.default_col_px(self.digit()), self.zoom)
    }

    /// [`GridState::default_col_width`] at 100 % zoom, in the pixels a
    /// digit is `digit` wide in.
    fn default_col_px(&self, digit: f32) -> f32 {
        let default = self.book.default_col_width(self.sheet);
        match (default.width, default.base) {
            (Some(width), _) => metrics::stored_to_px(width, digit),
            (None, Some(base)) => metrics::base_col_px(base, digit),
            (None, None) => metrics::default_col_px(digit),
        }
    }

    /// A column's width in pixels.
    pub fn col_width(&self, col: u32) -> f32 {
        self.book
            .col_width(self.sheet, col)
            .map_or_else(|| self.default_col_width(), |c| self.chars_to_pixels(c))
    }

    /// How wide the columns are on a screen at 100%, for a picture of
    /// cells, which is the same whatever screen it is made on.
    pub fn screen_geometry(&self) -> zcel_core::print::Geometry {
        zcel_core::print::Geometry {
            digit_px: self.page_digit,
            default_col_px: self.default_col_px(self.page_digit),
            ..zcel_core::print::Geometry::WINDOWS
        }
    }

    /// The pixels of [`GridState::col_units`] a column takes at 100 %.
    fn col_px(&self, col: u32) -> f32 {
        match self.book.col_width(self.sheet, col) {
            Some(chars) => metrics::stored_to_px(chars, self.digit()),
            None => self.default_col_px(self.digit()),
        }
    }

    /// The width column `col` would have at `zoom`.
    fn col_width_at(&self, col: u32, zoom: f32) -> f32 {
        self.drawn_col_width(self.col_px(col), zoom)
    }

    /// The logical pixels Excel gives a column at 100 %, however little
    /// that is and whatever the sheet shows.
    fn natural_col_width(&self, col: u32) -> f32 {
        self.col_px(col) / self.col_units().1
    }

    /// Resizes a column to `width` pixels. The book keeps the width in
    /// characters, so it means the same in other spreadsheets. Dragged
    /// below the minimum width, the column hides instead, keeping its
    /// width; dragged back out, it shows again. This changes the document
    /// without recording an undo step, for the steps of a drag;
    /// [`GridState::record_col_resize`] records the whole drag.
    pub fn set_col_width(&mut self, col: u32, width: f32) {
        if width < Self::min_col_width(self.zoom) {
            self.drag_shut(Axis::Cols, col, true);
            return;
        }
        self.drag_shut(Axis::Cols, col, false);
        // One drawn at the least width may be no whole pixels.
        let now = self.col_width(col);
        let (_, scale) = self.col_units();
        let whole = (width * scale).round() / scale;
        if width == now || whole == now {
            return;
        }
        let width = whole;
        let chars = (width != self.default_col_width()).then(|| self.pixels_to_chars(width));
        self.book.set_col_width(self.sheet, col, chars);
        self.resizes += 1;
        self.origin = self.clamp_origin(self.origin);
    }

    /// The column's width as the book stores it, to record before a drag.
    pub fn col_width_setting(&self, col: u32) -> Option<ColWidth> {
        self.book.col_width_setting(self.sheet, col)
    }

    /// Records a finished column resize from `before` (see
    /// [`GridState::col_width_setting`]) as one undoable step. A drag
    /// that shut the column hid it, with the width it had before.
    pub fn record_col_resize(&mut self, col: u32, before: Option<ColWidth>) {
        let now = self.col_width_setting(col);
        if !self.is_col_hidden(col) && now != before && !now.is_some_and(|w| w.fitted) {
            // Dragged back to where it was, a column keeps the width it
            // had: that of a file may be no whole pixels of this screen.
            let shown = self.col_width(col);
            self.book.put_col_width(self.sheet, col, before);
            if self.col_width(col) != shown {
                self.book.put_col_width(self.sheet, col, now);
            }
        }
        if self.col_resized_in_group(col, before) {
            return;
        }
        if self.is_col_hidden(col) {
            self.book.put_col_width(self.sheet, col, before);
            self.record_size(SizeStep::Hidden(Axis::Cols, vec![(col, false)]));
        } else if self.col_width_setting(col) != before {
            self.revision += 1;
            self.record_size(SizeStep::Col(col, before));
        }
    }

    /// Hides or shows a line being dragged shut or back out.
    fn drag_shut(&mut self, axis: Axis, line: u32, shut: bool) {
        if self.book.is_line_hidden(self.sheet, axis, line) != shut {
            self.book.set_line_hidden(self.sheet, axis, line, shut);
            self.revision += 1;
            self.origin = self.clamp_origin(self.origin);
        }
    }

    /// Fits a column to contents `width` wide as one undoable step, in the
    /// pixels of the screen at 100 %, whatever the zoom: auto-fit.
    pub fn fit_col_width(&mut self, col: u32, width: f32) {
        let before = self.col_width_setting(col);
        self.put_fitted_width(col, width);
        self.record_col_resize(col, before);
    }

    /// Sets a column to `width` as [`GridState::fit_col_width`] counts it.
    fn put_fitted_width(&mut self, col: u32, width: f32) {
        self.drag_shut(Axis::Cols, col, false);
        let digit = self.digit();
        let widest = metrics::chars_to_px(sizes::MAX_COL_CHARS, digit);
        let width = (width / self.formula_widening()).ceil().clamp(1., widest);
        let chars =
            (width != self.default_col_px(digit)).then(|| metrics::px_to_stored(width, digit));
        let fitted = chars.map(ColWidth::fitted);
        if self.col_width_setting(col) == fitted {
            return;
        }
        self.book.put_col_width(self.sheet, col, fitted);
        self.resizes += 1;
        self.origin = self.clamp_origin(self.origin);
    }

    /// How many pixels of the screen make a logical one where column
    /// widths are counted.
    pub fn col_scale(&self) -> f32 {
        self.col_units().1
    }

    pub(super) fn record_size(&mut self, size: SizeStep) {
        self.record_size_from(size, self.view());
    }

    /// Records a size or hidden-lines step made from `view`.
    fn record_size_from(&mut self, size: SizeStep, view: View) {
        self.push_change(Change {
            size: Some(size),
            ..Change::at(view)
        });
    }

    /// Puts a size back and returns the step that puts it back again.
    fn revert_size(&mut self, size: SizeStep, sheet: SheetId) -> SizeStep {
        match size {
            SizeStep::Row(row, before) => {
                let now = self.book.row_height(sheet, row);
                self.book.set_row_height(sheet, row, before);
                SizeStep::Row(row, now)
            }
            SizeStep::Col(col, before) => {
                let now = self.book.col_width_setting(sheet, col);
                self.book.put_col_width(sheet, col, before);
                SizeStep::Col(col, now)
            }
            SizeStep::Cols(cols) => SizeStep::Cols(
                cols.into_iter()
                    .map(|(col, before)| {
                        let now = self.book.col_width_setting(sheet, col);
                        self.book.put_col_width(sheet, col, before);
                        (col, now)
                    })
                    .collect(),
            ),
            SizeStep::Rows(rows, default) => {
                let rows = rows
                    .into_iter()
                    .map(|(row, before)| {
                        let now = self.book.row_height(sheet, row);
                        self.book.set_row_height(sheet, row, before);
                        (row, now)
                    })
                    .collect();
                let default = default.map(|before| {
                    let now = self.book.custom_default_row_height(sheet);
                    self.book.set_default_row_height(sheet, before);
                    now
                });
                SizeStep::Rows(rows, default)
            }
            SizeStep::Steps(steps) => {
                let mut again: Vec<SizeStep> = steps
                    .into_iter()
                    .rev()
                    .map(|step| self.revert_size(step, sheet))
                    .collect();
                again.reverse();
                SizeStep::Steps(again)
            }
            SizeStep::Hidden(axis, lines) => self.revert_hidden(axis, lines, sheet),
            SizeStep::Frozen(step) => SizeStep::Frozen(self.revert_frozen(sheet, step)),
            SizeStep::DefaultWidth(before) => {
                let now = self.book.default_col_width(sheet);
                self.book.set_default_col_width(sheet, before);
                SizeStep::DefaultWidth(now)
            }
        }
    }

    // ---- Rows ------------------------------------------------------------

    /// Pixels for a height in points: 96 to the inch, cut to whole
    /// pixels as Excel cuts them (see [`metrics::height_px`]).
    fn points_to_pixels(&self, points: f32) -> f32 {
        (metrics::height_px(points) * self.zoom)
            .round()
            .max(MIN_ROW_H)
    }

    fn pixels_to_points(&self, pixels: f32) -> f32 {
        metrics::px_to_points(pixels / self.zoom)
    }

    /// Height of a row nobody has resized on the current sheet, in pixels.
    pub fn default_row_height(&self) -> f32 {
        self.points_to_pixels(self.book.default_row_height(self.sheet))
    }

    /// A row's height in pixels, hidden or not.
    pub fn row_height(&self, row: u32) -> f32 {
        self.points_to_pixels(self.book.row_points(self.sheet, row))
    }

    /// The height row `row` would have at `zoom`.
    fn row_height_at(&self, row: u32, zoom: f32) -> f32 {
        (metrics::height_px(self.book.row_points(self.sheet, row)) * zoom)
            .round()
            .max(MIN_ROW_H)
    }

    /// The space a row takes on screen: its height, or none when hidden.
    pub fn shown_row_height(&self, row: u32) -> f32 {
        if self.is_row_hidden(row) {
            0.
        } else {
            self.row_height(row)
        }
    }

    /// The row's height as the book stores it, to record before a drag.
    pub fn row_height_setting(&self, row: u32) -> Option<RowHeight> {
        self.book.row_height(self.sheet, row)
    }

    /// Resizes a row to `height` pixels, as someone dragging its edge
    /// does: the height is kept even when its text changes. The book
    /// keeps the height in points. Dragged below the minimum height, the
    /// row hides instead, keeping its height; dragged back out, it shows
    /// again. This changes the document without recording an undo step,
    /// for the steps of a drag; [`GridState::record_row_resize`] records
    /// the whole drag.
    pub fn set_row_height(&mut self, row: u32, height: f32) {
        if height < MIN_ROW_H {
            self.drag_shut(Axis::Rows, row, true);
            return;
        }
        self.drag_shut(Axis::Rows, row, false);
        let height = height.round();
        let setting = Some(RowHeight::custom(self.pixels_to_points(height)));
        if self.row_height_setting(row) == setting {
            return;
        }
        self.book.set_row_height(self.sheet, row, setting);
        self.resizes += 1;
        self.origin = self.clamp_origin(self.origin);
    }

    /// Records a finished row resize from `before` (see
    /// [`GridState::row_height_setting`]) as one undoable step. A drag
    /// that shut the row hid it, with the height it had before.
    pub fn record_row_resize(&mut self, row: u32, before: Option<RowHeight>) {
        if self.row_resized_in_group(row, before) {
            return;
        }
        if self.is_row_hidden(row) {
            self.book.set_row_height(self.sheet, row, before);
            self.record_size(SizeStep::Hidden(Axis::Rows, vec![(row, false)]));
        } else if self.row_height_setting(row) != before {
            self.revision += 1;
            self.record_size(SizeStep::Row(row, before));
        }
    }

    /// Fits a row to its contents as one undoable step: `content` is the
    /// height its wrapped text needs, in pixels, if any. The row takes
    /// the default height otherwise, and is fitted again as its text
    /// changes.
    pub fn fit_row_height(&mut self, row: u32, content: Option<f32>) {
        let before = self.row_height_setting(row);
        let setting = self.fitted_setting(self.default_row_height(), content);
        if before == setting {
            return;
        }
        self.book.set_row_height(self.sheet, row, setting);
        self.measure_rows_again([row]);
        self.revision += 1;
        self.origin = self.clamp_origin(self.origin);
        self.record_size(SizeStep::Row(row, before));
    }

    /// The user asked to fit these rows of the current sheet: they are
    /// measured, though nothing in them changed.
    pub(super) fn measure_rows_again(&mut self, rows: impl IntoIterator<Item = u32>) {
        let settled = self.settled.entry(self.sheet).or_default();
        settled.asked.extend(rows);
    }

    /// What of a cell its row was fitted to, at any zoom: `tall` when it is
    /// turned text. Filling a cell, giving it borders or unlocking it fits
    /// no row in Excel, and the width of its column matters to lines that
    /// break at it.
    fn row_holds(
        &self,
        at: CellRef,
        value: &CellValue,
        style: &CellStyle,
        tall: Option<&Tall>,
    ) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        at.col.hash(&mut hasher);
        match (value, tall) {
            (_, Some(tall)) => tall.now.text.hash(&mut hasher),
            (CellValue::Text(text), None) => text.hash(&mut hasher),
            _ => {}
        }
        if let Some(runs) = self.book.rich_text(self.sheet, at) {
            format!("{:?}", runs.runs).hash(&mut hasher);
        }
        let plain = CellStyle::default();
        CellStyle {
            fill: plain.fill,
            fill_pattern: plain.fill_pattern,
            fill_background: plain.fill_background,
            gradient: plain.gradient,
            unlocked: plain.unlocked,
            formula_hidden: plain.formula_hidden,
            borders: plain.borders,
            named_style: plain.named_style,
            ..*style
        }
        .hash(&mut hasher);
        if style.wraps() {
            let width = self.book.col_width(self.sheet, at.col);
            let width = width.or(self.book.default_col_width(self.sheet).width);
            width.map(f32::to_bits).hash(&mut hasher);
        }
        let default = self.book.default_row_height(self.sheet);
        default.to_bits().hash(&mut hasher);
        hasher.finish()
    }

    /// The height a cell's contents need, if they need more than a line of
    /// the default font: wrapped text measured at the cell's width
    /// (`measure` is given `None` for it), or any value in a font size of
    /// its own measured as one unwrapped line.
    pub fn content_height(
        value: &CellValue,
        style: &CellStyle,
        mut measure: impl FnMut(&str, Option<f32>) -> f32,
    ) -> Option<f32> {
        match value {
            CellValue::Text(text) if style.wraps() => Some(measure(text, None)),
            _ if style.font_size.is_some() => Some(measure("X", Some(UNWRAPPED_WIDTH))),
            _ => None,
        }
    }

    /// The height to store for a row whose wrapped text needs `content`
    /// pixels: none when the default height holds it.
    fn fitted_setting(&self, default: f32, content: Option<f32>) -> Option<RowHeight> {
        let height = content?
            .round()
            .min(self.points_to_pixels(sizes::MAX_FITTED_POINTS));
        (height > default).then(|| RowHeight::fitted(self.pixels_to_points(height)))
    }

    /// Fits the rows of the current sheet to the text that wraps in them
    /// and to text in a font size of its own, unless someone set their
    /// height. `measure` gives the height in pixels that a cell's text
    /// takes wrapped in a cell of the given style and width. Rows fitted
    /// earlier that no longer need it go back to the default height. A
    /// height the file has fitted stays until something in its row changes.
    /// Nothing happens when the sheet has not changed since the last fit,
    /// so this is cheap to call every frame. Fitting does not change the
    /// document as far as undo and saving are concerned: it is how the
    /// sheet is shown.
    #[cfg(test)]
    pub fn fit_wrapped_rows(&mut self, measure: impl FnMut(&str, &CellStyle, f32) -> f32) {
        self.fit_rows(measure, |_, _, _| None, |_, _, _, _| 0.);
    }

    /// `GridState::fit_wrapped_rows` (built for tests), measuring a cell of rich text with
    /// `rich`: given its runs, the cell's style and the width it wraps at
    /// (`None` when it does not wrap), the height its lines take, each as
    /// tall as its tallest run. Cells whose runs set a size or are raised
    /// or lowered are fitted even when they do not wrap. `rich` may answer
    /// `None` to have the cell measured as plain text.
    ///
    /// `turned` gives the height in points of turned and stacked text
    /// from what the cell shows, its runs if it has any, its style and
    /// its width. A row with such text that has a height in the file it
    /// came from keeps it until something in it changes: opening a file
    /// and saving it leaves its rows as they were. As in Excel, a formula
    /// giving something longer does not fit its row again.
    pub fn fit_rows(
        &mut self,
        mut measure: impl FnMut(&str, &CellStyle, f32) -> f32,
        mut rich: impl FnMut(&RichText, &CellStyle, Option<f32>) -> Option<f32>,
        mut turned: impl FnMut(&str, Option<&RichText>, &CellStyle, f32) -> f32,
    ) {
        let key = (
            self.revision,
            self.resizes,
            self.digit().to_bits(),
            self.col_units().1.to_bits(),
            self.font_row.to_bits(),
        );
        if self.fitted.get(&self.sheet).is_some_and(|f| f.key == key) {
            return;
        }
        let previous = self.fitted.remove(&self.sheet).unwrap_or_default();
        let mut measured: HashMap<CellRef, Measured> = HashMap::new();
        let mut needed: HashMap<u32, Need> = HashMap::new();
        let mut holds: HashMap<u32, u64> = HashMap::new();
        let mut turned_rows: HashSet<u32> = HashSet::new();
        // Turned text is measured last, and only where its row is fitted.
        let mut talls: HashMap<u32, Vec<Tall>> = HashMap::new();
        // Only cells whose style wraps text or sets a font size can need
        // more than a line, and the book knows where those are without
        // reading every cell.
        let mut ranges = self.book.tall_style_ranges(self.sheet);
        ranges.extend(
            self.book
                .tall_rich_cells(self.sheet)
                .into_iter()
                .map(CellRange::single),
        );
        let mut seen: HashSet<CellRef> = HashSet::new();
        for range in ranges {
            let cells: Box<dyn Iterator<Item = (CellRef, &CellValue)>> = if range.is_single() {
                Box::new(
                    self.value(range.start)
                        .map(|value| (range.start, value))
                        .into_iter(),
                )
            } else {
                Box::new(self.book.values_in(self.sheet, range))
            };
            for (at, value) in cells {
                if self.merge_at(at).is_some() || !seen.insert(at) {
                    continue;
                }
                let style = self.style_at(at);
                if style.turn() != Rotation::None {
                    turned_rows.insert(at.row);
                }
                if self.row_height_setting(at.row).is_some_and(|h| h.custom) {
                    continue;
                }
                let tall = fits_turned(value, &style).then(|| self.turned_cell(at, &style));
                // Added up, as the cells come in no order of their own.
                let row = holds.entry(at.row).or_insert(0);
                *row = row.wrapping_add(self.row_holds(at, value, &style, tall.as_ref()));
                if let Some(tall) = tall {
                    needed.entry(at.row).or_default();
                    talls.entry(at.row).or_default().push(tall);
                    continue;
                }
                let col_width = self.col_width(at.col) - CELL_CHROME;
                if let Some(runs) = self.book.rich_text(self.sheet, at)
                    && (style.wraps() || runs.has_tall_runs())
                {
                    let width = style.wraps().then_some(col_width);
                    // Runs of their own size are part of what is measured.
                    let text = format!("{:?}", runs.runs);
                    let now = Measured::of(&text, &style, width.unwrap_or(UNWRAPPED_WIDTH));
                    let height = match previous.measured.get(&at) {
                        Some(before) if before.same(&now) => Some(before.height),
                        _ => rich(runs, &style, width),
                    };
                    if let Some(height) = height {
                        measured.insert(at, Measured { height, ..now });
                        needed.entry(at.row).or_default().pixels(height);
                        continue;
                    }
                }
                let Some(height) = Self::content_height(value, &style, |text, width| {
                    let width = width.unwrap_or(col_width);
                    // Measuring shapes the text, which is the slow part:
                    // a cell measured before is measured again only when
                    // its text, style or width has changed.
                    let now = Measured::of(text, &style, width);
                    let height = match previous.measured.get(&at) {
                        Some(before) if before.same(&now) => before.height,
                        _ => measure(text, &style, width),
                    };
                    measured.insert(at, Measured { height, ..now });
                    height
                }) else {
                    continue;
                };
                needed.entry(at.row).or_default().pixels(height);
            }
        }
        let default = self.default_row_height();
        for row in previous.rows {
            if !needed.contains_key(&row) && self.row_height_setting(row).is_some_and(|h| !h.custom)
            {
                self.book.set_row_height(self.sheet, row, None);
            }
        }
        let mut rows: Vec<u32> = needed.keys().copied().collect();
        rows.sort_unstable();
        let mut settled = self.settled.remove(&self.sheet).unwrap_or_default();
        // A sheet not shown before has the heights of its file.
        let first = !std::mem::replace(&mut settled.shown, true);
        for &row in &rows {
            let (now, holds) = (self.row_height_setting(row), holds[&row]);
            let known = match settled.asked.contains(&row) {
                true => None,
                false if first && now.is_some() => Some(now),
                false => settled.height(row, holds, now),
            };
            let talls = talls.remove(&row).unwrap_or_default();
            let setting = known.unwrap_or_else(|| {
                let mut need = needed.get(&row).copied().unwrap_or_default();
                for tall in talls {
                    let height = match previous.measured.get(&tall.at) {
                        Some(before) if before.same(&tall.now) => before.height,
                        _ => {
                            let runs = self.book.rich_text(self.sheet, tall.at);
                            let runs = runs.filter(|_| !self.show_formulas());
                            let col = self.col_width(tall.at.col);
                            turned(&tall.text, runs, &tall.style, col)
                        }
                    };
                    measured.insert(tall.at, Measured { height, ..tall.now });
                    need.points(height, self.points_to_pixels(height));
                }
                match need {
                    // Turned text says its height in points, as Excel has it.
                    Need {
                        pixels,
                        points: Some(points),
                    } => (pixels > default)
                        .then(|| RowHeight::fitted(points.min(sizes::MAX_FITTED_POINTS))),
                    Need { pixels, .. } => self.fitted_setting(default, Some(pixels)),
                }
            });
            if now != setting {
                self.book.set_row_height(self.sheet, row, setting);
            }
            settled.settle(row, holds, setting);
        }
        settled.asked.clear();
        self.settled.insert(self.sheet, settled);
        self.fitted.insert(
            self.sheet,
            Fitted {
                key,
                rows,
                measured,
                turned: turned_rows,
            },
        );
        self.origin = self.clamp_origin(self.origin);
    }

    /// What decides the height of a cell of turned text: what it shows,
    /// or for a formula what was typed, so that a new result does not fit
    /// the row again; and its column's width when its text wraps.
    fn turned_cell(&self, at: CellRef, style: &CellStyle) -> Tall {
        let typed = || self.input(at).unwrap_or_default().into_owned();
        let text = if self.show_formulas() {
            typed()
        } else {
            self.display(at).unwrap_or_default()
        };
        let mut seen = if self.book.is_formula(self.sheet, at) {
            let format = self.format_at(at);
            format!("{}\n{}", typed(), format.map_or("", |f| f.code()))
        } else {
            text.clone()
        };
        if let Some(runs) = self.book.rich_text(self.sheet, at) {
            seen.push_str(&format!("{:?}", runs.runs));
        }
        let width = if style.wraps() {
            self.col_width(at.col)
        } else {
            0.
        };
        Tall {
            at,
            text,
            style: *style,
            now: Measured::of(&seen, style, width),
        }
    }

    /// Whether `row` has turned or stacked text, as the rows were last
    /// fitted.
    pub fn row_turns(&self, row: u32) -> bool {
        self.fitted
            .get(&self.sheet)
            .is_some_and(|f| f.turned.contains(&row))
    }

    /// Top edge of `row` on screen, relative to the cell area, in pixels.
    /// Frozen rows come first, then the scrolling ones from the origin;
    /// scrolling rows above the origin are hidden behind the frozen ones.
    pub fn row_offset(&self, row: u32) -> f32 {
        if row < self.frozen().rows {
            self.row_span(0, row)
        } else {
            self.frozen_height()
                + self.origin_lead(Axis::Rows)
                + self.row_span(self.origin.row, row)
        }
    }

    /// Bottom edge of `row` on screen, relative to the cell area.
    pub fn row_bottom(&self, row: u32) -> f32 {
        self.row_offset(row) + self.shown_row_height(row)
    }

    /// Height of the rows from `from` up to `to` on screen, in pixels
    /// (negative when `to` is above `from`). Hidden rows take no space.
    pub fn row_span(&self, from: u32, to: u32) -> f32 {
        let (lo, hi, sign) = if to >= from {
            (from, to, 1.)
        } else {
            (to, from, -1.)
        };
        let default = self.default_row_height();
        let shown = hi - lo - self.book.hidden_rows_in(self.sheet, lo..hi);
        let custom: f32 = self
            .book
            .row_heights_in(self.sheet, lo..hi)
            .filter(|(row, _)| !self.is_row_hidden(*row))
            .map(|(_, h)| self.points_to_pixels(h.points) - default)
            .sum();
        // In Page Layout view the pages' margins and gaps lie between.
        sign * (shown as f32 * default + custom + self.page_leads(Axis::Rows, lo, hi))
    }

    /// Scrolling rows from the origin that fit fully below the frozen
    /// ones (at least one), hidden rows skipped.
    pub fn visible_rows(&self) -> u32 {
        let room = self.scroll_height();
        let mut count = 0;
        let mut row = self.book.step_visible_rows(self.sheet, self.origin.row, 0);
        let mut height = self.page_own_lead(Axis::Rows, row);
        loop {
            height += self.row_height(row);
            if height > room {
                break;
            }
            count += 1;
            let next = self.book.step_visible_rows(self.sheet, row, 1);
            if next == row {
                break;
            }
            height += self.page_leads(Axis::Rows, row, next);
            row = next;
        }
        count.max(1)
    }

    /// The topmost scrolling origin row that still shows `row` fully.
    fn topmost_origin_showing(&self, row: u32) -> u32 {
        let (first, room) = (self.frozen().rows, self.scroll_height());
        let mut start = self.book.step_visible_rows(self.sheet, row, 0);
        let mut height = self.row_height(start);
        while start > first {
            let above = self.book.step_visible_rows(self.sheet, start, -1);
            // A page's margin and the gap before it come with its rows.
            let grown = height + self.row_height(above) + self.page_leads(Axis::Rows, above, start);
            let lead = self.page_own_lead(Axis::Rows, above);
            if above == start || above < first || grown + lead > room {
                break;
            }
            start = above;
            height = grown;
        }
        start
    }

    /// Left edge of `col` on screen, relative to the cell area, in pixels.
    /// Frozen columns come first, then the scrolling ones from the origin;
    /// scrolling columns left of the origin are hidden behind the frozen
    /// ones, at offsets less than [`GridState::frozen_width`].
    pub fn col_offset(&self, col: u32) -> f32 {
        if col < self.frozen().cols {
            self.col_span(0, col)
        } else {
            self.frozen_width() + self.origin_lead(Axis::Cols) + self.col_span(self.origin.col, col)
        }
    }

    /// Right edge of `col` on screen, relative to the cell area.
    pub fn col_right(&self, col: u32) -> f32 {
        self.col_offset(col) + self.shown_col_width(col)
    }

    /// Width of the columns from `from` up to `to`, in pixels (negative
    /// when `to` is left of `from`). Hidden columns take no space.
    pub fn col_span(&self, from: u32, to: u32) -> f32 {
        let (lo, hi, sign) = if to >= from {
            (from, to, 1.)
        } else {
            (to, from, -1.)
        };
        let default = self.default_col_width();
        let shown = hi - lo - self.book.hidden_cols_in(self.sheet, lo..hi);
        let custom: f32 = self
            .book
            .col_widths_in(self.sheet, lo..hi)
            .filter(|(c, _)| !self.is_col_hidden(*c))
            .map(|(_, chars)| self.chars_to_pixels(chars) - default)
            .sum();
        sign * (shown as f32 * default + custom + self.page_leads(Axis::Cols, lo, hi))
    }

    /// Scrolling columns from the origin that fit fully beside the frozen
    /// ones (at least one), hidden columns skipped.
    pub fn visible_cols(&self) -> u32 {
        let room = self.scroll_width();
        let mut count = 0;
        let mut col = self.book.step_visible_cols(self.sheet, self.origin.col, 0);
        let mut width = self.page_own_lead(Axis::Cols, col);
        loop {
            width += self.col_width(col);
            if width > room {
                break;
            }
            count += 1;
            let next = self.book.step_visible_cols(self.sheet, col, 1);
            if next == col {
                break;
            }
            width += self.page_leads(Axis::Cols, col, next);
            col = next;
        }
        count.max(1)
    }

    /// The leftmost scrolling origin column that still shows `col` fully.
    fn leftmost_origin_showing(&self, col: u32) -> u32 {
        let (first, room) = (self.frozen().cols, self.scroll_width());
        let mut start = self.book.step_visible_cols(self.sheet, col, 0);
        let mut width = self.col_width(start);
        while start > first {
            let before = self.book.step_visible_cols(self.sheet, start, -1);
            let grown = width + self.col_width(before) + self.page_leads(Axis::Cols, before, start);
            let lead = self.page_own_lead(Axis::Cols, before);
            if before == start || before < first || grown + lead > room {
                break;
            }
            start = before;
            width = grown;
        }
        start
    }

    /// Clicking a column header: select whole columns.
    pub fn select_columns(&mut self, col: u32, extend: bool) {
        if !self.commit() {
            return;
        }
        let extend = self.extends(extend);
        // A Ctrl+drag along the headers that began on a selected one.
        if extend && self.drag_removal_to(CellRef::new(MAX_ROWS - 1, col)) {
            return;
        }
        let kept = if extend {
            Some(self.held_areas())
        } else {
            self.areas_before_move()
        };
        if extend {
            self.anchor.row = 0;
        } else {
            self.anchor = CellRef::new(0, col);
            self.active = self.unmerged_from(CellRef::new(self.top_left_visible().row, col), true);
        }
        self.extent = CellRef::new(MAX_ROWS - 1, col);
        if let Some(kept) = kept {
            self.keep_areas(kept);
        }
        self.tab_origin = None;
        self.reveal(None, Some(col));
    }

    /// Clicking a row header: select whole rows.
    pub fn select_rows(&mut self, row: u32, extend: bool) {
        if !self.commit() {
            return;
        }
        let extend = self.extends(extend);
        if extend && self.drag_removal_to(CellRef::new(row, MAX_COLS - 1)) {
            return;
        }
        let kept = if extend {
            Some(self.held_areas())
        } else {
            self.areas_before_move()
        };
        if extend {
            self.anchor.col = 0;
        } else {
            self.anchor = CellRef::new(row, 0);
            self.active = self.unmerged_from(CellRef::new(row, self.top_left_visible().col), false);
        }
        self.extent = CellRef::new(row, MAX_COLS - 1);
        if let Some(kept) = kept {
            self.keep_areas(kept);
        }
        self.tab_origin = None;
        self.reveal(Some(row), None);
    }

    /// Whether whole columns (`true`, `false`) or whole rows (`false`, `true`)
    /// are selected, for naming the selection.
    pub fn whole_lines(&self) -> (bool, bool) {
        let r = self.selection();
        (
            r.start.row == 0 && r.end.row == MAX_ROWS - 1,
            r.start.col == 0 && r.end.col == MAX_COLS - 1,
        )
    }

    // ---- Selection -------------------------------------------------------

    /// Selects `cell` (all of it, if merged), or extends the selection to it.
    pub fn select(&mut self, cell: CellRef, extend: bool) {
        if !self.commit() {
            self.refused(Resume::Select(cell, extend));
            return;
        }
        let extend = self.extends(extend);
        let previous = self.extent;
        // A selection made anew drops the other areas, but in Shift+F8's
        // mode; one extended keeps them.
        let kept = if extend {
            None
        } else {
            self.areas_before_move()
        };
        self.extent = cell;
        self.drawing = None;
        if !extend {
            let anchor = self.merge_anchor(cell);
            self.active = anchor;
            self.anchor = anchor;
            self.extent = anchor;
        }
        if let Some(kept) = kept {
            self.keep_areas(kept);
        }
        self.tab_origin = None;
        self.reveal_moved(cell, previous);
    }

    /// Scrolls to `cell` along the axes on which it differs from `previous`,
    /// so extending a whole-column selection sideways does not jump to its
    /// last row.
    fn reveal_moved(&mut self, cell: CellRef, previous: CellRef) {
        self.reveal(
            (cell.row != previous.row).then_some(cell.row),
            (cell.col != previous.col).then_some(cell.col),
        );
    }

    /// Mouse press on a cell. While typing a formula where a reference fits,
    /// this inserts (or with Shift, extends) a reference instead of selecting.
    pub fn click(&mut self, cell: CellRef, extend: bool) {
        if self.editor.is_none() && !self.selectable(cell) {
            return;
        }
        let in_style = self.style_writer();
        if let Some(editor) = &mut self.editor
            && (editor.point.is_some() || editor.wants_reference())
        {
            // A PivotTable's value is read by what it is, wherever a
            // refresh puts it.
            if self.pivot_formulas
                && !extend
                && let Some(formula) = self.book.pivot_formula_at(self.sheet, cell, editor.home.0)
            {
                let formula = self.formula_locale.localize(&formula);
                let formula = in_style(&formula, editor.home.1);
                editor.point_with(cell, cell, self.sheet, &formula);
                return;
            }
            let anchor = match editor.point {
                Some(p) if extend && p.sheet == self.sheet => p.anchor,
                _ => cell,
            };
            let away = (editor.home.0 != self.sheet)
                .then(|| (self.sheet, self.book.sheet_name(self.sheet)));
            editor.point_at(anchor, cell, away, in_style);
            return;
        }
        // In Shift+F8's mode a click adds an area, as Ctrl+click does.
        if self.adding_to_selection() && !extend {
            self.add_area(cell);
            return;
        }
        self.select(cell, extend);
    }

    /// Mouse drag: extend the selection, or the pointed-at reference, to
    /// `cell`. Returns whether anything changed.
    pub fn drag_to(&mut self, cell: CellRef) -> bool {
        let in_style = self.style_writer();
        if let Some(editor) = &mut self.editor {
            return match editor.point {
                Some(p) if p.extent != cell && p.sheet == self.sheet => {
                    let away = (editor.home.0 != self.sheet)
                        .then(|| (self.sheet, self.book.sheet_name(self.sheet)));
                    editor.point_at(p.anchor, cell, away, in_style);
                    self.scroll_into_view(cell);
                    true
                }
                _ => false,
            };
        }
        if self.drag_removal_to(cell) {
            self.scroll_into_view(cell);
            return true;
        }
        if self.extent == cell {
            return false;
        }
        let previous = self.extent;
        self.extent = cell;
        self.reveal_moved(cell, previous);
        true
    }

    /// Cmd/Ctrl+A: every cell, or the whole entry while editing.
    pub fn select_all(&mut self) {
        if self.editor.is_some() {
            self.edit_text(TextBuffer::select_all);
            return;
        }
        self.drop_areas();
        self.anchor = CellRef::new(0, 0);
        self.extent = CellRef::new(MAX_ROWS - 1, MAX_COLS - 1);
    }

    // ---- Keyboard navigation --------------------------------------------

    /// Arrow keys. While typing a formula they point at a reference; in
    /// Edit mode left/right move the caret; otherwise they commit and move.
    pub fn arrow(&mut self, dir: Direction, extend: bool) {
        if self.jump_from_end(dir, extend) {
            return;
        }
        let extend = self.extends(extend);
        let before = (self.anchor, self.extent, self.active, self.origin);
        let nudging = self.drawing.is_some() && self.editor.is_none();
        self.arrow_unchecked(dir, extend);
        if nudging || self.editor.is_some() || self.select_limit().is_none() {
            return;
        }
        // A protected sheet that keeps the selection off some cells moves
        // it as Excel does then: from one selectable cell to the next, a
        // row at a time for Left and Right, a column at a time for Up and
        // Down, and Shift extends nothing.
        (self.anchor, self.extent, self.active, self.origin) = before;
        if !extend {
            let forward = matches!(dir, Direction::Right | Direction::Down);
            let by_rows = matches!(dir, Direction::Left | Direction::Right);
            self.limited_step(forward, by_rows);
        }
    }

    fn arrow_unchecked(&mut self, dir: Direction, extend: bool) {
        let (dr, dc) = dir.delta();
        // The arrows walk the parts of a chart that is selected, and from a
        // shape of a diagram to the next.
        if self.editor.is_none() && (self.walk_chart_part(dir) || self.walk_diagram_node(dir)) {
            return;
        }
        // A chart sheet has no cell to go to or point at.
        if self.on_chart_sheet() && !self.is_editing_in_place() {
            return;
        }
        // A selected drawing is what the arrows move, a pixel a press.
        if self.drawing.is_some() && self.editor.is_none() {
            self.nudge_drawing(dc as f32, dr as f32);
            return;
        }
        let in_style = self.style_writer();
        if let Some(editor) = &mut self.editor {
            if editor.kind == EditKind::Enter
                && (editor.point.is_some() || editor.wants_reference())
            {
                let p = editor
                    .point
                    .filter(|p| p.sheet == self.sheet)
                    .unwrap_or(Point {
                        start: 0,
                        end: 0,
                        anchor: self.active,
                        extent: self.active,
                        sheet: self.sheet,
                    });
                let extent = p.extent.offset(dr, dc);
                let anchor = if extend { p.anchor } else { extent };
                // A PivotTable's value come to is written as one clicked.
                if self.pivot_formulas
                    && !extend
                    && let Some(formula) =
                        self.book
                            .pivot_formula_at(self.sheet, extent, editor.home.0)
                {
                    let formula = self.formula_locale.localize(&formula);
                    let formula = in_style(&formula, editor.home.1);
                    editor.point_with(extent, extent, self.sheet, &formula);
                } else {
                    let away = (editor.home.0 != self.sheet)
                        .then(|| (self.sheet, self.book.sheet_name(self.sheet)));
                    editor.point_at(anchor, extent, away, in_style);
                }
                self.scroll_into_view(extent);
                return;
            }
            if editor.kind == EditKind::Edit {
                editor.point = None;
                let moved = match (dir, extend) {
                    (Direction::Left, false) => {
                        editor.buffer.move_left();
                        true
                    }
                    (Direction::Right, false) => {
                        editor.buffer.move_right();
                        true
                    }
                    (Direction::Left, true) => {
                        editor.buffer.select_left();
                        true
                    }
                    (Direction::Right, true) => {
                        editor.buffer.select_right();
                        true
                    }
                    // Up and down move between the lines of a multi-line
                    // entry; past its first or last line they commit and
                    // move on, or with Shift select to the text's edge.
                    (Direction::Up | Direction::Down, _) => {
                        let up = dir == Direction::Up;
                        let moved = editor.buffer.move_line(up, extend);
                        if !moved && extend {
                            editor.buffer.move_to_edge(!up, true);
                        }
                        moved || extend
                    }
                };
                if moved {
                    return;
                }
            }
        }
        let to = if extend {
            self.extend_step(dr, dc)
        } else {
            self.step_out(self.active, dr, dc)
        };
        self.select(to, extend);
    }

    /// `line` itself when visible, otherwise the nearest visible line
    /// after it, or before it when `back` (or whichever exists).
    fn nearest_visible(&self, axis: Axis, line: u32, back: bool) -> u32 {
        let on = self.book.step_visible(self.sheet, axis, line, 0);
        if back && on > line {
            self.book.step_visible(self.sheet, axis, on, -1)
        } else {
            on
        }
    }

    /// `from` moved by `rows` rows and `cols` columns, skipping hidden
    /// ones (a move of zero stays put, hidden or not).
    fn step(&self, from: CellRef, rows: i64, cols: i64) -> CellRef {
        let mut to = from;
        if rows != 0 {
            to.row = self.book.step_visible_rows(self.sheet, from.row, rows);
        }
        if cols != 0 {
            to.col = self.book.step_visible_cols(self.sheet, from.col, cols);
        }
        to
    }

    /// Cmd/Ctrl + arrow: jump to the edge of the current data region.
    pub fn jump(&mut self, dir: Direction, extend: bool) {
        if self.is_editing_in_place() || !self.commit() {
            return;
        }
        // Where only some cells may be selected, Excel's Ctrl+arrows stay.
        if self.select_limit().is_some() {
            return;
        }
        let extend = self.extends(extend);
        let from = if extend { self.extent } else { self.active };
        let mut to = self.book.jump(self.sheet, from, dir);
        // Landing on a hidden line, settle on the nearest visible one in
        // the direction of travel.
        let back = matches!(dir, Direction::Up | Direction::Left);
        to.row = self.nearest_visible(Axis::Rows, to.row, back);
        to.col = self.nearest_visible(Axis::Cols, to.col, back);
        self.select(to, extend);
    }

    /// Page Up / Page Down: move the view and the selection by one screen.
    pub fn page(&mut self, down: bool, extend: bool) {
        if self.is_editing_in_place() || self.select_limit().is_some() {
            return;
        }
        let rows = i64::from(self.visible_rows()) * if down { 1 } else { -1 };
        self.origin = self.clamp_origin(self.step(self.origin, rows, 0));
        let extend = self.extends(extend);
        let from = if extend { self.extent } else { self.active };
        self.select(self.step(from, rows, 0), extend);
    }

    /// Home: caret to the start of its line while editing, otherwise
    /// column A of this row.
    pub fn home(&mut self, extend: bool) {
        match &mut self.editor {
            Some(e) if e.kind == EditKind::Edit => {
                if extend {
                    e.buffer.select_home();
                } else {
                    e.buffer.move_home();
                }
                e.point = None;
            }
            _ => {
                if self.leave_end_mode() {
                    self.go_end(extend);
                    return;
                }
                if self.select_limit().is_some() {
                    self.limited_home();
                    return;
                }
                let extend = self.extends(extend);
                let from = if extend { self.extent } else { self.active };
                self.select(CellRef::new(from.row, 0), extend);
            }
        }
    }

    /// End: caret to the end of its line while editing; on the grid it
    /// turns End mode on, in which the next arrow jumps, or off again.
    pub fn end(&mut self, extend: bool) {
        if self.editor.is_none() && !cfg!(target_os = "macos") {
            self.toggle_end_mode();
        }
        if let Some(e) = &mut self.editor
            && e.kind == EditKind::Edit
        {
            if extend {
                e.buffer.select_end();
            } else {
                e.buffer.move_end();
            }
            e.point = None;
        }
    }

    /// Cmd+Left/Right on macOS while editing in place: the caret to the
    /// start or end of its line, or with Shift selecting to it.
    pub fn line_edge(&mut self, end: bool, extend: bool) {
        self.edit_text(|b| match (end, extend) {
            (false, false) => b.move_home(),
            (true, false) => b.move_end(),
            (false, true) => b.select_home(),
            (true, true) => b.select_end(),
        });
    }

    /// Alt+Left/Right (Ctrl elsewhere) while editing: the caret by a word.
    pub fn word_step(&mut self, forward: bool, extend: bool) {
        self.edit_text(|b| b.move_word(forward, extend));
    }

    /// Alt+Backspace (Ctrl elsewhere) while editing: deletes the word
    /// before the caret. Does nothing outside an edit.
    pub fn delete_word_back(&mut self) {
        self.edit_text(TextBuffer::delete_word_back);
        // On the grid Ctrl+Backspace shows the active cell.
        if self.editor.is_none() {
            self.scroll_into_view(self.active);
        }
    }

    /// Alt+Enter: a line break in the entry, starting one if none is in
    /// progress.
    pub fn insert_newline(&mut self) {
        self.type_text("\n");
    }

    /// A mouse press in the entry's text: puts the caret at byte `pos`,
    /// or with Shift extends the selection to it. The edit goes on in
    /// Edit mode, so the arrow keys then move the caret.
    pub fn place_caret(&mut self, pos: usize, extend: bool) {
        if let Some(e) = &mut self.editor {
            e.kind = EditKind::Edit;
            e.point = None;
            e.buffer.move_to(pos, extend);
        }
    }

    /// A double-click in the entry's text: selects the word at `pos`.
    pub fn select_word_at(&mut self, pos: usize) {
        if let Some(e) = &mut self.editor {
            e.kind = EditKind::Edit;
            e.point = None;
            e.buffer.select_word_at(pos);
        }
    }

    /// Whether a click or arrow key would point at a reference: an entry
    /// is in progress and one is being pointed at, or the caret is where
    /// a formula takes one.
    pub fn editing_points(&self) -> bool {
        self.editor
            .as_ref()
            .is_some_and(|e| e.point.is_some() || e.wants_reference())
    }

    /// Edits the entry's text with `f`, if one is in progress. A
    /// reference being pointed at is left as typed.
    pub fn edit_text(&mut self, f: impl FnOnce(&mut TextBuffer)) {
        if let Some(e) = &mut self.editor {
            f(&mut e.buffer);
            e.point = None;
        }
    }

    /// Cmd/Ctrl + Home: go to A1, or with frozen panes to the first cell
    /// that scrolls, scrolling back to the start.
    pub fn go_home(&mut self) {
        if self.is_editing_in_place() {
            return;
        }
        if self.select_limit().is_some() {
            self.limited_home();
        } else {
            self.select(self.frozen().split(), false);
        }
    }

    /// Enter / Shift+Enter: commit, then move down / up.
    pub fn confirm(&mut self, forward: bool) {
        if self.editor.is_none() && self.enter_diagram() {
            return;
        }
        if self.leave_end_mode() {
            self.end_of_row();
            return;
        }
        if !self.commit() {
            self.refused(Resume::Confirm(forward));
            return;
        }
        if self.select_limit().is_some() {
            self.limited_step(forward, false);
            return;
        }
        if !self.selection_is_cell() || self.several_areas() {
            self.cycle_in_selection(forward, true);
        } else if let (true, Some(col)) = (forward, self.tab_origin) {
            let row = self.selection().end.row;
            self.select(self.step(CellRef::new(row, col), 1, 0), false);
        } else {
            self.select(
                self.step_out(self.active, if forward { 1 } else { -1 }, 0),
                false,
            );
        }
    }

    /// Tab / Shift+Tab: commit, then move right / left.
    pub fn tab(&mut self, forward: bool) {
        if !self.commit() {
            self.refused(Resume::Tab(forward));
            return;
        }
        if self.next_drawing(forward) {
            return;
        }
        if self.select_limit().is_some() {
            self.limited_step(forward, true);
            return;
        }
        if !self.selection_is_cell() || self.several_areas() {
            self.cycle_in_selection(forward, false);
            return;
        }
        let origin = match (forward, self.tab_origin) {
            (true, None) => Some(self.active.col),
            (_, origin) => origin,
        };
        // From a table's last cell, Tab adds a row and goes to its start.
        if forward && self.tab_into_new_row() {
            self.tab_origin = origin;
            return;
        }
        self.select(
            self.step_out(self.active, 0, if forward { 1 } else { -1 }),
            false,
        );
        self.tab_origin = origin;
    }

    /// Moves the active cell within a multi-cell selection without changing it,
    /// wrapping at the edges like data entry in a selected block, and
    /// passing over the cells of merged cells other than their anchors.
    fn cycle_in_selection(&mut self, forward: bool, down: bool) {
        loop {
            self.cycle_once(forward, down);
            if self.merge_anchor(self.active) == self.active {
                break;
            }
        }
        self.scroll_into_view(self.active);
    }

    fn cycle_once(&mut self, forward: bool, down: bool) {
        let r = self.selection();
        let (rows, cols) = (u64::from(r.rows()), u64::from(r.cols()));
        let total = rows * cols;
        let (row, col) = (
            u64::from(self.active.row - r.start.row),
            u64::from(self.active.col - r.start.col),
        );
        // Linear index in column-major order for Enter, row-major for Tab.
        let ix = if down {
            col * rows + row
        } else {
            row * cols + col
        };
        // Past the area's end, with several selected, lies the next one.
        let leaves = if forward { ix + 1 == total } else { ix == 0 };
        if leaves && let Some(next) = self.cycle_area(forward) {
            self.active = if forward { next.start } else { next.end };
            return;
        }
        let ix = if forward {
            (ix + 1) % total
        } else {
            (ix + total - 1) % total
        };
        let (row, col) = if down {
            (ix % rows, ix / rows)
        } else {
            (ix / cols, ix % cols)
        };
        // Both fit in u32: they are offsets inside a sheet-sized range.
        self.active = CellRef::new(r.start.row + row as u32, r.start.col + col as u32);
    }

    // ---- Editing ---------------------------------------------------------

    /// Whether what is typed next is still being composed by an input
    /// method: nothing is then corrected, added or completed.
    pub fn set_composing(&mut self, composing: bool) {
        self.composing = composing;
    }

    /// Printable input: insert into the edit, or start one replacing the cell.
    pub fn type_text(&mut self, text: &str) {
        let next = text.chars().next().filter(|_| !self.composing);
        let correction = next.and_then(|next| self.correction(Some(next)));
        match &mut self.editor {
            Some(e) => {
                if !e.steps_over_percent(text) {
                    e.buffer.insert(text);
                }
                e.point = None;
            }
            None => {
                if self.refuse_entry(protection::AfterUnlock::Type(text.to_owned())) {
                    return;
                }
                let held = self.held_buffer();
                self.editor = Some(Editor::with_buffer(
                    TextBuffer::typed_over(held, text),
                    EditKind::Enter,
                    (self.sheet, self.active),
                ));
                self.scroll_into_view(self.active);
            }
        }
        // After the key, so that undo first takes the correction back.
        if let (Some((range, to)), Some(e)) = (correction, &mut self.editor) {
            e.buffer.correct(range, &to);
        }
        if !self.composing {
            self.enter_percent(text);
            self.autocomplete_from_column();
        }
    }

    /// F2: edit the active cell in place, or toggle Enter/Edit while editing.
    pub fn toggle_edit(&mut self) {
        match &mut self.editor {
            Some(e) => {
                e.kind = match e.kind {
                    EditKind::Enter => EditKind::Edit,
                    EditKind::Edit => EditKind::Enter,
                };
                e.point = None;
            }
            None => self.begin_edit(),
        }
    }

    /// What the active cell holds, as an entry begins with it. A cell of
    /// rich text is edited in its runs.
    pub(super) fn held_buffer(&self) -> TextBuffer {
        let input = self.input(self.active).unwrap_or_default();
        let text = self.shown_input(&input, self.active).into_owned();
        self.edit_buffer(&text).joining()
    }

    /// Double-click or formula bar click: edit the cell's existing content.
    pub fn begin_edit(&mut self) {
        match &mut self.editor {
            Some(e) => {
                e.kind = EditKind::Edit;
                e.point = None;
            }
            None => {
                if self.refuse_entry(protection::AfterUnlock::Edit) {
                    return;
                }
                let buffer = self.held_buffer();
                self.editor = Some(Editor::with_buffer(
                    buffer,
                    EditKind::Edit,
                    (self.sheet, self.active),
                ));
                self.scroll_into_view(self.active);
            }
        }
    }

    /// Writes the edit buffer to the active cell. Returns `false`, keeping the
    /// editor open in Edit mode, when the formula has a syntax error.
    pub fn commit(&mut self) -> bool {
        self.go_home_to_edit();
        self.correct_entry();
        let Some(text) = self.entered_input() else {
            return true;
        };
        let Some(text) = self.mended_entry(text) else {
            return false;
        };
        if self.input(self.active).unwrap_or_default() != text
            && let Err(e) = self.type_links(&text)
            && let Some(editor) = &mut self.editor
        {
            editor.kind = EditKind::Edit;
            editor.point = None;
            self.error = Some(e);
            return false;
        }
        let breaks_array = self.breaks_array(self.active, CellRange::single(self.active));
        if breaks_array && let Some(editor) = &mut self.editor {
            editor.kind = EditKind::Edit;
            editor.point = None;
            self.error = Some(PART_OF_ARRAY.into());
            return false;
        }
        // Nor does one result of a data table.
        if self.breaks_data_table(&text)
            && let Some(editor) = &mut self.editor
        {
            editor.kind = EditKind::Edit;
            editor.point = None;
            self.error = Some(zcel_core::DataTableError::PartOfDataTable.message().into());
            return false;
        }
        // A pivot table's cells are its own to fill, but for an item's
        // label, which takes a name typed over it.
        let changes = self.input(self.active).unwrap_or_default() != text;
        if changes
            && !text.starts_with('=')
            && let Some(typed) = self.entry_input()
            && let Some(renamed) = self.rename_pivot_label(&typed)
        {
            return match renamed {
                Ok(()) => {
                    self.error = None;
                    true
                }
                Err(e) => {
                    if let Some(editor) = &mut self.editor {
                        editor.kind = EditKind::Edit;
                        editor.point = None;
                    }
                    self.error = Some(e);
                    false
                }
            };
        }
        if changes
            && self
                .pivot_in_the_way(CellRange::single(self.active))
                .is_some()
            && let Some(editor) = &mut self.editor
        {
            editor.kind = EditKind::Edit;
            editor.point = None;
            self.error = Some("You can't change this part of a PivotTable".into());
            return false;
        }
        if !self.passes_validation(&text) {
            return false;
        }
        // An entry of text in runs goes in as rich text, and the cell
        // takes its first character's font.
        let rich = self.rich_commit(&text);
        let (sheet, at) = (self.sheet, self.active);
        let others = self.entered_on_others(&text);
        let quoted = self.apostrophe_typed();
        self.editor = None;
        self.error = None;
        // An entry the cell already holds still goes to the sheets
        // grouped with this one that do not.
        let differs = |sheet, text: &str| !self.holds_typed(sheet, at, text, quoted);
        let typed_changes = differs(sheet, &text) || others.iter().any(|(s, t)| differs(*s, t));
        let now_rich = self.book.rich_text(sheet, at);
        let (input, mut patch, changes) = match rich {
            Some((CellInput::Rich(r), patch)) => {
                let changes = typed_changes || now_rich != Some(&r);
                let input = CellInput::Rich(r).marked(quoted);
                (input, patch, changes)
            }
            Some((input, patch)) => (input, patch, typed_changes || now_rich.is_some()),
            None => (
                entered(text.clone(), quoted),
                StylePatch::default(),
                typed_changes,
            ),
        };
        // An entry with line breaks turns on Wrap Text, as in Excel, in
        // the same undo step.
        if changes && text.contains('\n') && !self.style_at(at).wraps() {
            patch.wrap = Some(true);
        }
        if !changes && patch.is_empty() {
            self.enter_formula_again(sheet, at, &others);
            self.entered(at, false);
            return true;
        }
        // Like other spreadsheets, editing a cell ends the copy marquee.
        self.clip = None;
        if changes {
            let refusals = self.refusal_count();
            // A list hands its format on before the entry is read in it.
            let mut typed = self.percent_fraction(sheet, at, &text);
            let formats = (!text.is_empty())
                .then(|| self.extend_format(sheet, at, &mut typed))
                .flatten();
            let input = if typed == text {
                input
            } else {
                entered(typed, quoted)
            };
            // The sheets grouped with this one take the entry too.
            let mut inputs = vec![(sheet, at, input.clone())];
            inputs.extend(others.into_iter().map(|(other, read)| {
                let input = if read == text {
                    input.clone()
                } else {
                    entered(read, quoted)
                };
                (other, at, input)
            }));
            match formats {
                // A formula took the list's look and not its number format:
                // it gives its own.
                Some(_) if !text.starts_with('=') => self.apply_inputs_with(inputs, formats),
                formats => self.apply_entry(inputs, formats),
            }
            if self.refusal_count() != refusals {
                return true;
            }
            self.entered(at, true);
        }
        if !patch.is_empty() {
            let previous = FormatLayers::capture(&self.book, sheet);
            self.book.set_style(sheet, CellRange::single(at), patch);
            if changes {
                if let Some(change) = self.undo.last_mut() {
                    let previous = FormatStep::Layers(previous);
                    change.formats.get_or_insert(previous);
                }
            } else {
                self.revision += 1;
                self.push_change(Change {
                    formats: Some(FormatStep::Layers(previous)),
                    ..Change::at(self.view())
                });
            }
        }
        if changes {
            // A table beside the cell grows over it, and a table's column
            // follows a formula, as steps of their own.
            if !self.after_table_edit(sheet, at) {
                self.extend_formulas(sheet, at);
            }
            self.link_typed_address(sheet, at, &text);
        }
        true
    }

    /// Escape: drop the edit, leaving the cell unchanged, or else clear the
    /// copy marquee.
    pub fn cancel(&mut self) {
        self.drawing = None;
        self.chart_part = None;
        self.diagram_node = None;
        self.go_home_to_edit();
        self.leave_end_mode();
        if self.editor.is_none() {
            self.clip = None;
            self.painter = None;
            self.stop_adding();
        }
        self.editor = None;
        self.error = None;
    }

    /// Returns to the sheet and cell of the entry in progress, if a
    /// formula had the view on another sheet. What was selected when the
    /// entry began still is, for Ctrl+Enter to fill and Enter to go round.
    fn go_home_to_edit(&mut self) {
        let Some((sheet, cell)) = self.editor.as_ref().map(|e| e.home) else {
            return;
        };
        if sheet == self.sheet {
            return;
        }
        self.views.insert(self.sheet, self.view());
        let mut view = self.views.get(&sheet).cloned().unwrap_or(View {
            sheet,
            active: cell,
            anchor: cell,
            extent: cell,
            areas: None,
            origin: CellRef::new(0, 0),
            split: None,
            pane: zcel_core::PaneId::BottomRight,
            drawings: Vec::new(),
        });
        if view.active != cell {
            view.active = cell;
            view.anchor = cell;
            view.extent = cell;
            view.areas = None;
        }
        self.restore(view);
    }

    /// Whether a formula being typed has the view on a sheet other than
    /// the cell's own, pointing at cells there.
    pub fn editing_away(&self) -> bool {
        self.editor.as_ref().is_some_and(|e| e.home.0 != self.sheet)
    }

    // ---- History ---------------------------------------------------------

    /// Applies `edits` as one undoable step.
    fn apply(&mut self, edits: Vec<(SheetId, CellRef, String)>) {
        self.apply_with(edits, None);
    }

    /// Applies `edits` as one undoable step that also puts back `formats`,
    /// layers the caller has already changed on the current sheet.
    fn apply_with(
        &mut self,
        edits: Vec<(SheetId, CellRef, String)>,
        formats: Option<FormatLayers>,
    ) {
        let edits = edits
            .into_iter()
            .map(|(sheet, at, input)| (sheet, at, CellInput::Typed(input)))
            .collect();
        self.apply_inputs_with(edits, formats);
    }

    /// [`GridState::apply_with`] for inputs that may be other than typed,
    /// such as formulas kept from a file.
    fn apply_inputs_with(
        &mut self,
        edits: Vec<(SheetId, CellRef, CellInput)>,
        formats: Option<FormatLayers>,
    ) {
        if edits.is_empty() && formats.is_none() {
            return;
        }
        let view = self.view();
        let inverse = self.book.apply_inputs(&edits);
        self.push_inputs(inverse, formats, view);
    }

    /// [`GridState::apply_inputs_with`] for cells that come from others as
    /// they are: precision as displayed does not round them, as in Excel.
    fn place_inputs_with(
        &mut self,
        edits: Vec<(SheetId, CellRef, CellInput)>,
        formats: Option<FormatLayers>,
    ) {
        if edits.is_empty() && formats.is_none() {
            return;
        }
        let view = self.view();
        let inverse = self.book.restore_inputs(&edits);
        self.push_inputs(inverse, formats, view);
    }

    fn push_inputs(
        &mut self,
        inverse: Vec<(SheetId, CellRef, CellInput)>,
        formats: Option<FormatLayers>,
        view: View,
    ) {
        self.revision += 1;
        self.push_change(Change {
            edits: inverse,
            formats: formats.map(FormatStep::Layers),
            ..Change::at(view)
        });
    }

    /// [`GridState::apply_inputs_with`] for formulas entered, by the user or
    /// by a command that enters them: they give their cells the formats
    /// Excel's do. Returns those that give way to any the cells had (see
    /// [`Book::imply_formats`]).
    fn apply_formulas(
        &mut self,
        edits: Vec<(SheetId, CellRef, CellInput)>,
        formats: Option<FormatLayers>,
    ) -> HashSet<(SheetId, CellRef)> {
        let cells: Vec<_> = edits.iter().map(|(sheet, at, _)| (*sheet, *at)).collect();
        let refusals = self.refusal_count();
        self.apply_inputs_with(edits, formats);
        if self.refusal_count() != refusals {
            return HashSet::new();
        }
        self.book.imply_formats(&cells)
    }

    /// [`GridState::apply_inputs_with`] for what is typed or cleared: the
    /// cells keep the number formats they show, where Excel's would, and
    /// take those of the entries otherwise. `previous` are layers the
    /// caller has already changed, as in [`GridState::apply_with`].
    fn apply_entry(
        &mut self,
        edits: Vec<(SheetId, CellRef, CellInput)>,
        previous: Option<FormatLayers>,
    ) {
        let had = self.formats_had(edits.iter().map(|(sheet, at, _)| (*sheet, *at)));
        let refusals = self.refusal_count();
        let weak = self.apply_formulas(edits, previous);
        if self.refusal_count() != refusals {
            return;
        }
        if let Some(before) = self.settle_formats(had, &weak)
            && let Some(change) = self.undo.last_mut()
        {
            change.formats.get_or_insert(FormatStep::Layers(before));
        }
    }

    /// The number formats of those of `cells` on the sheet shown that have
    /// one, before something is entered in them.
    fn formats_had(&self, cells: impl Iterator<Item = (SheetId, CellRef)>) -> Vec<HadFormat> {
        cells
            // A step puts back the formats of its own sheet alone.
            .filter(|(sheet, _)| *sheet == self.sheet)
            .filter_map(|(sheet, at)| {
                let applied = self.book.applied_format(sheet, at);
                let format = applied.or_else(|| self.book.implied_format(sheet, at))?;
                Some(HadFormat {
                    at,
                    format: format.clone(),
                    applied: applied.is_some(),
                })
            })
            .collect()
    }

    /// Gives cells just entered into the formats they `had`, where those
    /// outlast the entries, and those of the entries otherwise. `weak` are
    /// the formulas whose formats are for cells in General alone. Returns
    /// the formats before, if any changed.
    fn settle_formats(
        &mut self,
        had: Vec<HadFormat>,
        weak: &HashSet<(SheetId, CellRef)>,
    ) -> Option<FormatLayers> {
        let sheet = self.sheet;
        // Runs down a column in one format are one range.
        let mut formats: Vec<(CellRange, NumberFormat)> = Vec::new();
        for HadFormat {
            at,
            format: old,
            applied,
        } in had
        {
            let typed = self.book.implied_format(sheet, at);
            let stays =
                old.outlasts(typed) || (!old.is_plain_general() && weak.contains(&(sheet, at)));
            let format = match (stays, applied) {
                (true, false) => old,
                (false, true) => match typed {
                    Some(typed) => typed.clone(),
                    None => continue,
                },
                _ => continue,
            };
            match formats.last_mut() {
                Some((run, same))
                    if *same == format && run.start.col == at.col && run.end.row + 1 == at.row =>
                {
                    run.end = at;
                }
                _ => formats.push((CellRange::single(at), format)),
            }
        }
        if formats.is_empty() {
            return None;
        }
        let before = FormatLayers::capture(&self.book, sheet);
        for (range, format) in formats {
            self.book.set_format(sheet, range, format);
            // What was typed there; undo has what was there before it.
            self.book.round_to_formats(sheet, &[range], &HashMap::new());
        }
        Some(before)
    }

    /// Ends an entry that left the formula of `at` as it was: it gives its
    /// format all the same, as one typed does. Excel has it so for a file
    /// whose formulas are General, or a cell somebody made General again.
    /// Where the format stays there is no step.
    fn enter_formula_again(&mut self, sheet: SheetId, at: CellRef, others: &[(SheetId, String)]) {
        let gives = |sheet: SheetId| {
            self.book.would_give_format(sheet, at) && self.book.fixed_array(sheet, at).is_none()
        };
        let mut sheets = vec![sheet];
        sheets.extend(others.iter().map(|(other, _)| *other));
        sheets.retain(|sheet| gives(*sheet));
        let edits: Vec<_> = sheets
            .into_iter()
            .filter_map(|sheet| Some((sheet, at, self.book.input(sheet, at)?.as_ref().into())))
            .collect();
        if !edits.is_empty() {
            self.apply_entry(edits, None);
        }
    }

    /// Applies a number format to the selection, as one undoable step.
    pub fn set_number_format(&mut self, format: NumberFormat) {
        if self
            .repeated({
                let format = format.clone();
                move |s| s.set_number_format(format.clone())
            })
            .is_some()
        {
            return;
        }
        if !self.commit() {
            return;
        }
        if self.over_group(|s| s.set_number_format(format.clone())) {
            return;
        }
        let previous = FormatLayers::capture(&self.book, self.sheet);
        let areas = self.areas_to_format();
        let rounded = self.round_to_formats(areas, |s, areas| {
            s.book.set_format_on(s.sheet, areas, format);
        });
        self.revision += 1;
        self.push_change(Change {
            formats: Some(FormatStep::Layers(previous)),
            rounded,
            ..Change::at(self.view())
        });
    }

    /// Shows one more (or fewer) decimal place in the selection, starting
    /// from the active cell's format. A General number starts from the
    /// decimals it currently shows.
    pub fn change_decimals(&mut self, delta: i32) {
        let format = match self.format_at(self.active) {
            Some(format) => format.with_decimals(delta),
            None => {
                let shown = match self.value(self.active) {
                    Some(CellValue::Number(n)) => zcel_core::format_general(*n),
                    _ => String::new(),
                };
                let decimals = shown.split_once('.').map_or(0, |(_, f)| f.len()) as i32;
                let decimals = (decimals + delta).max(0) as usize;
                Some(NumberFormat::new(if decimals == 0 {
                    "0".to_owned()
                } else {
                    format!("0.{}", "0".repeat(decimals))
                }))
            }
        };
        if let Some(format) = format {
            self.set_number_format(format);
        }
    }

    // ---- Rows and columns --------------------------------------------------

    /// Inserts as many blank rows (or columns) as the selection spans,
    /// before it, as one undoable step. They look like the line before them,
    /// but for its borders. The selection stays put, so it covers them.
    pub fn insert_lines(&mut self, axis: Axis) -> Result<(), LinesError> {
        if let Some(result) = self.repeated(move |s| s.insert_lines(axis)) {
            return result;
        }
        let Some(axis) = self.axis_again(axis) else {
            return Ok(());
        };
        let mut result = Ok(());
        let each = |s: &mut Self| {
            result = s.insert_lines(axis);
            result.is_ok()
        };
        if self.over_group_while(each) {
            return result;
        }
        if let Some(result) = self.lines_of_areas(axis, true) {
            return result;
        }
        let (start, count) = self.selected_lines(axis);
        self.one_step(|s| {
            let undo_len = s.undo.len();
            result = s.edit_lines(LineEdit::insert(axis, start, count));
            if result.is_ok() && s.undo.len() > undo_len {
                s.dress_lines(axis, start, count);
            }
            result.is_ok()
        });
        result
    }

    /// Deletes the rows (or columns) the selection spans, as one undoable
    /// step. Formulas that read deleted cells show `#REF!`.
    pub fn delete_lines(&mut self, axis: Axis) -> Result<(), LinesError> {
        if let Some(result) = self.repeated(move |s| s.delete_lines(axis)) {
            return result;
        }
        let Some(axis) = self.axis_again(axis) else {
            return Ok(());
        };
        let mut result = Ok(());
        let each = |s: &mut Self| {
            result = s.delete_lines(axis);
            result.is_ok()
        };
        if self.over_group_while(each) {
            return result;
        }
        if let Some(result) = self.lines_of_areas(axis, false) {
            return result;
        }
        let (start, count) = self.selected_lines(axis);
        self.edit_lines(LineEdit::delete(axis, start, count))
    }

    /// Inserts or deletes the lines of every area selected, when several
    /// are, as one undoable step: the last lines first, so each area's
    /// are where they were when its turn comes. Lines selected twice are
    /// refused, as in Excel. Of a filtered list the rows that show are
    /// deleted.
    fn lines_of_areas(&mut self, axis: Axis, insert: bool) -> Option<Result<(), LinesError>> {
        let shown = (axis == Axis::Rows && !insert).then(|| self.shown_areas());
        let shown = shown.flatten();
        if !self.spreads() && shown.is_none() {
            return None;
        }
        let span = |a: &CellRange| match axis {
            Axis::Rows => (a.start.row, a.end.row),
            Axis::Cols => (a.start.col, a.end.col),
        };
        let mut areas = shown.unwrap_or_else(|| self.areas());
        areas.sort_by_key(|a| std::cmp::Reverse(span(a)));
        if areas.windows(2).any(|w| span(&w[1]).1 >= span(&w[0]).0) {
            self.refuse(OVERLAPPING_SELECTIONS);
            return Some(Ok(()));
        }
        if axis == Axis::Rows && !insert && areas.len() > 1 {
            let edits = areas
                .iter()
                .map(|a| LineEdit::delete(axis, a.start.row, a.rows()));
            let done = self.edit_lines_with(edits.collect(), |book, sheet, edits| {
                book.edit_lines_together(sheet, edits)
            });
            if let Some(result) = done {
                return Some(result);
            }
        }
        let mut result = Ok(());
        self.over_these(areas, |s| {
            result = if insert {
                s.insert_lines(axis)
            } else {
                s.delete_lines(axis)
            };
            result.is_ok()
        });
        Some(result)
    }

    /// The first row (or column) of the selection and how many it spans.
    fn selected_lines(&self, axis: Axis) -> (u32, u32) {
        let r = self.selection();
        match axis {
            Axis::Rows => (r.start.row, r.rows()),
            Axis::Cols => (r.start.col, r.cols()),
        }
    }

    fn edit_lines(&mut self, edit: LineEdit) -> Result<(), LinesError> {
        if !self.commit() {
            return Ok(());
        }
        let undo_len = self.undo.len();
        let made = self.edit_lines_with(vec![edit], |book, sheet, _| {
            Some(book.edit_lines(sheet, edit))
        });
        made.unwrap_or(Ok(()))?;
        if self.undo.len() > undo_len && edit.insert && edit.axis == Axis::Rows {
            let last = (edit.start + edit.count).min(MAX_ROWS) - 1;
            let rows = CellRange::new(
                CellRef::new(edit.start, 0),
                CellRef::new(last, MAX_COLS - 1),
            );
            self.fill_new_rows(rows, undo_len);
        }
        Ok(())
    }

    /// Makes `edits` with `make` as one step. `None` when `make` does not
    /// take them.
    fn edit_lines_with(
        &mut self,
        edits: Vec<LineEdit>,
        make: impl FnOnce(&mut Book, SheetId, Vec<LineEdit>) -> Option<Result<LinesUndo, LinesError>>,
    ) -> Option<Result<(), LinesError>> {
        if !self.commit() || edits.iter().any(|edit| self.refuse_deleting(edit)) {
            return Some(Ok(()));
        }
        let view = self.view();
        let frozen = self.frozen();
        let undo = match make(&mut self.book, self.sheet, edits)? {
            Ok(undo) => undo,
            Err(e) => return Some(Err(e)),
        };
        self.revision += 1;
        self.follow_split(frozen);
        self.active = self.merge_anchor(self.active);
        // The marked cells may have moved or gone.
        self.clip = None;
        self.push_change(Change {
            lines: Some(LinesStep::Undo(Box::new(undo))),
            ..Change::at(view)
        });
        Some(Ok(()))
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Counts a change to the workbook that is no edit of the book and no
    /// undo step: its password.
    pub fn mark_changed(&mut self) {
        self.revision += 1;
    }

    /// Whether there is a change to revert, which the Undo button shows:
    /// of the entry while one is made.
    pub fn can_undo(&self) -> bool {
        match &self.editor {
            Some(e) => e.buffer.can_undo(),
            None => !self.undo.is_empty(),
        }
    }

    /// Whether there is a reverted change to apply again.
    pub fn can_redo(&self) -> bool {
        match &self.editor {
            Some(e) => e.buffer.can_redo(),
            None => !self.redo.is_empty(),
        }
    }

    /// Reverts the last change: while an entry is made, of its text. With
    /// all of that taken back the entry stays open, as Excel's does.
    pub fn undo(&mut self) {
        if let Some(e) = &mut self.editor {
            e.buffer.undo();
            e.point = None;
            return;
        }
        self.entered.clear();
        self.offer = None;
        // What was done before the mark waits for the mark to come off.
        let refusal = self.undo.last().and_then(|c| self.final_refusal(c));
        let refusal = refusal.or_else(|| self.undo.last()?.loses_sheets(true));
        if let Some(reason) = refusal {
            self.refuse(reason);
            return;
        }
        if let Some(change) = self.undo.pop() {
            let change = self.keeping_drawings(change);
            // A step from before a sheet was deleted can bring back a cache
            // of a slicer that went with it.
            self.book.settle_slicers();
            self.settle_arrows(&change);
            self.redo.push(change);
        }
    }

    pub fn redo(&mut self) {
        if let Some(e) = &mut self.editor {
            e.buffer.redo();
            e.point = None;
            return;
        }
        self.entered.clear();
        self.offer = None;
        if let Some(reason) = self.redo.last().and_then(|c| c.loses_sheets(false)) {
            self.refuse(reason);
            return;
        }
        if let Some(change) = self.redo.pop() {
            let change = self.keeping_drawings(change);
            self.book.settle_slicers();
            self.settle_arrows(&change);
            self.undo.push(change);
        }
    }

    /// [`Self::revert`], after which the drawings selected still are when
    /// it is they that are changed back, as in Excel: a pane that shows
    /// one goes on showing it.
    fn keeping_drawings(&mut self, change: Change) -> Change {
        let part = (self.sheet, self.chart_part());
        let held = change
            .drawings
            .is_some()
            .then(|| (self.sheet, self.drawing, self.also_drawings.clone()));
        let change = self.revert(change);
        // The step's own drawings, where it names them, are the ones
        // selected, whatever was selected before, as in Excel.
        if let Some((sheet, Some(first), also)) = held
            && sheet == self.sheet
            && self.drawing.is_none()
            && self.book.drawing(sheet, first).is_some()
        {
            (self.drawing, self.also_drawings) = (Some(first), also);
        }
        if part.0 == self.sheet {
            self.hold_chart_part(part.1);
        }
        change
    }

    /// Applies a change's edits and returns the change that reverses it.
    fn revert(&mut self, mut change: Change) -> Change {
        // A step made of one for each area: the last taken goes first,
        // and the selection it was made from comes back at the end.
        if !change.parts.is_empty() {
            let parts = std::mem::take(&mut change.parts);
            let parts: Vec<Change> = parts.into_iter().rev().map(|p| self.revert(p)).collect();
            let view = change.view;
            if self.book.contains_sheet(view.sheet) {
                if view.sheet != self.sheet {
                    self.views.insert(self.sheet, self.view());
                }
                let chosen = self.selected_in_order();
                let of = self.sheet;
                self.restore(view.clone());
                self.scroll_into_view(view.active);
                // The drawings the last of them left selected.
                if of == self.sheet && !chosen.is_empty() {
                    self.select_drawings(&chosen);
                }
            }
            return Change {
                parts,
                ..Change::at(view)
            };
        }
        let sheet = change.view.sheet;
        // A sheet that went comes back before what the step put on it.
        let sheet_back = match change.sheet {
            Some(SheetStep::Removed(_)) => change.sheet.take(),
            _ => None,
        };
        let sheet_back = sheet_back.and_then(|step| self.revert_sheet(step));
        let lines = change.lines.and_then(|step| match step {
            LinesStep::Undo(undo) => {
                let (sheet, edits) = self.book.undo_lines(*undo);
                Some(LinesStep::Redo(sheet, edits))
            }
            // The book is as it was when the edit first worked, so it works again.
            LinesStep::Redo(sheet, edits) => match edits[..] {
                [edit] => self.book.edit_lines(sheet, edit).ok(),
                _ => (self.book.edit_lines_together(sheet, edits)).and_then(Result::ok),
            }
            .map(|undo| LinesStep::Undo(Box::new(undo))),
        });
        let data = change.data.and_then(|step| self.revert_data(step));
        let settings = change.settings.map(|step| self.revert_settings(step));
        // The formulas put back read the links they had.
        let book_links = change.book_links.map(|was| self.book.restore_links(&was));
        // Later name changes are undone first.
        let names: Vec<NameStep> = change
            .names
            .into_iter()
            .rev()
            .map(|step| self.revert_name(step))
            .collect();
        let renamed = change.renamed;
        let renamed = renamed.map(|step| Box::new(self.revert_rename(*step)));
        let edits = self.book.restore_inputs(&change.edits);
        // Read before the layers go back, which hold a sheet's
        // conditional formats too.
        let rules = change.rules.iter();
        let rules = rules
            .map(|(sheet, _)| (*sheet, self.book.conditional_rules(*sheet).to_vec()))
            .collect();
        let formats = change
            .formats
            .map(|step| step.restore(&mut self.book, sheet));
        let rounded = change.rounded.map(|step| self.revert_rounded(step));
        for (sheet, before) in change.rules {
            self.book.set_conditional_rules(sheet, before);
        }
        let validation = change.validation.map(|step| step.restore(&mut self.book));
        let links = change.links.map(|step| step.restore(&mut self.book));
        let notes = change.notes.map(|step| step.restore(&mut self.book));
        let drawings = change.drawings.map(|step| step.restore(&mut self.book));
        let sparklines = change.sparklines.map(|step| step.restore(&mut self.book));
        let pivots = change.pivots.map(|step| step.restore(&mut self.book));
        let data_tables = change.data_tables.map(|step| step.restore(&mut self.book));
        let batch = change.batch.map(|undo| self.revert_batch(undo));
        let table_made = change
            .table_made
            .map(|edit| self.book.undo_data_table(edit));
        let ignored = change
            .ignored
            .map(|(sheet, before)| (sheet, self.book.set_ignored_errors(sheet, before)));
        let watches = change
            .watches
            .into_iter()
            .map(|(sheet, before)| (sheet, self.book.set_watches(sheet, before)))
            .collect();
        let outline = change.outline.map(|step| outline::OutlineStep {
            undo: self.book.undo_outline(step.undo),
            hid: step.hid,
        });
        let size = change.size.map(|step| self.revert_size(step, sheet));
        let sheet_step = change.sheet.and_then(|step| self.revert_sheet(step));
        let sheet_step = sheet_step.or(sheet_back);
        let (custom_views, went) = change
            .custom_views
            .map(|step| self.revert_views(step))
            .unzip();
        let properties = change.properties.map(|was| self.revert_properties(was));
        self.revision += 1;
        // Show the change where it happened (or stay, if that sheet went).
        let went = went == Some(true);
        let view = if self.book.contains_sheet(change.view.sheet) && !went {
            change.view
        } else {
            self.view()
        };
        if view.sheet != self.sheet {
            self.views.insert(self.sheet, self.view());
        }
        self.restore(view.clone());
        self.clip = None;
        if !went {
            self.scroll_into_view(view.active);
        }
        // A sheet just put back is shown.
        let back = match &sheet_step {
            Some(SheetStep::Added(id)) => Some(*id),
            Some(SheetStep::Copied(undo, _)) => undo.added().first().copied(),
            _ => None,
        };
        if let Some(sheet) = back {
            self.switch_sheet(sheet);
        }
        // The drawings the step was of are selected again; of a step of
        // cells or lines, which took drawings along, the cells are.
        if let Some(step) = &drawings
            && !step.2.is_empty()
            && sheet == self.sheet
            && edits.is_empty()
            && lines.is_none()
            && data.is_none()
            && pivots.is_none()
            && sheet_step.is_none()
        {
            self.select_drawings(&step.2.clone());
            self.diagram_node = step.3[1].clone();
        }
        let change = Change {
            edits,
            formats,
            of_insertion: change.of_insertion,
            lines,
            data,
            names,
            renamed,
            validation,
            rules,
            links,
            notes,
            drawings,
            sparklines,
            pivots,
            data_tables,
            batch,
            table_made,
            ignored,
            watches,
            outline,
            size,
            sheet: sheet_step,
            parts: Vec::new(),
            custom_views,
            properties,
            book_links,
            settings,
            rounded,
            view,
        };
        self.touch_links(&change);
        change
    }

    /// Reverses a sheet step and returns the step that reverses that.
    fn revert_sheet(&mut self, step: SheetStep) -> Option<SheetStep> {
        match step {
            SheetStep::Added(id) => {
                // Leave the sheet first, as deleting it does.
                let next = self.neighbour_tab(id);
                let removed = self.book.take_sheet(id).ok()?;
                self.leave_sheet(id, next);
                Some(SheetStep::Removed(Box::new(removed)))
            }
            SheetStep::Removed(removed) => {
                let id = removed.id();
                self.book.restore_sheet(*removed);
                Some(SheetStep::Added(id))
            }
            SheetStep::Renamed(id, old) => {
                let now = self.book.sheet_name(id).to_owned();
                self.book.rename_sheet(id, &old).ok()?;
                Some(SheetStep::Renamed(id, now))
            }
            SheetStep::Moved(id, index) => {
                let now = self.book.sheet_ids().iter().position(|s| *s == id)?;
                self.book.move_sheet(id, index);
                Some(SheetStep::Moved(id, now))
            }
            SheetStep::Ordered(order) => {
                let now = self.book.sheet_ids();
                self.order_sheets(&order);
                Some(SheetStep::Ordered(now))
            }
            SheetStep::Copied(undo, side) => {
                let now = self.revert_sheets(*undo);
                if let Some(MoveSide::Went(moved)) = &side {
                    moved.stay();
                }
                Some(SheetStep::Copied(Box::new(now), side))
            }
            SheetStep::Visibility(id, visibility) => {
                let now = self.book.sheet_visibility(id);
                self.book.set_sheet_visibility(id, visibility).ok()?;
                if visibility != zcel_core::SheetVisibility::Visible && self.sheet == id {
                    let next = self.neighbour_tab(id);
                    self.leave_sheet(id, next);
                }
                Some(SheetStep::Visibility(id, now))
            }
            SheetStep::TabColor(id, color) => {
                let now = self.book.tab_color(id);
                self.book.set_tab_color(id, color);
                Some(SheetStep::TabColor(id, now))
            }
            SheetStep::Background(id, picture) => {
                let now = self.book.set_background(id, picture);
                Some(SheetStep::Background(id, now))
            }
        }
    }

    // ---- Clipboard -------------------------------------------------------

    /// The range marked by the last copy or cut on the current sheet, until
    /// it is pasted (cut), edited or cleared with Escape.
    /// Backspace: delete before the caret, or clear the active cell and start
    /// typing into it.
    pub fn backspace(&mut self) {
        if self.editor.is_none() && self.delete_drawn() {
            return;
        }
        match &mut self.editor {
            Some(e) => {
                e.buffer.backspace();
                e.point = None;
            }
            // Clears on commit, so Escape still restores the cell.
            None => self.type_text(""),
        }
    }

    /// Forward delete: delete after the caret, or clear the whole selection.
    pub fn delete(&mut self) {
        if self.repeated(Self::delete).is_some() {
            return;
        }
        if self.editor.is_none() && self.delete_drawn() {
            return;
        }
        match &mut self.editor {
            Some(e) => {
                e.buffer.delete();
                e.point = None;
            }
            None => {
                // Every sheet of a group is cleared, as in Excel.
                if self.over_group(Self::delete) {
                    return;
                }
                let unticks = self.delete_unticks();
                self.delete_cells(unticks);
            }
        }
    }

    /// What Delete, Backspace and Clear Contents all take first: the part
    /// of a chart or the shape of a diagram that is selected, or else the
    /// drawings that are. Says whether anything of them took the key.
    pub(super) fn delete_drawn(&mut self) -> bool {
        self.delete_chart_part() || self.delete_diagram_node() || self.delete_drawing()
    }

    /// Empties the selected cells. `unticks` is what becomes of the
    /// checkbox cells among them (see [`GridState::delete_unticks`]):
    /// `None` leaves them empty boxes.
    fn delete_cells(&mut self, unticks: Option<bool>) {
        // Every area selected is cleared, as in Excel, and of a filtered
        // list what shows.
        if self.over_shown(|s| s.delete_cells(unticks))
            || self.over_areas(|s| s.delete_cells(unticks))
        {
            return;
        }
        let (sheet, range) = (self.sheet, self.selection());
        // A Ctrl+Shift+Enter block only clears as a whole.
        let whole = |block: &CellRange| range.contains(block.start) && range.contains(block.end);
        if self
            .book
            .fixed_arrays_in(sheet, range)
            .iter()
            .any(|b| !whole(b))
        {
            self.error = Some(PART_OF_ARRAY.into());
            return;
        }
        let edits = self
            .book
            .inputs_in(sheet, range)
            .into_iter()
            .map(|(at, _)| (sheet, at, CellInput::Typed(self.deleted_input(at, unticks))))
            .collect();
        let layers = (unticks == Some(false)).then(|| {
            let before = FormatLayers::capture(&self.book, sheet);
            self.book
                .set_style(sheet, range, checkboxes::with_checkbox(false));
            before
        });
        let (links, undo_len) = (LinkStep::capture(self), self.undo.len());
        let refusals = self.refusal_count();
        self.apply_entry(edits, layers);
        // Excel's Clear Contents takes the cells' links too.
        if self.refusal_count() == refusals {
            self.clear_links_touching(range, links, undo_len);
        }
    }

    /// Whether an edit is in progress in Edit mode, where the arrow keys
    /// move the caret.
    pub fn is_editing_in_place(&self) -> bool {
        self.editor
            .as_ref()
            .is_some_and(|e| e.kind == EditKind::Edit)
    }

    // ---- Viewport --------------------------------------------------------

    /// Scrolls the view by whole rows and columns.
    pub fn scroll_by(&mut self, rows: i64, cols: i64) {
        self.origin = self.clamp_origin(self.step(self.origin, rows, cols));
    }

    /// The scrolling rows drawn from the origin down, hidden ones skipped:
    /// as many as fill `height` pixels, the last one partly, fewer at the
    /// end of the sheet.
    pub fn rows_on_screen(&self, height: f32) -> Vec<u32> {
        let mut rows = Vec::new();
        // The top row may have been hidden since the view last moved.
        let mut row = self.book.step_visible_rows(self.sheet, self.origin.row, 0);
        let mut filled = self.page_own_lead(Axis::Rows, row);
        while filled < height {
            rows.push(row);
            filled += self.row_height(row);
            let next = self.book.step_visible_rows(self.sheet, row, 1);
            if next == row {
                break;
            }
            filled += self.page_leads(Axis::Rows, row, next);
            row = next;
        }
        rows
    }

    fn scroll_into_view(&mut self, cell: CellRef) {
        self.reveal(Some(cell.row), Some(cell.col));
    }

    /// Scrolls the least amount that shows `row` and `col` (either
    /// optional). Frozen rows and columns are always shown.
    fn reveal(&mut self, row: Option<u32>, col: Option<u32>) {
        let mut origin = self.origin;
        let frozen = self.frozen();
        if let Some(row) = row.filter(|r| *r >= frozen.rows) {
            if row < origin.row {
                origin.row = row;
            } else if self.row_bottom(row) > self.viewport_height {
                origin.row = self.topmost_origin_showing(row);
            }
        }
        if let Some(col) = col.filter(|c| *c >= frozen.cols) {
            if col < origin.col {
                origin.col = col;
            } else if self.col_right(col) > self.viewport_width {
                origin.col = self.leftmost_origin_showing(col);
            }
        }
        self.origin = self.clamp_origin(origin);
    }

    fn clamp_origin(&self, origin: CellRef) -> CellRef {
        let frozen = self.frozen();
        let row = origin
            .row
            .min(self.topmost_origin_showing(MAX_ROWS - 1))
            .max(frozen.rows);
        let col = origin
            .col
            .min(self.leftmost_origin_showing(MAX_COLS - 1))
            .max(frozen.cols);
        CellRef::new(
            self.book
                .step_visible_rows(self.sheet, row, 0)
                .max(frozen.rows),
            self.book
                .step_visible_cols(self.sheet, col, 0)
                .max(frozen.cols),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::CellValue;

    #[test]
    fn dragging_a_column_edge_is_one_change_when_let_go() {
        let mut s = GridState::new(Book::new());
        let before = s.col_width_setting(2);
        let default = s.col_width(2);
        let revision = s.revision();
        s.set_col_width(2, default + 40.);
        s.set_col_width(2, default + 60.);
        assert_eq!(s.revision(), revision, "the steps of a drag are not edits");
        assert!(s.col_width(2) > default);
        s.record_col_resize(2, before);
        assert!(s.revision() > revision, "the finished drag is");
        s.undo();
        assert_eq!(s.col_width(2), default);
    }

    #[test]
    fn a_book_opens_where_the_file_left_it_and_stores_views_back() {
        use zcel_core::{CellRange, SheetView};
        let mut book = Book::new();
        let first = book.first_sheet();
        let data = book.add_sheet(Some("Data"), None).unwrap();
        let view = SheetView {
            active: at("C3"),
            selection: CellRange::new(at("B2"), at("C3")),
            top_left: at("A2"),
        };
        book.set_sheet_view(data, Some(view));
        book.set_sheet_view(
            first,
            Some(SheetView {
                active: at("E5"),
                selection: CellRange::single(at("E5")),
                top_left: at("A1"),
            }),
        );
        book.set_active_sheet(Some(data));
        let mut state = GridState::new(book);
        assert_eq!(state.sheet(), data);
        assert_eq!(state.active(), at("C3"));
        assert_eq!(state.selection(), CellRange::new(at("B2"), at("C3")));
        assert_eq!(state.origin, at("A2"));
        state.switch_sheet(first);
        assert_eq!(state.active(), at("E5"));

        state.select(at("F6"), false);
        state.store_views();
        assert_eq!(state.book.active_sheet(), Some(first));
        assert_eq!(
            state.book.sheet_view(first).map(|v| v.active),
            Some(at("F6"))
        );
        assert_eq!(state.book.sheet_view(data), Some(view));
    }

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// A digit width that makes default columns 96px (eight digits of
    /// 11 pixels and 7 of padding, rounded up to a multiple of eight),
    /// which keeps the numbers in these tests round.
    pub(super) fn digit_for_96px_columns() -> f32 {
        11.
    }

    pub(super) fn state() -> GridState {
        let mut s = GridState::new(Book::new());
        s.set_digit_width(digit_for_96px_columns());
        s.set_viewport(10. * DEFAULT_ROW_H, 5. * s.default_col_width());
        s
    }

    #[test]
    fn overwriting_a_kept_formula_is_undone_exactly() {
        let mut s = state();
        let kept = zcel_core::KeptFormula {
            formula: "SUM(A:A)".to_owned(),
            value: CellValue::Number(9.),
            array: None,
            dynamic: false,
        };
        s.book
            .apply_inputs(&[(s.sheet, at("A1"), CellInput::Kept(kept.clone()))]);
        assert_eq!(s.kept_formula(at("A1")), Some(&kept));
        assert_eq!(s.display(at("A1")).as_deref(), Some("9"));

        s.type_text("4");
        s.confirm(true);
        assert_eq!(s.value(at("A1")), Some(&CellValue::Number(4.)));
        assert_eq!(s.kept_formula(at("A1")), None);
        s.undo();
        assert_eq!(s.kept_formula(at("A1")), Some(&kept));
        assert_eq!(s.input(at("A1")).as_deref(), Some("=SUM(A:A)"));
        s.redo();
        assert_eq!(s.value(at("A1")), Some(&CellValue::Number(4.)));
    }

    #[test]
    fn typing_then_enter_commits_and_moves_down() {
        let mut s = state();
        s.type_text("4");
        s.type_text("2");
        assert_eq!(s.mode_label(), "Enter");
        s.confirm(true);
        assert_eq!(s.value(at("A1")), Some(&CellValue::Number(42.0)));
        assert_eq!(s.active(), at("A2"));
        assert_eq!(s.mode_label(), "Ready");
    }

    #[test]
    fn typing_replaces_existing_content() {
        let mut s = state();
        s.set_cell(at("A1"), "old").unwrap();
        s.type_text("n");
        s.confirm(true);
        assert_eq!(s.input(at("A1")).as_deref(), Some("n"));
    }

    #[test]
    fn escape_cancels_edit() {
        let mut s = state();
        s.set_cell(at("A1"), "keep").unwrap();
        s.type_text("x");
        s.cancel();
        assert_eq!(s.input(at("A1")).as_deref(), Some("keep"));
        assert_eq!(s.active(), at("A1"));
    }

    #[test]
    fn arrows_commit_in_enter_mode_but_move_caret_in_edit_mode() {
        let mut s = state();
        s.type_text("a");
        s.arrow(Direction::Right, false);
        assert_eq!(s.input(at("A1")).as_deref(), Some("a"));
        assert_eq!(s.active(), at("B1"));

        s.select(at("A1"), false);
        s.toggle_edit(); // F2 keeps content, caret at end
        s.arrow(Direction::Left, false);
        s.type_text("b");
        assert_eq!(s.formula_text(), "ba");
        s.arrow(Direction::Down, false); // commits a single-line entry
        assert_eq!(s.active(), at("A2"));
        assert_eq!(s.input(at("A1")).as_deref(), Some("ba"));
    }

    #[test]
    fn edit_mode_selects_with_shift_and_moves_between_lines() {
        let mut s = state();
        s.type_text("one");
        s.insert_newline();
        s.type_text("two");
        assert_eq!(s.formula_text(), "one\ntwo");
        s.toggle_edit();
        s.arrow(Direction::Up, false);
        assert_eq!(s.editor().unwrap().buffer.cursor(), 3);
        assert!(s.editor().is_some());
        s.arrow(Direction::Left, true);
        s.arrow(Direction::Left, true);
        assert_eq!(s.editor().unwrap().buffer.selected_text(), "ne");
        assert_eq!(s.copy(false).as_deref(), Some("ne"));
        s.type_text("x");
        assert_eq!(s.formula_text(), "ox\ntwo");
        s.home(true);
        assert_eq!(s.editor().unwrap().buffer.selected_text(), "ox");
        s.select_all();
        assert_eq!(s.editor().unwrap().buffer.selected_text(), "ox\ntwo");
        s.end(false);
        s.arrow(Direction::Down, true); // no line below: selects to the end
        assert_eq!(s.editor().unwrap().buffer.cursor(), 6);
        s.arrow(Direction::Down, false);
        assert_eq!(s.input(at("A1")).as_deref(), Some("ox\ntwo"));
        assert_eq!(s.active(), at("A2"));
        // A line break turns on Wrap Text, undone along with the entry.
        assert!(s.style_at(at("A1")).wraps());
        s.undo();
        assert_eq!(s.input(at("A1")), None);
        assert!(!s.style_at(at("A1")).wraps());
    }

    #[test]
    fn mouse_places_the_caret_and_selects_words() {
        let mut s = state();
        s.set_cell(at("A1"), "=SUM(A1:B2)").unwrap();
        s.toggle_edit();
        s.place_caret(1, false);
        assert_eq!(s.editor().unwrap().buffer.cursor(), 1);
        s.place_caret(4, true);
        assert_eq!(s.editor().unwrap().buffer.selected_text(), "SUM");
        s.select_word_at(6);
        assert_eq!(s.editor().unwrap().buffer.selected_text(), "A1");
        s.word_step(true, false);
        s.word_step(true, false);
        assert_eq!(s.editor().unwrap().buffer.cursor(), 10);
        s.line_edge(false, true);
        assert_eq!(s.editor().unwrap().buffer.selected_text(), "=SUM(A1:B2");
        s.cancel();
        s.delete_word_back();
        assert_eq!(s.input(at("A1")).as_deref(), Some("=SUM(A1:B2)"));
    }

    #[test]
    fn enter_after_tabs_returns_to_starting_column() {
        let mut s = state();
        s.select(at("B2"), false);
        s.type_text("1");
        s.tab(true);
        s.type_text("2");
        s.tab(true);
        assert_eq!(s.active(), at("D2"));
        s.confirm(true);
        assert_eq!(s.active(), at("B3"));
        // An arrow key breaks the Tab run.
        s.tab(true);
        s.arrow(Direction::Right, false);
        s.confirm(true);
        assert_eq!(s.active(), at("D4"));
    }

    #[test]
    fn shift_arrows_extend_while_active_cell_stays() {
        let mut s = state();
        s.select(at("B2"), false);
        s.arrow(Direction::Right, true);
        s.arrow(Direction::Down, true);
        assert_eq!(s.active(), at("B2"));
        assert_eq!(s.selection().to_string(), "B2:C3");
        s.arrow(Direction::Up, false);
        assert_eq!(s.selection().to_string(), "B1");
    }

    #[test]
    fn enter_cycles_within_selection() {
        let mut s = state();
        s.select(at("A1"), false);
        s.select(at("B2"), true);
        let mut seen = Vec::new();
        for _ in 0..5 {
            seen.push(s.active().to_string());
            s.confirm(true);
        }
        assert_eq!(seen, ["A1", "A2", "B1", "B2", "A1"]);
        assert_eq!(s.selection().to_string(), "A1:B2");
        // The fifth Enter wrapped back to A2; Shift+Tab steps back row-wise.
        assert_eq!(s.active(), at("A2"));
        s.tab(false);
        assert_eq!(s.active(), at("B1"));
    }

    #[test]
    fn delete_clears_selection_and_backspace_starts_edit() {
        let mut s = state();
        for r in ["A1", "A2", "B1"] {
            s.set_cell(at(r), "x").unwrap();
        }
        s.select(at("A2"), true); // A1:A2
        s.delete();
        assert_eq!(s.book.len(s.sheet()), 1);

        s.select(at("B1"), false);
        s.backspace();
        assert_eq!(s.mode_label(), "Enter");
        s.cancel(); // Escape keeps the content
        assert_eq!(s.input(at("B1")).as_deref(), Some("x"));
        s.backspace();
        s.confirm(true);
        assert!(s.book.is_empty());
    }

    #[test]
    fn viewport_follows_active_cell() {
        let mut s = state(); // 10 rows x 5 cols visible
        s.select(at("A15"), false);
        assert_eq!(s.origin(), at("A6"));
        s.select(at("H15"), false);
        assert_eq!(s.origin(), at("D6"));
        s.select(at("A1"), false);
        assert_eq!(s.origin(), at("A1"));
        s.page(true, false);
        assert_eq!((s.origin(), s.active()), (at("A11"), at("A11")));
        s.scroll_by(-100, 0);
        assert_eq!(s.origin(), at("A1"));
        s.scroll_by(i64::from(MAX_ROWS), 0);
        assert_eq!(s.origin().row, MAX_ROWS - 10);
    }

    #[test]
    fn formulas_recalculate_as_cells_change() {
        let mut s = state();
        for input in ["2", "3", "=A1*A2"] {
            s.type_text(input);
            s.confirm(true);
        }
        assert_eq!(s.value(at("A3")), Some(&CellValue::Number(6.0)));
        s.select(at("A1"), false);
        s.type_text("10");
        s.confirm(true);
        assert_eq!(s.value(at("A3")), Some(&CellValue::Number(30.0)));
        // The formula bar shows the formula, not its result.
        s.select(at("A3"), false);
        assert_eq!(s.formula_text(), "=A1*A2");
    }

    #[test]
    fn spilled_cells_show_values_and_typing_there_blocks_the_spill() {
        let mut s = state();
        s.type_text("=SEQUENCE(3)");
        s.confirm(true);
        assert_eq!(s.active(), at("A2"));
        assert_eq!(s.display(at("A2")).as_deref(), Some("2"));
        assert_eq!(s.formula_text(), "", "a spilled cell holds no formula");
        assert_eq!(s.spill_range(), Some(CellRange::new(at("A1"), at("A3"))));
        s.select(at("B1"), false);
        assert_eq!(s.spill_range(), None);
        s.select(at("A3"), false);
        s.type_text("x");
        s.confirm(true);
        assert_eq!(s.display(at("A1")).as_deref(), Some("#SPILL!"));
        assert_eq!(s.spill_range(), None);
    }

    #[test]
    fn array_blocks_show_braces_and_change_only_as_a_whole() {
        let mut s = state();
        for (cell, n) in [("A1", "1"), ("A2", "2"), ("A3", "3")] {
            s.set_cell(at(cell), n).unwrap();
        }
        s.select(at("C1"), false);
        s.select(at("C3"), true);
        s.type_text("=A1:A3*2");
        s.confirm_array();
        assert_eq!(s.display(at("C3")).as_deref(), Some("6"));
        s.select(at("C2"), false);
        assert_eq!(s.formula_text(), "{=A1:A3*2}");
        // One cell of the block cannot be edited or cleared on its own.
        s.type_text("5");
        s.confirm(true);
        assert_eq!(s.error(), Some("You can't change part of an array"));
        s.cancel();
        s.select(at("C2"), false);
        s.delete();
        assert_eq!(s.error(), Some("You can't change part of an array"));
        assert_eq!(s.display(at("C2")).as_deref(), Some("4"));
        // The whole block clears, and undo brings it back.
        s.select(at("C1"), false);
        s.select(at("C3"), true);
        s.delete();
        assert_eq!(s.display(at("C2")), None);
        s.undo();
        assert_eq!(s.display(at("C2")).as_deref(), Some("4"));
        assert_eq!(s.formula_text(), "{=A1:A3*2}");
    }

    #[test]
    fn syntax_error_keeps_editor_open() {
        let mut s = state();
        s.type_text("=SUM(");
        s.confirm(true);
        assert_eq!(s.active(), at("A1"));
        assert_eq!(s.mode_label(), "Edit");
        assert!(s.error().is_some());
        s.select(at("C3"), false); // clicking away is refused too
        assert_eq!(s.active(), at("A1"));
        s.type_text("1,2)");
        s.confirm(true);
        assert_eq!(s.value(at("A1")), Some(&CellValue::Number(3.0)));
        assert_eq!((s.active(), s.error()), (at("A2"), None));
    }

    #[test]
    fn arrows_point_at_references_while_typing_a_formula() {
        let mut s = state();
        s.select(at("C3"), false);
        s.type_text("=");
        s.arrow(Direction::Up, false);
        assert_eq!(
            (s.formula_text().as_ref(), s.mode_label()),
            ("=C2", "Point")
        );
        s.arrow(Direction::Left, false); // moves the reference, not the cell
        assert_eq!(s.formula_text(), "=B2");
        s.arrow(Direction::Down, true); // Shift extends it to a range
        assert_eq!(s.formula_text(), "=B2:B3");
        assert_eq!(
            s.point_range().map(|r| r.to_string()).as_deref(),
            Some("B2:B3")
        );
        s.type_text("*2"); // typing leaves Point mode
        assert_eq!(s.mode_label(), "Enter");
        // "=B2:B3*2" then "+": a new reference starts from the active cell.
        s.type_text("+");
        s.arrow(Direction::Right, false);
        assert_eq!(s.formula_text(), "=B2:B3*2+D3");
        s.type_text(" ");
        // After a finished reference nothing fits, so the arrow commits and moves.
        s.arrow(Direction::Down, false);
        assert_eq!(s.active(), at("C4"));
        assert_eq!(s.input(at("C3")).as_deref(), Some("=B2:B3*2+D3 "));
    }

    #[test]
    fn clicking_cells_inserts_references_into_formulas() {
        let mut s = state();
        s.type_text("=SUM(");
        s.click(at("B2"), false);
        assert!(s.drag_to(at("B5")));
        s.type_text(")+");
        s.click(at("D1"), false);
        s.click(at("E1"), false); // replaces the reference still being pointed at
        assert_eq!(s.formula_text(), "=SUM(B2:B5)+E1");
        assert_eq!(s.active(), at("A1"));
        // Outside a formula a click just selects.
        s.confirm(true);
        s.type_text("text");
        s.click(at("D4"), false);
        assert_eq!(s.active(), at("D4"));
        assert_eq!(s.input(at("A2")).as_deref(), Some("text"));
    }

    #[test]
    fn edit_mode_arrows_move_the_caret_even_in_formulas() {
        let mut s = state();
        s.type_text("=1+");
        s.toggle_edit();
        s.arrow(Direction::Left, false);
        assert_eq!(s.mode_label(), "Edit");
        assert_eq!(s.formula_text(), "=1+");
    }

    #[test]
    fn undo_and_redo_restore_cells_and_selection() {
        let mut s = state();
        s.type_text("1");
        s.confirm(true); // A1 = 1, now at A2
        s.type_text("=A1*2");
        s.confirm(true); // A2 = 2
        s.select(at("A1"), false);
        s.select(at("A2"), true);
        s.delete();
        assert!(s.book.is_empty());

        s.undo();
        assert_eq!(s.input(at("A2")).as_deref(), Some("=A1*2"));
        assert_eq!(s.selection().to_string(), "A1:A2");
        s.undo();
        assert_eq!(s.input(at("A2")), None);
        assert_eq!(s.active(), at("A2"));
        s.redo();
        assert_eq!(s.value(at("A2")), Some(&CellValue::Number(2.0)));
        // A new change discards the redo history.
        s.select(at("C1"), false);
        s.type_text("x");
        s.confirm(true);
        assert!(!s.can_redo());
        // Undo while typing takes back what was typed and no more.
        s.type_text("y");
        s.undo();
        assert_eq!(s.editor().map(|e| e.buffer.text()), Some(""));
        assert_eq!(s.input(at("C1")).as_deref(), Some("x"));
        assert!(!s.can_undo() && s.can_redo());
        s.cancel();
        assert!(s.can_undo());
    }

    #[test]
    fn unchanged_commit_is_not_recorded() {
        let mut s = state();
        s.set_cell(at("A1"), "5").unwrap();
        s.toggle_edit();
        s.confirm(true);
        assert!(!s.can_undo());
    }

    #[test]
    fn copy_paste_shifts_relative_references() {
        let mut s = state();
        for (cell, input) in [("A1", "1"), ("A2", "2"), ("B1", "=A1*$A$1"), ("B2", "")] {
            s.set_cell(at(cell), input).unwrap();
        }
        s.select(at("A1"), false);
        s.select(at("B2"), true);
        assert_eq!(s.copy(false).as_deref(), Some("1\t1\n2\t"));
        assert_eq!(
            s.clip_range().map(|r| r.to_string()).as_deref(),
            Some("A1:B2")
        );

        s.select(at("D5"), false);
        s.paste(Some("1\t1\n2\t"));
        assert_eq!(s.input(at("E5")).as_deref(), Some("=D5*$A$1"));
        assert_eq!(s.input(at("D6")).as_deref(), Some("2"));
        assert_eq!(s.selection().to_string(), "D5:E6");
        // Copy marquee survives a paste, so it can be pasted again.
        assert!(s.clip_range().is_some());

        // Pasting into a 4x2 selection tiles the 2x2 block twice.
        s.select(at("G1"), false);
        s.select(at("H4"), true);
        s.paste(None);
        assert_eq!(s.input(at("H3")).as_deref(), Some("=G3*$A$1"));
        s.undo();
        assert_eq!(s.input(at("H3")), None);
    }

    #[test]
    fn cut_paste_moves_cells_verbatim_once() {
        let mut s = state();
        s.set_cell(at("A1"), "3").unwrap();
        s.set_cell(at("B1"), "=A1+1").unwrap();
        s.select(at("B1"), false);
        s.copy(true);
        s.select(at("B3"), false);
        s.paste(None);
        assert_eq!(s.input(at("B1")), None);
        assert_eq!(s.input(at("B3")).as_deref(), Some("=A1+1"));
        assert_eq!(s.clip_range(), None);
        s.undo();
        assert_eq!(s.input(at("B1")).as_deref(), Some("=A1+1"));
        assert_eq!(s.input(at("B3")), None);
    }

    #[test]
    fn pastes_external_text_and_overwrites_blanks() {
        let mut s = state();
        s.set_cell(at("B2"), "old").unwrap();
        s.select(at("A2"), false);
        s.paste(Some("name\tqty\n\"a, b\"\t\n=1+1\t3\n"));
        assert_eq!(s.input(at("B2")).as_deref(), Some("qty"));
        assert_eq!(s.input(at("A3")).as_deref(), Some("a, b"));
        assert_eq!(s.input(at("B3")), None, "blank in the paste clears");
        assert_eq!(s.value(at("A4")), Some(&CellValue::Number(2.0)));
        assert_eq!(s.selection().to_string(), "A2:B4");
    }

    #[test]
    fn paste_while_editing_inserts_text() {
        let mut s = state();
        s.type_text("=");
        s.paste(Some("SUM(A1:A3)\n"));
        assert_eq!(s.formula_text(), "=SUM(A1:A3)");
        s.paste(Some("+1\r\n+2\r\n"));
        assert_eq!(s.formula_text(), "=SUM(A1:A3)+1\n+2");
    }

    #[test]
    fn column_widths_drive_horizontal_scrolling() {
        let mut s = state(); // 10 rows x 480px: five default columns
        assert_eq!(s.visible_cols(), 5);
        s.set_col_width(1, 300.);
        assert_eq!(s.visible_cols(), 2); // A + wide B; C would overflow
        assert_eq!(s.col_offset(3), 96. + 300. + 96.);
        s.select(at("D1"), false);
        // Showing D fully: B + C + D is 492px, too wide for 480, so start at C.
        assert_eq!(s.origin(), at("C1"));
        assert_eq!(s.col_offset(0), -(96. + 300.));
        s.select(at("E1"), false); // C..E is 288px: already visible
        assert_eq!(s.origin(), at("C1"));
        s.select(at("A1"), false);
        assert_eq!(s.origin(), at("A1"));
        // Widths snap to whole pixels, hide below the minimum, and reset to
        // default.
        s.set_col_width(1, MIN_COL_WIDTH + 0.4);
        assert_eq!(s.col_width(1), MIN_COL_WIDTH);
        s.set_col_width(1, 2.4);
        assert!(s.is_col_hidden(1));
        s.set_col_width(1, s.default_col_width());
        assert!(!s.is_col_hidden(1));
        assert_eq!(s.book.col_widths(s.sheet()).count(), 0);
        // The last columns stay reachable but the view cannot pass them.
        s.scroll_by(0, i64::from(MAX_COLS));
        assert_eq!(s.origin().col, MAX_COLS - 5);
    }

    #[test]
    fn row_heights_drive_vertical_scrolling_and_undo() {
        let mut s = state(); // 10 default rows of 20px
        assert_eq!(s.visible_rows(), 10);
        assert_eq!(s.row_height(3), DEFAULT_ROW_H);
        let before = s.row_height_setting(1);
        s.set_row_height(1, 120.);
        s.record_row_resize(1, before);
        assert_eq!(s.row_height(1), 120.);
        assert_eq!(
            s.row_height_setting(1),
            Some(RowHeight::custom(90.)),
            "stored in points"
        );
        assert_eq!(s.visible_rows(), 5); // 20 + 120 + 3 * 20 = 200
        assert_eq!(s.row_offset(2), 140.);
        assert_eq!(s.row_span(0, 3), 160.);
        assert_eq!(s.rows_on_screen(220.), (0..6).collect::<Vec<_>>());
        assert_eq!(s.rows_on_screen(230.), (0..7).collect::<Vec<_>>());
        s.select(at("A7"), false);
        // Rows 2 to 7 are 220px of the 200: rows 1 and 2 must scroll off
        // to show row 7.
        assert_eq!(s.origin(), at("A3"));
        s.select(at("A1"), false);
        assert_eq!(s.origin(), at("A1"));
        s.scroll_by(1, 0);
        assert_eq!(s.row_offset(0), -20.);
        assert_eq!(s.row_offset(2), 120., "the tall row is above");

        // The resize is one undo step, and hidden rows take no space.
        s.undo();
        assert_eq!(s.row_height(1), DEFAULT_ROW_H);
        s.redo();
        assert_eq!(s.row_height(1), 120.);
        s.book.set_row_hidden(s.sheet(), 1, true);
        assert_eq!(s.shown_row_height(1), 0.);
        assert_eq!(s.row_span(0, 3), 40.);
        assert_eq!(s.visible_rows(), 10);
        s.book.set_row_hidden(s.sheet(), 1, false);

        // Heights snap to whole pixels, hide below the minimum, and dragging
        // to the default height still counts as set.
        s.set_row_height(1, 0.4);
        assert!(s.is_row_hidden(1));
        s.set_row_height(1, DEFAULT_ROW_H);
        assert!(!s.is_row_hidden(1));
        assert_eq!(s.row_height_setting(1), Some(RowHeight::custom(15.)));
        // Fitting to nothing clears it, and is undoable.
        s.fit_row_height(1, None);
        assert_eq!(s.row_height_setting(1), None);
        s.fit_row_height(1, Some(44.));
        assert_eq!(s.row_height_setting(1), Some(RowHeight::fitted(33.)));
        assert_eq!(s.row_height(1), 44.);
        s.undo();
        assert_eq!(s.row_height_setting(1), None);
        // The last rows stay reachable but the view cannot pass them.
        s.scroll_by(i64::from(MAX_ROWS), 0);
        assert_eq!(s.origin().row, MAX_ROWS - 10);
        // A sheet default applies to rows without a height of their own.
        s.book.set_default_row_height(s.sheet(), Some(30.));
        assert_eq!(s.default_row_height(), 40.);
        assert_eq!(s.row_height(5), 40.);
        assert_eq!(s.visible_rows(), 5);
    }

    #[test]
    fn column_resizes_are_undoable_as_one_step() {
        let mut s = state();
        let before = s.col_width_setting(1);
        s.set_col_width(1, 150.);
        s.set_col_width(1, 200.);
        s.record_col_resize(1, before);
        assert_eq!(s.col_width(1), 200.);
        s.undo();
        assert_eq!(s.col_width(1), 96.);
        s.redo();
        assert_eq!(s.col_width(1), 200.);
        s.fit_col_width(1, 50.);
        assert_eq!(s.col_width(1), 50.);
        s.undo();
        assert_eq!(s.col_width(1), 200.);
        // Nothing to record when nothing changed.
        let depth = s.undo.len();
        s.record_col_resize(1, s.col_width_setting(1));
        assert_eq!(s.undo.len(), depth);
    }

    #[test]
    fn rich_text_with_larger_or_raised_runs_fits_its_row() {
        use zcel_core::{FontSize, RunFont, TextRun, VertAlign};
        let mut s = state();
        let sheet = s.sheet();
        let run = |text: &str, font: Option<RunFont>| TextRun {
            text: text.to_owned(),
            font,
        };
        let rich = |runs| RichText {
            runs,
            phonetic: String::new(),
        };
        // A1 has a run of 20 points, A2 a superscript, A3 only bold runs.
        let big = RunFont {
            size: Some(FontSize::from_points(20.)),
            ..RunFont::default()
        };
        let raised = RunFont {
            vert_align: VertAlign::Superscript,
            ..RunFont::default()
        };
        let bold = RunFont {
            bold: true,
            ..RunFont::default()
        };
        s.book.load_rich(
            sheet,
            at("A1"),
            &rich(vec![run("small ", None), run("Big", Some(big))]),
        );
        s.book.load_rich(
            sheet,
            at("A2"),
            &rich(vec![run("mc", None), run("2", Some(raised))]),
        );
        s.book.load_rich(
            sheet,
            at("A3"),
            &rich(vec![run("bold", Some(bold)), run(" not", None)]),
        );
        let mut asked = Vec::new();
        s.fit_rows(
            |_, _, _| panic!("no plain text to measure"),
            |runs, _, width| {
                asked.push((runs.text(), width));
                Some(if runs.text() == "small Big" { 40. } else { 26. })
            },
            |_, _, _, _| panic!("no turned text to measure"),
        );
        // Neither wraps: each is measured on one line.
        asked.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            asked,
            [("mc2".to_owned(), None), ("small Big".to_owned(), None)]
        );
        assert_eq!(s.row_height(0), 40.);
        assert_eq!(s.row_height(1), 26.);
        assert_eq!(s.row_height_setting(2), None, "bold runs are no taller");
    }

    /// Turned text is ten points a letter tall here.
    fn fit_turned(s: &mut GridState) {
        s.fit_rows(
            |_, _, _| 20.,
            |_, _, _| None,
            |text, _, _, _| 10. * text.chars().count() as f32,
        );
    }

    fn turn(s: &mut GridState, range: &str, rotation: Rotation) {
        let patch = zcel_core::StylePatch {
            rotation: Some(rotation),
            ..zcel_core::StylePatch::default()
        };
        let sheet = s.sheet();
        s.book.set_style(sheet, CellRange::single(at(range)), patch);
        s.revision += 1;
    }

    #[test]
    fn a_row_grows_with_its_turned_text_unless_someone_set_its_height() {
        let mut s = state();
        let points = |s: &GridState, row| s.row_height_setting(row).map(|h| h.points);
        s.set_cell(at("A1"), "Heading").unwrap();
        fit_turned(&mut s);
        assert_eq!(points(&s, 0), None, "level");
        turn(&mut s, "A1", Rotation::Degrees(45));
        fit_turned(&mut s);
        assert_eq!(points(&s, 0), Some(70.), "the angle was set");
        assert!(s.row_turns(0) && !s.row_turns(1));
        s.select(at("A1"), false);
        s.type_text("Longer heading");
        s.commit();
        fit_turned(&mut s);
        assert_eq!(points(&s, 0), Some(140.), "longer text was typed");
        s.undo();
        fit_turned(&mut s);
        assert_eq!(points(&s, 0), Some(70.));
        turn(&mut s, "A1", Rotation::None);
        fit_turned(&mut s);
        assert_eq!(points(&s, 0), None, "level again");
        // Indented text stays level whatever its angle.
        turn(&mut s, "A1", Rotation::Stacked);
        s.set_row_height(0, 30.);
        fit_turned(&mut s);
        assert_eq!(s.row_height(0), 30.);
    }

    #[test]
    fn a_row_keeps_its_files_height_until_its_turned_text_changes() {
        let mut s = state();
        let sheet = s.sheet();
        s.set_cell(at("A1"), "Heading").unwrap();
        s.set_cell(at("B1"), "=A9").unwrap();
        s.set_cell(at("A2"), "Heading").unwrap();
        for cell in ["A1", "B1", "A2"] {
            turn(&mut s, cell, Rotation::Degrees(90));
        }
        // The first row has a height in the file, fitted by another
        // program; the second has none.
        let filed = Some(RowHeight::fitted(33.));
        s.book.set_row_height(sheet, 0, filed);
        fit_turned(&mut s);
        assert_eq!(s.row_height_setting(0), filed);
        assert_eq!(s.row_height_setting(1), Some(RowHeight::fitted(70.)));
        // Neither a change elsewhere nor a formula's new result fits it.
        s.set_cell(at("A9"), "a result much longer than the heading")
            .unwrap();
        s.revision += 1;
        fit_turned(&mut s);
        assert_eq!(s.row_height_setting(0), filed);
        s.set_cell(at("A1"), "Head").unwrap();
        s.set_cell(at("B1"), "x").unwrap();
        s.revision += 1;
        fit_turned(&mut s);
        assert_eq!(s.row_height_setting(0), Some(RowHeight::fitted(40.)));
    }

    /// Excel fits a row again for the font, the format and the alignment
    /// of its cells, and not for their fill, their borders, whether they
    /// are locked or the width of their column.
    #[test]
    fn only_what_changes_a_text_s_height_fits_its_row_again() {
        use zcel_core::{Border, Color, StylePatch};
        let patched = |patch: StylePatch| {
            move |s: &mut GridState| {
                let sheet = s.sheet();
                s.book.set_style(sheet, CellRange::single(at("A1")), patch);
                s.revision += 1;
            }
        };
        let plain = StylePatch::default;
        type Change = Box<dyn Fn(&mut GridState)>;
        let changes: [(&str, Change, bool); 8] = [
            ("zoom", Box::new(|s| s.set_zoom(1.7)), true),
            ("column", Box::new(|s| s.set_col_width(0, 200.)), true),
            (
                "fill",
                Box::new(patched(StylePatch {
                    fill: Some(Some(Color::rgb(0xff_0000))),
                    ..plain()
                })),
                true,
            ),
            (
                "border",
                Box::new(patched(StylePatch::borders(Some(Border::thin())))),
                true,
            ),
            (
                "unlock",
                Box::new(patched(StylePatch {
                    unlocked: Some(true),
                    ..plain()
                })),
                true,
            ),
            (
                "bold",
                Box::new(patched(StylePatch {
                    bold: Some(true),
                    ..plain()
                })),
                false,
            ),
            (
                "side",
                Box::new(patched(StylePatch {
                    h_align: Some(zcel_core::HAlign::Right),
                    ..plain()
                })),
                false,
            ),
            (
                "angle",
                Box::new(|s| turn(s, "A1", Rotation::Degrees(60))),
                false,
            ),
        ];
        for (what, change, keeps) in changes {
            let mut s = state();
            s.set_cell(at("A1"), "Heading").unwrap();
            turn(&mut s, "A1", Rotation::Degrees(45));
            let sheet = s.sheet();
            let filed = Some(RowHeight::fitted(80.05));
            s.book.set_row_height(sheet, 0, filed);
            fit_turned(&mut s);
            assert_eq!(s.row_height_setting(0), filed);
            change(&mut s);
            fit_turned(&mut s);
            assert_eq!(s.row_height_setting(0) == filed, keeps, "{what}");
        }
    }

    #[test]
    fn undo_gives_a_row_of_turned_text_the_height_of_its_file_back() {
        let mut s = state();
        for (cell, text) in [("A1", "Heading"), ("A2", "Another")] {
            s.set_cell(at(cell), text).unwrap();
            turn(&mut s, cell, Rotation::Degrees(45));
        }
        let sheet = s.sheet();
        let filed = Some(RowHeight::fitted(80.05));
        s.book.set_row_height(sheet, 0, filed);
        s.book.set_row_height(sheet, 1, filed);
        fit_turned(&mut s);
        s.select(at("A1"), false);
        let steps: [fn(&mut GridState); 3] = [
            |s| s.toggle_rotation(Rotation::Degrees(90)),
            |s| s.type_text("A longer heading"),
            GridState::fit_selected_rows,
        ];
        for step in steps {
            step(&mut s);
            assert!(s.commit());
            fit_turned(&mut s);
            assert_ne!(s.row_height_setting(0), filed);
            assert_eq!(s.row_height_setting(1), filed);
            s.undo();
            fit_turned(&mut s);
            assert_eq!(s.row_height_setting(0), filed);
        }
    }

    #[test]
    fn fitting_a_group_s_rows_leaves_the_others_of_a_sheet_not_yet_shown() {
        let mut s = state();
        let first = s.sheet();
        let second = s.book.add_sheet(None, None).unwrap();
        let filed = Some(RowHeight::fitted(33.));
        for sheet in [first, second] {
            for cell in ["A1", "A2"] {
                s.book.set_input(sheet, at(cell), "Heading").unwrap();
                let patch = zcel_core::StylePatch {
                    rotation: Some(Rotation::Degrees(90)),
                    ..zcel_core::StylePatch::default()
                };
                let range = CellRange::single(at(cell));
                s.book.set_style(sheet, range, patch);
            }
            for row in 0..2 {
                s.book.set_row_height(sheet, row, filed);
            }
        }
        s.revision += 1;
        fit_turned(&mut s);
        s.group_all_sheets();
        s.select(at("A1"), false);
        s.fit_selected_rows();
        s.switch_sheet(second);
        fit_turned(&mut s);
        let heights = [0, 1].map(|row| s.row_height_setting(row));
        assert_eq!(heights, [Some(RowHeight::fitted(70.)), filed]);
    }

    #[test]
    fn wrapped_text_fits_its_rows_until_someone_sets_them() {
        use zcel_core::StylePatch;
        let mut s = state();
        s.set_cell(at("A1"), "a long line of text").unwrap();
        s.set_cell(at("A2"), "short").unwrap();
        s.set_cell(at("B2"), "wrapped too").unwrap();
        s.select(at("A1"), false);
        s.select(at("B2"), true);
        s.set_style(StylePatch {
            wrap: Some(true),
            ..StylePatch::default()
        });
        // Two lines for A1, three for B2, as a measurer might say.
        let lines = |text: &str| {
            if text.len() > 10 {
                if text.len() > 15 { 2. } else { 3. }
            } else {
                1.
            }
        };
        // A row is as tall as its lines, with nothing over, as in Excel.
        let measure = |text: &str, _: &CellStyle, _: f32| lines(text) * 20.;
        let (revision, depth) = (s.revision(), s.undo.len());
        s.fit_wrapped_rows(measure);
        assert_eq!(s.row_height(0), 40.);
        assert_eq!(s.row_height(1), 60.);
        assert_eq!(s.row_height_setting(0), Some(RowHeight::fitted(30.)));
        assert_eq!(s.revision(), revision, "fitting is not a change");
        assert_eq!(s.undo.len(), depth, "nor an undo step");
        // No row grows past the tallest Excel has.
        let mut tall = state();
        tall.set_cell(at("A1"), "a").unwrap();
        tall.set_style(StylePatch {
            wrap: Some(true),
            ..StylePatch::default()
        });
        tall.fit_wrapped_rows(|_, _, _| 9000.);
        assert_eq!(tall.row_height_setting(0), Some(RowHeight::fitted(409.5)));

        // Unwrapping lets the rows go back; a row someone resized stays.
        s.select(at("A2"), false);
        s.select(at("B2"), true);
        s.set_style(StylePatch {
            wrap: Some(false),
            ..StylePatch::default()
        });
        s.fit_wrapped_rows(measure);
        assert_eq!(s.row_height(1), DEFAULT_ROW_H);
        assert_eq!(s.row_height(0), 40.);
        let before = s.row_height_setting(0);
        s.set_row_height(0, 30.);
        s.record_row_resize(0, before);
        s.fit_wrapped_rows(measure);
        assert_eq!(s.row_height(0), 30., "custom heights are kept");
        s.undo();
        s.fit_wrapped_rows(measure);
        assert_eq!(s.row_height(0), 40.);
    }

    /// Heights Excel fitted, by its own measure of the text, stay a file's
    /// at any zoom until something in the row changes.
    #[test]
    fn fitted_heights_of_a_file_stay_until_their_row_changes() {
        use zcel_core::StylePatch;
        for zoom in [1., 1.75] {
            let mut s = state();
            for (cell, text) in [("A1", "wrapped"), ("A2", "wrapped"), ("A3", "hidden")] {
                s.set_cell(at(cell), text).unwrap();
            }
            s.select(at("A1"), false);
            s.select(at("A4"), true);
            s.set_style(StylePatch {
                wrap: Some(true),
                ..StylePatch::default()
            });
            let sheet = s.sheet();
            let file = [29.2, 43.7, 26.2].map(|p| Some(RowHeight::fitted(p)));
            for (row, height) in (0..).zip(file) {
                s.book.set_row_height(sheet, row, height);
            }
            s.book
                .set_line_hidden(sheet, zcel_core::Axis::Rows, 2, true);
            let measure = |text: &str, _: &CellStyle, _: f32| text.len() as f32 * 7. * zoom;
            let heights = |s: &GridState| [0, 1, 2].map(|row| s.row_height_setting(row));
            s.set_zoom(zoom);
            s.fit_wrapped_rows(measure);
            assert_eq!(heights(&s), file, "shown at {zoom}");
            s.set_zoom(1.3);
            s.fit_wrapped_rows(measure);
            assert_eq!(heights(&s), file, "zoomed from {zoom}");
            // A change fits its row alone, and undo brings the file's back.
            let longer = CellInput::text("wrapped over many more lines");
            s.apply_inputs_with(vec![(sheet, at("A1"), longer)], None);
            s.fit_wrapped_rows(measure);
            assert_ne!(heights(&s)[0], file[0]);
            assert_eq!(heights(&s)[1..], file[1..]);
            s.undo();
            s.fit_wrapped_rows(measure);
            assert_eq!(heights(&s), file, "undone at {zoom}");
            // Asked to fit a row, zcel does so by its own measure.
            s.fit_row_height(1, Some(60.));
            s.fit_wrapped_rows(|_, _, _| 60.);
            assert_ne!(heights(&s)[1], file[1]);
            assert_eq!(heights(&s)[0], file[0]);
        }
    }

    #[test]
    fn the_grid_is_sized_by_the_books_default_font() {
        use zcel_core::{DefaultFont, FontFamily, FontSize};
        let mut s = GridState::new(Book::new());
        // Calibri 11, Excel's default before Aptos Narrow and as wide and
        // as tall: 64 by 20 pixel cells under 20 pixel headers, beside
        // row headers of three digits.
        let (revision, depth) = (s.revision(), s.undo.len());
        s.set_font_metrics(FontMetrics::CALIBRI, 1.);
        assert_eq!(s.default_col_width(), 64.);
        assert_eq!(s.default_row_height(), 20.);
        assert_eq!((s.header_width(), s.header_height()), (26., 20.));
        assert_eq!(s.revision(), revision, "sizing is not a change");
        assert_eq!(s.undo.len(), depth, "nor an undo step");
        // Zoomed, cells and headers grow together.
        s.set_zoom(2.);
        assert_eq!((s.default_col_width(), s.default_row_height()), (128., 40.));
        assert_eq!((s.header_width(), s.header_height()), (52., 40.));
        s.set_zoom(1.);

        // A book in Calibri 16 has rows of 21 points and columns of
        // eight 11-pixel digits, as Excel gives it, whatever row height
        // the file was saved with on another screen.
        s.book.set_default_font(DefaultFont {
            family: FontFamily::named("Calibri"),
            size: FontSize::from_points(16.),
            row_points: 20.4,
        });
        s.set_font_metrics(FontMetrics::CALIBRI, 1.);
        assert_eq!(s.book.default_font().row_points, 21.);
        assert_eq!(s.default_row_height(), 28.);
        assert_eq!(s.default_col_width(), 96.);
        assert_eq!((s.header_width(), s.header_height()), (40., 28.));
        // A row someone gave a height keeps it.
        s.set_row_height(2, 30.);
        s.set_font_metrics(FontMetrics::CALIBRI, 1.);
        assert_eq!(s.row_height(2), 30.);
    }

    #[test]
    fn a_sheets_default_column_width_is_the_one_its_file_gives() {
        use zcel_core::DefaultColWidth;
        let mut s = GridState::new(Book::new());
        s.set_font_metrics(FontMetrics::CALIBRI, 1.);
        let sheet = s.sheet();
        let set = |s: &mut GridState, base, width| {
            s.book
                .set_default_col_width(sheet, DefaultColWidth { base, width });
        };
        // Measured in Excel 365 at 175 % with a 13-pixel digit: a base
        // of 10 digits is 144 pixels, 5 is 80 and 12 is 168, padded and
        // rounded up to eight as the default eight are; a default width
        // is a stored width, 12 is 156 pixels, and wins over the base.
        let wide = |s: &mut GridState| {
            s.set_digit_width(13.);
            s.default_col_width()
        };
        set(&mut s, Some(10), None);
        assert_eq!(wide(&mut s), 144.);
        set(&mut s, Some(5), None);
        assert_eq!(wide(&mut s), 80.);
        set(&mut s, Some(12), None);
        assert_eq!(wide(&mut s), 168.);
        set(&mut s, None, Some(12.));
        assert_eq!(wide(&mut s), 156.);
        set(&mut s, Some(12), Some(9.));
        assert_eq!(wide(&mut s), 117.);
        set(&mut s, Some(10), Some(8.832_031));
        assert_eq!(wide(&mut s), 115., "as Excel for Mac writes it");

        // At 100 %: Excel for Mac's 8.83 is 62 pixels, its base of 10 is 80.
        s.set_digit_width(7.);
        assert_eq!(s.default_col_width(), 62.);
        assert_eq!(s.col_width(3), 62.);
        set(&mut s, Some(10), None);
        assert_eq!(s.default_col_width(), 80.);
        // Columns of the default width stay without one of their own.
        s.set_col_width(1, 80.);
        assert_eq!(s.book.col_width(sheet, 1), None);
        set(&mut s, None, None);
        assert_eq!(s.default_col_width(), 64.);
    }

    /// Excel 365 on a 168 dpi screen, 2026-12-27: `Range.Width` of a
    /// column whose file stores the width, in device pixels.
    #[test]
    fn columns_are_whole_pixels_of_the_screen_as_wide_as_excels() {
        let mut s = GridState::new(Book::new());
        let sheet = s.sheet();
        s.set_font_metrics(FontMetrics::CALIBRI, 1.75);
        let device = |w: f32| (w * 1.75 * 1000.).round() / 1000.;
        assert_eq!(device(s.default_col_width()), 120.);
        let excels = [
            (9.140_625, 119.),
            (8.710_937_5, 113.),
            (10.710_937_5, 139.),
            (5.5, 71.),
            (12., 156.),
            (12.5, 162.),
            (20., 260.),
            (3.2, 42.),
            (15.285_156, 199.),
            (9.230_469, 120.),
        ];
        for (stored, wide) in excels {
            s.book.set_col_width(sheet, 1, Some(stored));
            assert_eq!(device(s.col_width(1)), wide, "{stored}");
        }
        // The default column of other screens, by the same rule.
        for (scale, wide) in [(1., 64.), (1.25, 80.), (1.5, 96.), (2., 136.)] {
            s.set_font_metrics(FontMetrics::CALIBRI, scale);
            assert_eq!(s.default_col_width() * scale, wide, "{scale}");
        }
    }

    #[test]
    fn a_screen_changes_no_width_but_one_that_is_dragged() {
        let mut s = GridState::new(Book::new());
        let sheet = s.sheet();
        s.set_font_metrics(FontMetrics::CALIBRI, 1.);
        s.book.set_col_width(sheet, 1, Some(9.140_625));
        for scale in [1.25, 1.5, 1.75, 2., 1.] {
            s.set_font_metrics(FontMetrics::CALIBRI, scale);
            // Dragged nowhere, a column keeps what the file says.
            let (was, bare) = (s.col_width(1), s.col_width(2));
            s.set_col_width(1, was);
            s.set_col_width(2, bare);
            assert_eq!(s.book.col_width(sheet, 1), Some(9.140_625));
            assert_eq!(s.book.col_width(sheet, 2), None);
            // Nor does it change when it is dragged off and back.
            let before = s.col_width_setting(1);
            let steps = s.undo.len();
            s.set_col_width(1, was + 30.);
            s.set_col_width(1, was);
            s.record_col_resize(1, before);
            assert_eq!(s.book.col_width(sheet, 1), Some(9.140_625), "{scale}");
            assert_eq!(s.undo.len(), steps);
            // Dragged, it stands where it was let go, to a pixel.
            s.set_col_width(3, 100.);
            assert!((s.col_width(3) - 100.).abs() <= 0.5 / scale);
        }
    }

    #[test]
    fn a_file_opened_and_saved_at_175_percent_keeps_its_widths() {
        let dir = tempfile::tempdir().unwrap();
        let (first, second) = (dir.path().join("a.xlsx"), dir.path().join("b.xlsx"));
        let mut book = Book::new();
        let sheet = GridState::new(book.clone()).sheet();
        let widths = [9.140_625, 8.710_937_5, 5.5, 3.199_218_8, 0.5];
        for (col, width) in (0..).zip(widths) {
            book.set_col_width(sheet, col, Some(width));
        }
        zcel_io::save(&book, sheet, &first).unwrap();
        let mut s = GridState::new(zcel_io::load(&first).unwrap().book);
        s.set_font_metrics(FontMetrics::CALIBRI, 1.75);
        s.set_viewport(400., 600.);
        zcel_io::save(&s.book, s.sheet(), &second).unwrap();
        let again = zcel_io::load(&second).unwrap().book;
        let sheet = GridState::new(again.clone()).sheet();
        for (col, width) in (0..).zip(widths) {
            assert_eq!(again.col_width(sheet, col), Some(width));
        }
        assert_eq!(again.col_width(sheet, 5), None);
        assert_eq!(again.default_col_width(sheet).width, None);
    }

    #[test]
    fn paper_and_pictures_are_laid_out_alike_on_every_screen() {
        let mut s = GridState::new(Book::new());
        let sheet = s.sheet();
        s.set_font_metrics(FontMetrics::CALIBRI, 1.);
        s.book.set_col_width(sheet, 1, Some(12.));
        s.set_view_mode(zcel_core::SheetViewMode::PageLayout);
        let seen = |s: &GridState| {
            let pages = s.page_axes().unwrap();
            (pages, s.col_width(0), s.col_width(1), s.screen_geometry())
        };
        let before = seen(&s);
        s.set_font_metrics(FontMetrics::CALIBRI, 1.75);
        assert!(before == seen(&s));
    }

    #[test]
    fn row_headers_widen_as_longer_row_numbers_scroll_into_view() {
        let mut s = GridState::new(Book::new());
        s.set_font_metrics(FontMetrics::CALIBRI, 1.);
        s.set_viewport(10. * DEFAULT_ROW_H, 5. * 64.);
        s.fit_row_header();
        assert_eq!(s.header_width(), 26.);
        // Rows 990 to 999 on screen: still three digits.
        s.scroll_by(989, 0);
        s.fit_row_header();
        assert_eq!(s.header_width(), 26.);
        // Row 1000 comes into view: four.
        s.scroll_by(1, 0);
        s.fit_row_header();
        assert_eq!(s.header_width(), 33.);
        s.scroll_by(i64::from(MAX_ROWS), 0);
        s.fit_row_header();
        assert_eq!(s.header_width(), 54., "seven digits for row 1048576");
        s.scroll_by(-i64::from(MAX_ROWS), 0);
        s.fit_row_header();
        assert_eq!(s.header_width(), 26.);
    }

    #[test]
    fn row_headers_fit_the_last_row_drawn_past_hidden_and_frozen_rows() {
        let mut s = GridState::new(Book::new());
        s.set_font_metrics(FontMetrics::CALIBRI, 1.);
        let sheet = s.sheet();
        s.set_viewport(10. * DEFAULT_ROW_H, 5. * 64.);
        // Rows 991 to 995 hidden: from row 990 the screen shows rows 990
        // and 996 to 1004, so the headers need four digits.
        for row in 990..995 {
            s.book.set_row_hidden(sheet, row, true);
        }
        s.scroll_by(989, 0);
        s.fit_row_header();
        assert_eq!(s.header_width(), 33.);
        // Three frozen rows take three of the ten rows' room: from row
        // 990 the scrolling ones end at 996, three digits.
        for row in 990..995 {
            s.book.set_row_hidden(sheet, row, false);
        }
        s.book
            .set_frozen(sheet, zcel_core::Frozen { rows: 3, cols: 0 });
        s.fit_row_header();
        assert_eq!(s.origin().row, 989);
        assert_eq!(s.header_width(), 26.);
        // From row 994 they end at 1000.
        s.scroll_by(4, 0);
        s.fit_row_header();
        assert_eq!(s.header_width(), 33.);
    }

    #[test]
    fn column_widths_are_stored_in_characters() {
        let mut s = state();
        let digit = digit_for_96px_columns();
        s.set_col_width(0, 210.);
        let chars = s.book.col_width(s.sheet(), 0).unwrap();
        // A width is stored as Excel stores it: its pixels in digits of
        // the default font, cut to a 256th of one.
        assert_eq!(chars, (210. / digit * 256.).trunc() / 256.);
        assert_eq!(s.col_width(0), 210., "and comes back as it was set");
        // With a font twice as wide, the same columns hold the same number
        // of digits and are twice as wide; the default column is eight
        // digits and their padding, rounded up to eight pixels.
        s.set_digit_width(2. * digit);
        assert_eq!(s.col_width(0), 420.);
        assert_eq!(s.default_col_width(), 192.);
    }

    #[test]
    fn header_clicks_select_whole_columns_and_rows() {
        let mut s = state();
        s.scroll_by(20, 0);
        s.select_columns(2, false);
        assert_eq!(s.selection().to_string(), "C:C");
        assert_eq!(s.active(), at("C21"), "active cell stays on screen");
        assert_eq!(s.whole_lines(), (true, false));
        s.select_columns(4, true);
        assert_eq!(s.selection().to_string(), "C:E");
        assert_eq!(
            s.origin().row,
            20,
            "extending sideways does not scroll down"
        );
        s.arrow(Direction::Right, true);
        assert_eq!(s.origin().row, 20);

        s.select_rows(29, false);
        assert_eq!(s.selection().to_string(), "30:30");
        assert_eq!(s.whole_lines(), (false, true));
        s.select_rows(27, true);
        assert_eq!(s.selection().to_string(), "28:30");
    }

    #[test]
    fn number_formats_are_undoable_and_decimals_adjust() {
        let mut s = state();
        s.set_cell(at("A1"), "1.5").unwrap();
        s.set_cell(at("A2"), "2").unwrap();
        s.select(at("A2"), true);
        s.set_number_format(NumberFormat::new("$#,##0.00"));
        assert_eq!(s.display(at("A2")).as_deref(), Some("$2.00"));
        s.change_decimals(-1);
        assert_eq!(s.display(at("A1")).as_deref(), Some("$1.5"));
        s.undo();
        s.undo();
        assert_eq!(s.display(at("A1")).as_deref(), Some("1.5"));
        s.redo();
        assert_eq!(s.display(at("A1")).as_deref(), Some("$1.50"));

        // From General, decimals start at what the number shows.
        s.select(at("C1"), false);
        s.type_text("3.25");
        s.confirm(false);
        s.change_decimals(1);
        assert_eq!(s.display(at("C1")).as_deref(), Some("3.250"));
        s.change_decimals(-3);
        assert_eq!(s.display(at("C1")).as_deref(), Some("3"));
    }

    #[test]
    fn sheets_remember_their_own_selection_and_scroll() {
        let mut s = state();
        let first = s.sheet();
        s.select(at("C30"), false);
        s.add_sheet();
        let second = s.sheet();
        assert_ne!(first, second);
        assert_eq!((s.active(), s.origin()), (at("A1"), at("A1")));
        s.type_text("on two");
        s.confirm(true);

        s.cycle_sheet(1); // wraps around to the first sheet
        assert_eq!(s.sheet(), first);
        assert_eq!(s.active(), at("C30"));
        assert_eq!(s.origin().row, 20);
        assert_eq!(s.input(at("A1")), None);
        s.cycle_sheet(-1);
        assert_eq!((s.sheet(), s.active()), (second, at("A2")));
    }

    #[test]
    fn undo_returns_to_the_sheet_it_changed() {
        let mut s = state();
        let first = s.sheet();
        s.type_text("1");
        s.confirm(true);
        s.add_sheet();
        s.undo(); // the sheet
        s.undo(); // the typing
        assert_eq!(s.sheet(), first);
        assert_eq!(s.input(at("A1")), None);
        s.redo();
        assert_eq!(s.input(at("A1")).as_deref(), Some("1"));
    }

    #[test]
    fn adding_a_sheet_is_undoable_and_redo_brings_the_same_sheet_back() {
        let mut s = state();
        let first = s.sheet();
        s.add_sheet();
        let second = s.sheet();
        s.type_text("5");
        s.confirm(true);
        s.undo(); // the typing
        assert_eq!(s.sheet(), second);
        s.undo(); // the sheet
        assert_eq!(s.sheet(), first);
        assert_eq!(s.book.sheet_ids(), vec![first]);
        s.redo();
        assert_eq!(
            s.book.sheet_ids(),
            vec![first, second],
            "the same sheet, same id"
        );
        assert_eq!(s.sheet(), second, "and it is shown");
        s.redo();
        assert_eq!(s.input(at("A1")).as_deref(), Some("5"));
    }

    #[test]
    fn renaming_a_sheet_is_undoable_and_keeps_older_steps() {
        let mut s = state();
        let first = s.sheet();
        s.type_text("5");
        s.confirm(true);
        s.add_sheet();
        let second = s.sheet();
        s.type_text("=Sheet1!A1*2");
        s.confirm(true);
        s.switch_sheet(first);
        s.rename_sheet("Data").unwrap();
        assert_eq!(s.book.sheet_name(first), "Data");
        assert_eq!(
            s.book.input(second, at("A1")).as_deref(),
            Some("=Data!A1*2")
        );
        s.undo();
        assert_eq!(s.book.sheet_name(first), "Sheet1");
        assert_eq!(
            s.book.input(second, at("A1")).as_deref(),
            Some("=Sheet1!A1*2")
        );
        s.undo();
        assert_eq!(
            s.book.input(second, at("A1")),
            None,
            "the older step still undoes"
        );
        s.redo();
        s.redo();
        assert_eq!(s.book.sheet_name(first), "Data");
        assert_eq!(
            s.book.input(second, at("A1")).as_deref(),
            Some("=Data!A1*2")
        );
    }

    #[test]
    fn deleting_a_sheet_keeps_the_history_of_the_others() {
        let mut s = state();
        let first = s.sheet();
        s.type_text("1");
        s.confirm(true);
        s.add_sheet();
        s.type_text("2");
        s.confirm(true);
        s.remove_sheet().unwrap();
        assert_eq!(s.sheet(), first);
        assert_eq!(s.input(at("A1")).as_deref(), Some("1"));
        s.undo();
        assert_eq!(
            s.input(at("A1")),
            None,
            "the step on the first sheet is still there"
        );
        assert!(!s.can_undo(), "the steps on the deleted sheet are not");
    }

    #[test]
    fn undo_keeps_the_last_hundred_steps() {
        let mut s = state();
        for i in 0..120 {
            s.type_text(&i.to_string());
            s.confirm(true);
        }
        assert_eq!(s.undo.kept(), 100);
        for _ in 0..100 {
            s.undo();
        }
        assert!(!s.can_undo());
        assert_eq!(
            s.input(at("A1")).as_deref(),
            Some("0"),
            "the oldest steps are kept as done"
        );
        assert_eq!(s.input(at("A21")).as_deref(), None);
    }

    #[test]
    fn cut_and_paste_moves_cells_between_sheets() {
        let mut s = state();
        let first = s.sheet();
        s.set_cell(at("A1"), "moved").unwrap();
        s.copy(true);
        s.add_sheet();
        let second = s.sheet();
        assert_eq!(s.clip_range(), None, "marquee only shows on its own sheet");
        s.paste(None);
        assert_eq!(s.input(at("A1")).as_deref(), Some("moved"));
        assert_eq!(s.book.input(first, at("A1")), None);
        s.undo();
        assert_eq!(s.sheet(), second);
        assert_eq!(s.book.input(first, at("A1")).as_deref(), Some("moved"));
    }

    #[test]
    fn renaming_and_deleting_sheets() {
        let mut s = state();
        let first = s.sheet();
        s.add_sheet();
        s.type_text("5");
        s.confirm(true);
        assert_eq!(
            s.rename_sheet("a/b"),
            Err(SheetError::InvalidCharacter('/'))
        );
        s.rename_sheet("Data").unwrap();
        assert!(s.can_undo(), "renaming is a step; history stays");

        s.switch_sheet(first);
        s.type_text("=Data!A1*2");
        s.confirm(true);
        assert_eq!(s.display(at("A1")).as_deref(), Some("10"));
        s.cycle_sheet(1);
        s.remove_sheet().unwrap();
        assert_eq!(s.sheet(), first);
        assert_eq!(s.input(at("A1")).as_deref(), Some("=#REF!*2"));
        assert_eq!(s.remove_sheet(), Err(SheetError::LastSheet));
    }

    #[test]
    fn inserting_and_deleting_lines_is_undoable() {
        let mut s = state();
        for (cell, input) in [
            ("A1", "1"),
            ("A2", "2"),
            ("B1", "=SUM(A1:A2)"),
            ("C1", "=A2"),
        ] {
            s.set_cell(at(cell), input).unwrap();
        }
        s.select_rows(1, false);
        s.insert_lines(Axis::Rows).unwrap();
        assert_eq!(s.input(at("A3")).as_deref(), Some("2"));
        assert_eq!(s.input(at("B1")).as_deref(), Some("=SUM(A1:A3)"));
        assert_eq!(
            s.selection().to_string(),
            "2:2",
            "selection covers the new row"
        );

        s.select(at("B1"), false);
        s.select(at("C1"), true);
        s.delete_lines(Axis::Cols).unwrap();
        assert_eq!(s.input(at("A1")).as_deref(), Some("1"));
        assert_eq!(s.book.len(s.sheet()), 2);

        s.undo();
        assert_eq!(s.input(at("C1")).as_deref(), Some("=A3"));
        assert_eq!(s.selection().to_string(), "B1:C1");
        s.undo();
        assert_eq!(s.input(at("A2")).as_deref(), Some("2"));
        assert_eq!(s.input(at("B1")).as_deref(), Some("=SUM(A1:A2)"));
        assert_eq!(s.selection().to_string(), "2:2");
        s.redo();
        assert_eq!(s.input(at("C1")).as_deref(), Some("=A3"));
        s.redo();
        assert_eq!(s.input(at("A1")).as_deref(), Some("1"));
        assert!(!s.is_occupied(at("C1")));

        // A refused insert changes nothing and records nothing.
        s.set_cell(CellRef::new(MAX_ROWS - 1, 0), "last").unwrap();
        let undo_depth = s.undo.len();
        assert_eq!(
            s.insert_lines(Axis::Rows),
            Err(LinesError::WouldPushOff(Axis::Rows))
        );
        assert_eq!(s.undo.len(), undo_depth);
    }

    #[test]
    fn jump_uses_data_edges() {
        let mut s = state();
        for r in ["A1", "A2", "A3"] {
            s.set_cell(at(r), "x").unwrap();
        }
        s.jump(Direction::Down, true);
        assert_eq!(s.selection().to_string(), "A1:A3");
        s.jump(Direction::Down, false); // from the active cell, A1
        assert_eq!(s.selection().to_string(), "A3");
        s.jump(Direction::Down, false);
        assert_eq!(s.active(), CellRef::new(MAX_ROWS - 1, 0));
    }

    #[test]
    fn sheets_duplicate_move_hide_and_colour_with_undo() {
        let mut s = state();
        let first = s.sheet();
        s.set_cell(at("A1"), "=1+1").unwrap();
        s.select(at("A1"), false);
        s.toggle_font(FontToggle::Bold);
        s.duplicate_sheet().unwrap();
        let copy = s.sheet();
        assert_ne!(copy, first);
        assert_eq!(s.book.sheet_name(copy), "Sheet1 (2)");
        assert_eq!(s.input(at("A1")).as_deref(), Some("=1+1"));
        assert_eq!(s.value(at("A1")), Some(&CellValue::Number(2.)));
        assert!(s.style_at(at("A1")).bold);
        assert_eq!(s.book.sheet_ids(), [first, copy]);
        s.move_sheet(copy, 0);
        assert_eq!(s.book.sheet_ids(), [copy, first]);
        s.undo();
        assert_eq!(s.book.sheet_ids(), [first, copy]);
        s.set_tab_color(Some(zcel_core::Color::rgb(0xFF0000)));
        assert_eq!(
            s.book.tab_color(copy),
            Some(zcel_core::Color::rgb(0xFF0000))
        );
        s.hide_sheet().unwrap();
        assert_eq!(s.sheet(), first);
        assert_eq!(s.hidden_sheets().len(), 1);
        assert_eq!(s.book.visible_sheet_ids(), [first]);
        assert!(s.hide_sheet().is_err(), "the last tab stays");
        s.undo();
        assert_eq!(s.book.visible_sheet_ids(), [first, copy]);
        s.redo();
        s.unhide_sheet(copy);
        assert_eq!(s.sheet(), copy);
        s.undo();
        assert_eq!(s.hidden_sheets().len(), 1);
        s.undo(); // hide
        s.undo(); // colour
        assert_eq!(s.book.tab_color(copy), None);
        s.undo(); // duplicate
        assert_eq!(s.book.sheet_ids(), [first]);
    }

    #[test]
    fn zoom_scales_rows_and_columns_but_not_what_files_store() {
        let mut s = state();
        let (row, col) = (s.row_height(0), s.col_width(0));
        s.set_col_width(2, 150.);
        s.record_col_resize(2, None);
        let chars = s.col_width_setting(2).unwrap().chars;
        s.zoom_by(10); // 200%
        assert_eq!(s.zoom(), 2.);
        assert_eq!(s.row_height(0), row * 2.);
        assert_eq!(s.col_width(0), col * 2.);
        assert_eq!(s.col_width(2), 300.);
        assert_eq!(
            s.col_width_setting(2),
            Some(ColWidth::custom(chars)),
            "the stored width is unchanged"
        );
        // Resizing while zoomed stores the natural size.
        s.set_col_width(3, 300.);
        s.record_col_resize(3, None);
        assert!((s.col_width_setting(3).unwrap().chars - chars).abs() < 0.01);
        s.set_zoom(0.1);
        assert_eq!(s.zoom(), MIN_ZOOM);
        s.set_zoom(1.);
        assert_eq!(s.row_height(0), row);
    }

    #[test]
    fn move_or_copy_puts_the_sheet_or_a_copy_before_another() {
        let mut book = Book::new();
        book.add_sheet(Some("Two"), None).unwrap();
        book.add_sheet(Some("Three"), None).unwrap();
        let mut s = GridState::new(book);
        let names = |s: &GridState| -> Vec<String> {
            let ids = s.book.sheet_ids();
            ids.iter()
                .map(|i| s.book.sheet_name(*i).to_owned())
                .collect()
        };
        // The first sheet before the third, and to the end.
        s.move_sheet_before(2);
        assert_eq!(names(&s), ["Two", "Sheet1", "Three"]);
        s.move_sheet_before(3);
        assert_eq!(names(&s), ["Two", "Three", "Sheet1"]);
        s.move_sheet_before(0);
        assert_eq!(names(&s), ["Sheet1", "Two", "Three"]);
        s.move_sheet_before(1);
        assert_eq!(
            names(&s),
            ["Sheet1", "Two", "Three"],
            "before the next: as it is"
        );
        // A copy before the third, shown, and one at the end.
        s.set_cell(CellRef::new(0, 0), "kept").unwrap();
        s.copy_sheet_to(2).unwrap();
        assert_eq!(names(&s), ["Sheet1", "Two", "Sheet1 (2)", "Three"]);
        assert_eq!(s.book.sheet_name(s.sheet()), "Sheet1 (2)");
        assert_eq!(s.display(CellRef::new(0, 0)).as_deref(), Some("kept"));
        s.copy_sheet_to(9).unwrap();
        assert_eq!(names(&s).last().map(String::as_str), Some("Sheet1 (3)"));
        s.undo();
        s.undo();
        assert_eq!(names(&s), ["Sheet1", "Two", "Three"]);
        s.redo();
        assert_eq!(names(&s), ["Sheet1", "Two", "Sheet1 (2)", "Three"]);
    }

    #[test]
    fn hidden_sheets_have_no_tab_and_are_skipped() {
        let mut book = Book::new();
        let first = book.first_sheet();
        let hidden = book.add_sheet(Some("Hidden"), None).unwrap();
        let third = book.add_sheet(Some("Third"), None).unwrap();
        book.set_sheet_visibility(hidden, zcel_core::SheetVisibility::Hidden)
            .unwrap();
        let mut s = GridState::new(book);
        assert_eq!(s.sheet(), first);
        s.cycle_sheet(1);
        assert_eq!(s.sheet(), third);
        s.cycle_sheet(1);
        assert_eq!(s.sheet(), first);
        s.cycle_sheet(-1);
        assert_eq!(s.sheet(), third);
        s.remove_sheet().unwrap();
        assert_eq!(s.sheet(), first);
        // The hidden sheet does not count as a tab to fall back to.
        assert_eq!(s.remove_sheet(), Err(SheetError::LastSheet));
    }
}
