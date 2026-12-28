//! A workbook: named sheets of cells whose formulas are kept up to date,
//! including formulas that read other sheets.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use crate::entry::EntryLocale;
use crate::formula::{self, CellSource, Expr, FormulaError};
use crate::panes::Frozen;
use crate::{
    Axis, CellRange, CellRef, CellValue, DateSystem, Direction, LineEdit, LineRuns, LinesError,
    LinesMap, MAX_COLS, MAX_ROWS, NumberFormat, SheetId,
};
use crate::{CellPicture, CellStyle, ConditionalRule, DefaultColWidth, StylePatch};

mod apply_names;
mod precision;
mod protection;
mod put_off;
mod r1c1;
mod rich;
mod statistics;
mod styles;
mod subtotal;
mod table_edit;
mod table_presets;
mod table_style_edit;
mod table_styles;
mod tables;
mod text_to_columns;
mod theme;
#[cfg(test)]
mod tool_cases;
mod trace;
mod unfinished;
pub(crate) use rich::text_input;
pub use statistics::{BookStatistics, SheetStatistics, StatisticLine};
pub use styles::StyleEdit;

mod accessibility;
mod advanced_filter;
mod arguments;
mod auto_outline;
mod batch;
mod budget;
mod calc;
mod cell_pictures;
mod cell_style_presets;
mod cell_styles;
mod cells;
mod chart_sheets;
mod compatibility;
mod conditional;
mod consolidate;
mod contents;
mod controls;
mod copies;
mod create_names;
mod custom_views;
mod data_table_calc;
mod data_tables;
mod deps;
mod entered;
mod error_check;
mod error_fix;
mod evaluate;
pub use cell_pictures::picture_place;
use deps::{FastMap, FastSet};
use rich::rich_content;
mod derived;
mod drawing_list;
mod drawings;
mod duplicates;
mod excess;
mod extend;
mod external;
mod filter;
mod forecast_sheet;
mod formula_format;
mod goal_seek;
mod hidden;
mod insert_cells;
mod inspect;
mod kept;
mod line_looks;
mod line_set;
mod links;
mod load;
mod merges;
mod names;
mod notes;
mod outline;
#[cfg(test)]
mod pivot_bare_tests;
mod pivot_calc;
mod pivot_charts;
mod pivot_details;
mod pivot_filters;
mod pivot_formats;
mod pivot_groups;
mod pivot_hand;
mod pivot_items;
mod pivot_manage;
mod pivot_options;
mod pivot_pages;
mod pivot_place;
mod pivot_recommend;
mod pivot_shared;
mod pivot_styles;
mod pivots;
mod print;
mod runs;
mod scenarios;
mod slicer_look;
mod slicers;
mod solver;
mod sort;
mod sparkline_styles;
mod sparklines;
mod spatial;
mod special_cells;
mod spill;
mod split_lines;
mod timeline_look;
mod timelines;
mod validation;
mod value_reads;
mod views;
mod watches;

pub use accessibility::{AccessIssue, AccessPlace, AccessRule, contrast, readable_colors};
pub use advanced_filter::{
    AdvancedFilter, AdvancedFilterEdits, AdvancedFilterError, AdvancedFilterOptions,
    AdvancedFilterUndo, CRITERIA_NAME, EXTRACT_NAME,
};
pub use arguments::ArgumentValue;
pub use batch::{BatchError, BatchUndo, SheetEdit};
pub use calc::{CalcSettings, calc_threads};
pub use cell_styles::{
    MAX_STYLE_NAME, NamedStyle, StyleGroup, StylePart, StyleParts, StylesSnapshot,
};
pub use chart_sheets::CHART_SHEET_SIZE;
pub use compatibility::{CompatFeature, CompatIssue, ExcelVersion};
pub(crate) use conditional::transposed_rule;
pub use conditional::{ConditionalEval, RuleError};
pub use consolidate::{ConsolidateError, Consolidation};
pub use contents::{SheetItem, SheetItemKind, SheetItemPlace};
pub use controls::{Pick, Work};
pub use create_names::{LabelSides, name_from_label};
pub use custom_views::{CustomView, HiddenView, SheetCustomView, ViewsSnapshot, new_guid};
pub use data_table_calc::{DataTableEdit, MakeDataTableError};
pub use data_tables::{DataTable, DataTableError, DataTableInput};
pub use drawings::marked_decorative;
pub use drawings::{
    Anchor, Carried, CarriedPart, CarriedRel, CarriedTarget, Diagram, Drawing, DrawingId,
    DrawingKind, DrawingParts, DrawingSnapshot, Drawings, EMU_PER_PIXEL, Embedded, Follows, Gone,
    LoadedDrawing, Marker, Picture, PictureFormat, Rules,
};
pub use duplicates::{Duplicates, DuplicatesError};
pub use error_check::{ErrorCheck, ErrorCheckOptions, IgnoredError};
pub use evaluate::{FormulaSteps, StepPlace};
pub use excess::{Excess, ExcessCells, SheetLooks};
pub use external::{
    ExternalBook, ExternalBookName, ExternalSheet, ExternalTarget, LinkEdits, LinkUpdate, LinkUse,
    Links,
};
pub use filter::{
    AutoFilter, ColumnFilter, Condition, Criteria, DateGroup, DynamicKind, FilterBounds,
    FilterColors, FilterList, FilterOp, FilterScope, FilterSnapshot, NoButton, ShownLook, SortBy,
    SortCondition, SortState,
};
pub use forecast_sheet::{ForecastDefaults, ForecastError, ForecastSheet};
pub use goal_seek::{GoalSeekError, GoalSought, goal_seek};
pub use insert_cells::{Inserted, ShiftCells, ShiftError};
pub use inspect::{InspectItem, NO_ONE, PackageParts};
pub use kept::FileResult;
pub use line_looks::{Look, SavedLooks};
pub use line_set::LineSet;
pub use links::{Hyperlink, LinkSnapshot, LinkTarget};
pub use merges::{MAX_MERGE_CELLS, MergeError};
pub use names::{DefinedName, NameError};
pub use notes::{
    BoxCorner, CommentMeta, Mention, NO_PROVIDER, Note, NoteBox, NoteSnapshot, Person, Reply,
    comment_time_now, comment_time_shown, new_comment_id,
};
pub use outline::{MAX_OUTLINE_LEVEL, OutlineError, OutlineGroup, OutlineMark, OutlineUndo};
pub(crate) use pivot_details::BUTTON_ROOM;
pub use pivot_details::{PivotDetails, PivotDrill};
pub use pivot_filters::{
    PivotCompare, PivotLabelFilter, PivotLabelTest, PivotSort, PivotSortBy, PivotTopOf,
    PivotValueFilter, PivotValueTest,
};
pub use pivot_formats::{
    PivotArea, PivotAreaKind, PivotAxis, PivotFormat, PivotFormatKind, PivotReference,
};
pub use pivot_groups::{DateUnit, FieldGroup, FieldKind, GroupBy, Grouping};
pub use pivot_items::CalculatedItem;
pub use pivot_manage::PivotPart;
pub use pivot_options::PivotOptions;
pub use pivot_recommend::RecommendedPivot;
pub use pivot_styles::{pivot_cell_look, under_pivot_look};
pub use pivots::{
    Aggregate, BaseItem, DataField, FieldLayout, PIVOT_ANY, PIVOT_FOLDED, PivotDim, PivotError,
    PivotField, PivotLayout, PivotLine, PivotNumFmt, PivotOutput, PivotSnapshot, PivotSource,
    PivotStyleInfo, PivotSubtotals, PivotTable, ShowAs,
};
pub use print::{PRINT_AREA_NAME, PRINT_TITLES_NAME};
pub use protection::{
    PasswordHash, ProtectedRange, SPIN_COUNT, SheetProtection, WorkbookProtection,
};
pub use scenarios::{MAX_SCENARIO_CELLS, Scenario, ScenarioError, Scenarios};
pub use slicer_look::{
    SLICER_STYLES, SlicerBar, SlicerBox, SlicerButtonLook, SlicerHeader, SlicerLayout, SlicerLook,
    slicer_layout, slicer_look, slicer_marks,
};
pub use slicers::{
    DEFAULT_SLICER_STYLE, MAX_SLICER_COLUMNS, SLICER_BUTTON_HEIGHT, SLICER_SIZE, Slicer,
    SlicerCache, SlicerCross, SlicerItem, SlicerPick, SlicerSource, SlicerTies,
};
pub use solver::{
    SolvedVariable, SolverAnswer, SolverComparison, SolverConstraint, SolverModel,
    SolverModelError, SolverRelation, SolverReport, SolverRun,
};
pub use sort::{LookPart, SortError, SortKey, SortUndo, compare_values};
pub use sparkline_styles::{SPARKLINE_STYLES, SparklineStyle, StyleColor, theme_palette_tints};
pub use sparklines::{
    AxisBound, EmptyAs, Sparkline, SparklineColors, SparklineGroup, SparklineKind,
    SparklineRangeError, SparklineSnapshot, Sparklines, layout as sparkline_layout,
};
pub use special_cells::{SpecialCells, SpecialValues};
pub use split_lines::LineSplit;
pub use subtotal::{Subtotal, SubtotalError, SubtotalFunction};
pub use table_edit::{
    TOTALS_FUNCTIONS, TableInput, TableRename, TotalsCell, TotalsFunction, Unlist, valid_table_name,
};
pub use table_style_edit::{TableStyleError, TableStylesSnapshot};
pub use table_styles::{
    DEFAULT_PIVOT_STYLE, DEFAULT_TABLE_STYLE, OFFICE_THEME, TableElement, TableFormat, TableLooks,
    TableStyleDef, TableStyleKept, builtin_pivot_styles, builtin_table_styles, table_cell_look,
    under_table_look,
};
pub use tables::{Table, TableColumn, TableError, TableStyleInfo};
pub use text_to_columns::{
    ColumnType, DateFields, TextNumbers, TextSplit, TextToColumns, TextToColumnsError,
};
pub use theme::ThemeSnapshot;
pub use timeline_look::{
    TIMELINE_STYLES, TimelineBar, TimelineBlock, TimelineLayout, TimelineLook, TimelineSpot,
    timeline_layout, timeline_look, timeline_marks,
};
pub use timelines::{
    DEFAULT_TIMELINE_STYLE, TIMELINE_SIZE, Timeline, TimelineCache, TimelineChoice, TimelineLevel,
    TimelineShown, TimelineTies, timeline_days_label,
};
pub use unfinished::StoredValue;
pub use validation::{ValidationRule, ValidationSnapshot};
pub use views::{SheetView, SheetViewMode};

use copies::{Copied, FormulaOf};
use spatial::Indexed;

/// Longest sheet name other spreadsheets accept.
const MAX_SHEET_NAME: usize = 31;

/// Height of a row nobody has resized in a book of Calibri 11 (see
/// [`crate::DefaultFont`]), in points as files store heights.
pub const DEFAULT_ROW_POINTS: f32 = 15.;

/// A row's height, in points as files store it (a point is 1/72 inch;
/// 15 points is the usual default).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowHeight {
    pub points: f32,
    /// Someone set this height. A height that is not custom was fitted
    /// to the row's contents (wrapped text, say) and is fitted again when
    /// they change.
    pub custom: bool,
}

impl RowHeight {
    pub const fn custom(points: f32) -> Self {
        Self {
            points,
            custom: true,
        }
    }

    pub const fn fitted(points: f32) -> Self {
        Self {
            points,
            custom: false,
        }
    }
}

/// A column's width, in characters of the default font as files store it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColWidth {
    pub chars: f32,
    /// The width was fitted to what the column holds (`bestFit`), so a
    /// longer entry may widen it; one set by hand stays as it is.
    pub fitted: bool,
    /// Someone gave the column its width (`customWidth`). A file can say
    /// the width of a column without that, which it then has until the
    /// sheet's standard width is set.
    pub custom: bool,
}

impl ColWidth {
    pub const fn custom(chars: f32) -> Self {
        Self {
            chars,
            fitted: false,
            custom: true,
        }
    }

    pub const fn fitted(chars: f32) -> Self {
        Self {
            chars,
            fitted: true,
            custom: true,
        }
    }
}

/// A cell on a particular sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Addr {
    sheet: SheetId,
    at: CellRef,
}

#[derive(Debug, Clone)]
struct Formula {
    expr: Expr,
    /// Everything the formula reads, with unqualified references resolved
    /// to the formula's own sheet.
    deps: Vec<(SheetId, CellRange)>,
    /// The last computed result.
    value: CellValue,
    /// For a formula entered over a block with Ctrl+Shift+Enter, the
    /// block's size in `(rows, cols)`: its result always fills exactly
    /// that block from the formula's cell, rather than spilling.
    fixed: Option<(u32, u32)>,
}

#[derive(Debug, Clone)]
enum Content {
    Value(CellValue),
    Formula(Box<Formula>),
    /// A formula sharing its tree with the copies around it.
    Copy(Box<Copied>),
    /// A formula zcel cannot evaluate, showing the value its file stored.
    Kept(Box<KeptFormula>),
    /// Text in runs of their own fonts (see `rich.rs`); its value is the
    /// runs' text joined.
    Rich(Box<RichValue>),
}

#[derive(Debug, Clone)]
struct RichValue {
    value: CellValue,
    text: crate::RichText,
}

/// A formula read from a file that zcel cannot evaluate, kept as it was so
/// saving writes it back unchanged. The cell shows the value the file
/// stored, which never changes until the cell is overwritten.
#[derive(Debug, Clone, PartialEq)]
pub struct KeptFormula {
    /// The formula text without its leading `=`, as the file had it apart
    /// from the function prefixes the file format adds.
    pub formula: String,
    /// The value the file stored for the cell.
    pub value: CellValue,
    /// The range an array formula covered, starting at the cell, so it is
    /// written back as one.
    pub array: Option<CellRange>,
    /// Whether that array formula was a dynamic one, which spills, rather
    /// than one entered over a fixed range with Ctrl+Shift+Enter.
    pub dynamic: bool,
}

/// What to put in a cell: text as the user would type it, or a formula
/// kept from a file. What [`Book::apply`] returns to undo an edit, since a
/// kept formula cannot be typed back.
#[derive(Debug, Clone, PartialEq)]
pub enum CellInput {
    Typed(String),
    Kept(KeptFormula),
    /// A formula (with its `=`) entered over a block of `rows` by `cols`
    /// cells with Ctrl+Shift+Enter, the cell being the block's top left.
    Array {
        formula: String,
        rows: u32,
        cols: u32,
    },
    /// Text in formatting runs.
    Rich(crate::RichText),
    /// A picture in the cell.
    Picture(Arc<CellPicture>),
    /// A number that its text would not give back: one with more digits
    /// than typing keeps, or with a format the text does not imply (what
    /// Goal Seek leaves in a cell typed as `5%`).
    Number {
        value: f64,
        format: Option<NumberFormat>,
    },
    /// A formula (with its `=`) copied, moved or put back along with the
    /// value it shows. Under manual calculation it goes on showing that
    /// until it is calculated, and otherwise is as if typed, but goes on
    /// showing it when calculating does not finish it.
    Shown {
        formula: String,
        value: CellValue,
    },
    /// What `input` puts in a cell, said to have been typed after an
    /// apostrophe, or not to have been, where its text would say otherwise:
    /// a file can hold `007` as text without one.
    Quoted {
        input: Box<CellInput>,
        quoted: bool,
    },
    /// The formula `input`, and the format the cell took when it was
    /// entered: what puts a formula back, or moves it, without entering it
    /// anew (see [`Book::imply_formats`]).
    Formatted {
        input: Box<CellInput>,
        format: NumberFormat,
    },
}

impl CellInput {
    /// The text `text`, whatever it would be when typed, without the mark
    /// an apostrophe leaves.
    pub fn text(text: &str) -> Self {
        let typed = text_input(text);
        if typed == text {
            return Self::Typed(typed);
        }
        Self::Quoted {
            input: Box::new(Self::Typed(typed)),
            quoted: false,
        }
    }

    /// The same input, typed after an apostrophe or not.
    #[must_use]
    pub fn marked(self, quoted: bool) -> Self {
        Self::Quoted {
            input: Box::new(self),
            quoted,
        }
    }

    /// The input without what is said about it: whether it was typed after
    /// an apostrophe, and the format its formula gave.
    pub fn plain(&self) -> &Self {
        match self {
            Self::Quoted { input, .. } | Self::Formatted { input, .. } => input.plain(),
            input => input,
        }
    }

    /// The same input, a formula that gave its cell `format` when entered.
    #[must_use]
    fn formatted(self, format: Option<NumberFormat>) -> Self {
        match format {
            Some(format) => Self::Formatted {
                input: Box::new(self),
                format,
            },
            None => self,
        }
    }

    /// What a command writes for `input`: as typed, but that the apostrophe
    /// that keeps its text text was typed by nobody.
    pub fn made(input: String) -> Self {
        match input.strip_prefix('\'') {
            Some(text) => Self::text(text),
            None => Self::Typed(input),
        }
    }
}

impl From<String> for CellInput {
    fn from(text: String) -> Self {
        Self::Typed(text)
    }
}

impl From<&str> for CellInput {
    fn from(text: &str) -> Self {
        Self::Typed(text.to_owned())
    }
}

#[derive(Debug, Clone)]
struct Cell {
    /// Exactly what the user typed, shown when the cell is edited. Empty
    /// for a copy sharing its tree, whose text the tree gives (see
    /// [`Cell::input`]).
    text: Box<str>,
    content: Content,
    /// The format implied by the input (`12%`, `2026-11-07`), or for a
    /// formula, by what it refers to when entered. Derived from the input,
    /// so undoing an edit restores it too.
    implicit: Option<NumberFormat>,
    /// Whether the entry was typed after an apostrophe, which Excel shows
    /// before it while it is edited. The text has one wherever typing it
    /// takes one, also where the file it came from says nobody typed it.
    quoted: bool,
}

impl Cell {
    /// Exactly what the user typed, or what copying the formula a copy's
    /// tree was made from there wrote, which is the same.
    fn input(&self) -> Cow<'_, str> {
        match &self.content {
            Content::Copy(c) => Cow::Owned(format!("={}", c.text())),
            _ => Cow::Borrowed(&self.text),
        }
    }

    fn value(&self) -> &CellValue {
        match &self.content {
            Content::Value(v) => v,
            Content::Formula(f) => &f.value,
            Content::Copy(c) => &c.value,
            Content::Kept(k) => &k.value,
            Content::Rich(r) => &r.value,
        }
    }

    fn formula(&self) -> Option<FormulaOf<'_>> {
        match &self.content {
            Content::Formula(f) => Some(FormulaOf::Own(f)),
            Content::Copy(c) => Some(FormulaOf::Copy(c)),
            Content::Value(_) | Content::Kept(_) | Content::Rich(_) => None,
        }
    }

    fn kept(&self) -> Option<&KeptFormula> {
        match &self.content {
            Content::Kept(k) => Some(k),
            Content::Value(_) | Content::Formula(_) | Content::Copy(_) | Content::Rich(_) => None,
        }
    }

    fn rich(&self) -> Option<&crate::RichText> {
        match &self.content {
            Content::Rich(r) => Some(&r.text),
            _ => None,
        }
    }

    /// Whether typing the cell's text says it was typed after an apostrophe.
    fn text_is_quoted(&self) -> bool {
        self.text.starts_with('\'') && matches!(self.value(), CellValue::Text(_))
    }

    /// Whether typing the cell's text gives its number `n` and format.
    fn text_gives_back(&self, n: f64) -> bool {
        // Most numbers are as short as they were typed, and are told
        // from those that lost digits without a full reading.
        if self.implicit.is_none() && self.text.len() < 16 && self.text.parse() == Ok(n) {
            return true;
        }
        match crate::value::parse_number(&self.text) {
            // Plain digits imply no format.
            Some(typed) => typed == n && self.implicit.is_none(),
            None => true,
        }
    }

    /// The input that puts this cell back.
    fn to_input(&self) -> CellInput {
        let input = self.unformatted_input();
        match self.formula() {
            Some(_) => input.formatted(self.implicit.clone()),
            None => input,
        }
    }

    /// The same without the format a formula gave the cell.
    fn unformatted_input(&self) -> CellInput {
        let input = self.content_input();
        if self.quoted == self.text_is_quoted() {
            return input;
        }
        CellInput::Quoted {
            input: Box::new(input),
            quoted: self.quoted,
        }
    }

    /// The same but for whether it was typed after an apostrophe.
    fn content_input(&self) -> CellInput {
        match &self.content {
            Content::Kept(k) => CellInput::Kept((**k).clone()),
            Content::Formula(f) if f.fixed.is_some() => {
                let (rows, cols) = f.fixed.expect("checked");
                CellInput::Array {
                    formula: self.text.to_string(),
                    rows,
                    cols,
                }
            }
            Content::Rich(r) => CellInput::Rich(r.text.clone()),
            Content::Value(CellValue::Picture(p)) => CellInput::Picture(p.clone()),
            Content::Value(CellValue::Number(n)) if !self.text_gives_back(*n) => {
                CellInput::Number {
                    value: *n,
                    format: self.implicit.clone(),
                }
            }
            Content::Formula(_) | Content::Copy(_) | Content::Value(_) => {
                CellInput::Typed(self.input().into_owned())
            }
        }
    }
}

/// One sheet's contents.
#[derive(Debug, Clone, Default)]
struct Grid {
    cells: cells::Cells,
    /// The sheet's protection and the ranges it leaves editable (see
    /// `protection.rs`).
    protection: Option<protection::SheetProtection>,
    protected_ranges: Vec<protection::ProtectedRange>,
    data_tables: Vec<data_tables::DataTable>,
    advanced_filter: Option<advanced_filter::AdvancedFilter>,
    /// The last sort of a block with no filter (see `filter.rs`).
    sort_state: Option<Box<SortState>>,
    /// What Consolidate last did here (see `consolidate.rs`).
    consolidation: Option<Box<consolidate::Consolidation>>,
    /// The sheet's scenarios (see `scenarios.rs`).
    scenarios: Option<Box<scenarios::Scenarios>>,
    /// The error-checking rules ignored for ranges of the sheet (see
    /// `error_check.rs`).
    ignored_errors: Vec<error_check::IgnoredError>,
    /// The cells the Watch Window lists (see `watches.rs`).
    watches: Vec<CellRef>,
    /// Number formats applied to ranges, later layers on top.
    formats: Indexed<(CellRange, NumberFormat)>,
    /// Formats of single cells, as read from files. Applied layers win.
    cell_formats: HashMap<CellRef, NumberFormat>,
    /// Style changes applied to ranges, later layers on top.
    styles: Indexed<(CellRange, StylePatch)>,
    /// Styles of single cells, as read from files. Applied layers win.
    cell_styles: styles::CellStyles,
    /// Styles whole columns and rows have, as files record them; a
    /// cell's own style wins over its row's, which wins over its column's.
    col_styles: BTreeMap<u32, CellStyle>,
    row_styles: BTreeMap<u32, CellStyle>,
    /// The number formats whole columns and rows have, in the same way.
    line_formats: line_looks::LineFormats,
    /// Columns with a width set, in characters (see [`Book::col_width`]).
    col_widths: BTreeMap<u32, ColWidth>,
    /// Rows with a height set, in points (see [`Book::row_height`]).
    row_heights: BTreeMap<u32, RowHeight>,
    /// Height of the rows without one of their own, in points, when the
    /// sheet sets one (`customHeight`) other than the default font's.
    default_row_height: Option<f32>,
    /// The width of the columns without one of their own, when the sheet
    /// sets it (see [`Book::default_col_width`]).
    default_col_width: DefaultColWidth,
    /// The width the sheet's file gives columns nobody set one for.
    plain_col_width: Option<f32>,
    /// Rows that take no space on screen: filtered out, or hidden by
    /// someone or a file (see `hidden.rs`).
    hidden_rows: LineSet,
    /// Columns that take no space on screen.
    hidden_cols: LineSet,
    /// The groups of rows and of columns (see `outline.rs`).
    outline: outline::Outline,
    filter: Option<AutoFilter>,
    frozen: Frozen,
    /// The sheet draws no gridlines (`showGridLines="0"`).
    gridlines_hidden: bool,
    /// The sheet shows formulas and the inputs of other cells in place
    /// of their values (`showFormulas="1"`).
    show_formulas: bool,
    /// Cells holding zero show nothing (`showZeros="0"`).
    zeros_hidden: bool,
    /// The sheet shows no row numbers and column letters
    /// (`showRowColHeaders="0"`).
    headings_hidden: bool,
    /// The sheet runs from right to left: column A at the right
    /// (`rightToLeft="1"`).
    right_to_left: bool,
    /// Page Layout view goes without its rulers (`showRuler="0"`).
    ruler_hidden: bool,
    /// Page Layout view hides the white space round its pages
    /// (`showWhiteSpace="0"`).
    white_space_hidden: bool,
    /// How large the cells are drawn, in percent, when known
    /// (`zoomScale`).
    zoom: Option<u16>,
    /// Which of Excel's three views the sheet is in (`view`).
    view_mode: SheetViewMode,
    /// The zoom of Page Break Preview and of Page Layout view, each view
    /// keeping its own (`zoomScaleSheetLayoutView`,
    /// `zoomScalePageLayoutView`).
    zoom_preview: Option<u16>,
    zoom_layout: Option<u16>,
    /// The view's split into panes that scroll on their own, if any.
    split: Option<crate::PaneSplit>,
    /// Merged ranges, which never overlap.
    merges: Indexed<CellRange>,
    /// Hyperlinks and the cells each covers, which never overlap.
    links: Indexed<(CellRange, Hyperlink)>,
    /// Notes, by the cell they sit on.
    notes: BTreeMap<CellRef, Note>,
    /// Pictures and other objects floating over the cells.
    drawings: Drawings,
    /// The small charts inside cells.
    sparklines: Sparklines,
    /// Data validation rules, whose cells never overlap.
    validations: Indexed<ValidationRule>,
    /// Conditional formats, highest priority first.
    conditional: Indexed<ConditionalRule>,
    /// How the sheet prints, when not the default (see `print.rs`).
    page: Option<Box<crate::print::PageSetup>>,
    /// How each custom view shows the sheet, by the view's id (see
    /// `custom_views.rs`).
    custom_views: BTreeMap<String, SheetCustomView>,
}

#[derive(Debug, Clone)]
struct SheetData {
    id: SheetId,
    name: String,
    /// The sheet is one chart, without cells (see `chart_sheets.rs`).
    chart_sheet: bool,
    grid: Grid,
    visibility: SheetVisibility,
    /// The `sheetId` the file this sheet was loaded from gave it, so a
    /// save can find its part in that file again whatever it is named now.
    file_id: Option<u32>,
    /// For a copy of a sheet from the file, the `sheetId` of the sheet
    /// whose drawing part its drawings were read from, so a save can copy
    /// what they refer to (charts, images) from there.
    drawings_from: Option<u32>,
    /// The colour of its tab, when it has one.
    tab_color: Option<crate::Color>,
    /// The picture its cells lie on, repeated.
    background: Option<std::sync::Arc<crate::Picture>>,
    /// Where it was left, when known (see `views.rs`).
    view: Option<SheetView>,
    /// Every area selected where it was left, in the order selected,
    /// when they were several (else empty).
    view_areas: Vec<crate::CellRange>,
}

/// The number formats of a sheet's cells, kept to give them back.
#[derive(Debug, Clone)]
pub struct SheetFormats {
    sheet: SheetId,
    layers: Vec<(CellRange, NumberFormat)>,
    cells: HashMap<CellRef, NumberFormat>,
    lines: line_looks::LineFormats,
}

/// A sheet taken out of a book by [`Book::take_sheet`], with everything
/// [`Book::restore_sheet`] needs to put it back.
#[derive(Debug, Clone)]
pub struct RemovedSheet {
    /// Where it was in tab order.
    index: usize,
    data: SheetData,
    tables: Vec<Table>,
    /// The formulas the tables left have for their columns, as they were.
    columns: tables::TableFormulas,
    /// Formulas on other sheets that read it, as they were, kept formulas
    /// naming it included.
    readers: Vec<(Addr, CellInput)>,
    /// Charts on other sheets that read it, as they were.
    charts: Vec<(SheetId, DrawingId, DrawingKind)>,
}

impl RemovedSheet {
    pub fn id(&self) -> SheetId {
        self.data.id
    }

    pub fn name(&self) -> &str {
        &self.data.name
    }
}

/// Whether a sheet has a tab. Hidden sheets stay in the book, and formulas
/// keep reading them; a "very hidden" sheet is one Excel shows again only
/// through a macro, and is kept as such so files round-trip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SheetVisibility {
    #[default]
    Visible,
    Hidden,
    VeryHidden,
}

/// Why a sheet could not be named, added or removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SheetError {
    EmptyName,
    NameTooLong,
    /// Names cannot contain `: \ / ? * [ ]` or start or end with `'`.
    InvalidCharacter(char),
    DuplicateName(String),
    /// A workbook always keeps at least one visible sheet.
    LastSheet,
    NoSuchSheet,
}

impl fmt::Display for SheetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyName => f.write_str("A sheet name cannot be empty"),
            Self::NameTooLong => write!(
                f,
                "A sheet name can have at most {MAX_SHEET_NAME} characters"
            ),
            Self::InvalidCharacter(c) => write!(f, "A sheet name cannot contain \"{c}\""),
            Self::DuplicateName(name) => write!(f, "There is already a sheet named \"{name}\""),
            Self::LastSheet => f.write_str("A workbook needs at least one visible sheet"),
            Self::NoSuchSheet => f.write_str("That sheet no longer exists"),
        }
    }
}

impl std::error::Error for SheetError {}

/// What [`Book::undo_lines`] needs to reverse a [`Book::edit_lines`].
#[derive(Debug, Clone)]
pub struct LinesUndo {
    sheet: SheetId,
    /// The edits made as one, in turn.
    edits: Vec<LineEdit>,
    /// Cells the edit deleted or rewrote, as and where they were before.
    before: Vec<(Addr, Cell)>,
    /// The sheet's formats, styles and column widths before the edit.
    layout: Layout,
    /// Defined names before the edit moved their references.
    names: names::Names,
    /// Every sheet's validation rules before the edit moved them.
    validations: ValidationSnapshot,
    /// Tables before the edit moved them.
    tables: Vec<tables::Table>,
    /// Every sheet's drawings before the edit moved them and the ranges
    /// their charts read.
    drawings: DrawingSnapshot,
    /// Every sheet's sparklines before the edit moved them.
    sparklines: SparklineSnapshot,
    /// Pivot tables before the edit moved them.
    pivots: PivotSnapshot,
    /// Its place among the edits of lines the book was told of (see
    /// `views.rs`), by which each window has its frozen panes back.
    made: usize,
}

impl LinesUndo {
    pub fn sheet(&self) -> SheetId {
        self.sheet
    }

    pub fn edit(&self) -> LineEdit {
        self.edits[0]
    }
}

/// A sheet's formats, styles, column widths, hidden lines, filter and
/// merged cells, kept to undo moving them.
#[derive(Debug, Clone)]
struct Layout {
    formats: Indexed<(CellRange, NumberFormat)>,
    cell_formats: HashMap<CellRef, NumberFormat>,
    styles: Indexed<(CellRange, StylePatch)>,
    cell_styles: styles::CellStyles,
    col_styles: BTreeMap<u32, CellStyle>,
    row_styles: BTreeMap<u32, CellStyle>,
    line_formats: line_looks::LineFormats,
    col_widths: BTreeMap<u32, ColWidth>,
    row_heights: BTreeMap<u32, RowHeight>,
    hidden_rows: LineSet,
    hidden_cols: LineSet,
    outline: outline::Outline,
    filter: Option<AutoFilter>,
    merges: Indexed<CellRange>,
    links: Indexed<(CellRange, Hyperlink)>,
    notes: BTreeMap<CellRef, Note>,
    conditional: Indexed<ConditionalRule>,
    page: Option<Box<crate::print::PageSetup>>,
    protected_ranges: Vec<protection::ProtectedRange>,
    data_tables: Vec<data_tables::DataTable>,
    advanced_filter: Option<advanced_filter::AdvancedFilter>,
    /// The last sort of a block with no filter (see `filter.rs`).
    sort_state: Option<Box<SortState>>,
    ignored_errors: Vec<error_check::IgnoredError>,
    scenarios: Option<Box<scenarios::Scenarios>>,
    custom_views: BTreeMap<String, SheetCustomView>,
    watches: Vec<CellRef>,
}

/// Named sheets of cells. Every edit recalculates only the formulas that
/// (transitively) read the changed cells, on any sheet.
#[derive(Debug, Clone)]
pub struct Book {
    /// In tab order.
    sheets: Vec<SheetData>,
    next_id: u32,
    /// The formulas reading each cell through the references they hold.
    /// Copies sharing a tree are in it by the run they stand in.
    dependents: deps::Readers,
    /// The runs of copies in `dependents` (see `runs.rs`).
    runs: Arc<runs::Runs>,
    /// Defined names, in the order they were defined.
    names: names::Names,
    /// Volatile formulas and the references they resolved when they ran.
    calc: calc::Calc,
    /// What formulas showed that were written since it last ran.
    earlier: unfinished::Earlier,
    /// The copy data tables are worked out in, while a calculation runs
    /// (see `data_table_calc.rs`).
    tables_copy: Option<Box<Book>>,
    /// When and how formulas are recalculated.
    settings: calc::CalcSettings,
    /// How formulas are shown and typed: `B2` or `R2C2`.
    ref_style: crate::RefStyle,
    /// Numbers are stored as their cells' formats show them: Excel's
    /// "Set precision as displayed" (see `precision.rs`).
    precision_as_displayed: bool,
    /// Numbers written now are ones a cell held, which are not rounded
    /// again ([`Book::restore_inputs`]).
    digits_stand: bool,
    /// Which day the book's date serials count from.
    date_system: DateSystem,
    /// The sheet that was in front when the book was loaded or last saved.
    active_sheet: Option<SheetId>,
    /// The edits of lines made and undone, and what this window's frozen
    /// panes were before them (see `views.rs`).
    line_moves: views::LineMoves,
    /// The custom views, the newest first (see `custom_views.rs`).
    custom_views: Vec<CustomView>,
    /// Tables, in the order they were added (see `tables.rs`).
    tables: Vec<tables::Table>,
    /// Other workbooks' cells, as the file cached them.
    links: Arc<Links>,
    /// The theme and table styles tables are drawn with, and the styles
    /// resolved from them (see `table_styles.rs`).
    table_looks: derived::Derived<table_styles::TableLooks, table_styles::ResolvedStyles>,
    /// The workbook's protection (see `protection.rs`).
    workbook_protection: Option<protection::WorkbookProtection>,
    /// Indexes over ranges that lookups search, dropped as the cells in
    /// them change (see `Book::take`, `Book::set_result` and
    /// `Book::forget_spilled_lookups`).
    lookups: formula::LookupCache,
    /// The last id given to a drawing.
    next_drawing: u32,
    /// Pivot tables, in the order the file has them.
    pivots: Vec<PivotTable>,
    /// The custom lists they sort their items by (see `pivot_options.rs`).
    sort_lists: Arc<[Vec<String>]>,
    /// What the book's slicers filter (see `slicers.rs`).
    slicer_caches: Vec<slicers::SlicerCache>,
    /// What its timelines filter (see `timelines.rs`).
    timeline_caches: Vec<timelines::TimelineCache>,
    /// The names of the slicers and timelines the file has that zcel does
    /// not draw (of a data model, or in a group), which no other may take.
    kept_slicer_names: Vec<String>,
    /// Who threaded comments are by (see `notes.rs`).
    persons: Vec<notes::Person>,
    /// Every sheet's notes as the file had them (see `notes.rs`).
    loaded_notes: Option<notes::NoteSnapshot>,
    /// The accent colours of the file's theme, which new charts colour
    /// their series with.
    chart_accents: [u32; 6],
    /// The fonts, lines and fills of the file's theme that shapes take.
    shape_theme: Arc<crate::shape::ShapeTheme>,
    /// The theme (see `theme.rs`).
    theme: crate::theme::Theme,
    /// The document properties (see `properties.rs`).
    pub(crate) properties: crate::DocProperties,
    /// See [`Book::is_signed`].
    pub(crate) is_signed: bool,
    /// Whether a kept formula was ever written, so edits that rewrite
    /// them look for them (see `kept.rs`).
    has_kept: bool,
    /// The Normal style's font, and the height rows take in it.
    default_font: crate::DefaultFont,
    /// The named cell styles but Normal, and the built-in ones deleted
    /// from the book, by their numbers (see `cell_styles.rs`).
    named_styles: Vec<cell_styles::NamedStyle>,
    deleted_styles: BTreeSet<u32>,
    /// What the drawings of sheets were made of in the file they were read
    /// from, by the numbers the sheets had there, where a save since left
    /// it out or numbered it anew (see [`Book::keep_drawing_parts`]).
    drawing_parts: BTreeMap<u32, Arc<drawings::DrawingParts>>,
    /// The numbers of the file's sheets a save since was without, which
    /// other sheets may have now.
    gone_file_sheets: BTreeSet<u32>,
    /// The numbers of the sheets that were read.
    file_sheets: BTreeSet<u32>,
}

impl Default for Book {
    fn default() -> Self {
        Self::new()
    }
}

impl Book {
    /// A book with one empty sheet, "Sheet1".
    pub fn new() -> Self {
        Self {
            sheets: vec![SheetData {
                id: SheetId(0),
                name: "Sheet1".to_owned(),
                chart_sheet: false,
                grid: Grid::default(),
                visibility: SheetVisibility::Visible,
                file_id: None,
                drawings_from: None,
                tab_color: None,
                background: None,
                view: None,
                view_areas: Vec::new(),
            }],
            next_id: 1,
            date_system: DateSystem::From1900,
            tables: Vec::new(),
            links: Arc::default(),
            table_looks: derived::Derived::default(),
            workbook_protection: None,
            dependents: deps::Readers::default(),
            runs: Arc::default(),
            names: names::Names::default(),
            calc: calc::Calc::default(),
            earlier: unfinished::Earlier::default(),
            tables_copy: None,
            settings: calc::CalcSettings::default(),
            ref_style: crate::RefStyle::A1,
            precision_as_displayed: false,
            digits_stand: false,
            active_sheet: None,
            line_moves: views::LineMoves::default(),
            custom_views: Vec::new(),
            lookups: formula::LookupCache::new(),
            next_drawing: 0,
            pivots: Vec::new(),
            sort_lists: crate::fill::default_lists().into(),
            slicer_caches: Vec::new(),
            timeline_caches: Vec::new(),
            kept_slicer_names: Vec::new(),
            persons: Vec::new(),
            loaded_notes: None,
            chart_accents: crate::chart::OFFICE_ACCENTS,
            shape_theme: Arc::default(),
            theme: crate::theme::Theme::office_2013(),
            properties: crate::DocProperties::default(),
            is_signed: false,
            has_kept: false,
            default_font: crate::DefaultFont::calibri(),
            named_styles: Vec::new(),
            deleted_styles: BTreeSet::new(),
            drawing_parts: BTreeMap::new(),
            gone_file_sheets: BTreeSet::new(),
            file_sheets: BTreeSet::new(),
        }
    }

    // ---- Sheets ----------------------------------------------------------

    /// Sheet ids in tab order.
    pub fn sheet_ids(&self) -> Vec<SheetId> {
        self.sheets.iter().map(|s| s.id).collect()
    }

    /// The sheets from `first` to `last` in tab order (either way round),
    /// both included, as `Sheet1:Sheet3!A1` reads them. A sheet that is
    /// gone leaves just the two.
    pub fn sheets_between(&self, first: SheetId, last: SheetId) -> Vec<SheetId> {
        match (self.sheet_index(first), self.sheet_index(last)) {
            (Some(a), Some(b)) => self.sheets[a.min(b)..=a.max(b)]
                .iter()
                .map(|s| s.id)
                .collect(),
            _ if first == last => vec![first],
            _ => vec![first, last],
        }
    }

    pub fn first_sheet(&self) -> SheetId {
        self.sheets[0].id
    }

    pub fn sheet_count(&self) -> usize {
        self.sheets.len()
    }

    pub fn contains_sheet(&self, sheet: SheetId) -> bool {
        self.sheets.iter().any(|s| s.id == sheet)
    }

    /// The sheet's position in tab order.
    pub fn sheet_index(&self, sheet: SheetId) -> Option<usize> {
        self.sheets.iter().position(|s| s.id == sheet)
    }

    pub fn sheet_name(&self, sheet: SheetId) -> &str {
        self.data(sheet).map_or("", |s| s.name.as_str())
    }

    /// Finds a sheet by name, ignoring case.
    pub fn sheet_by_name(&self, name: &str) -> Option<SheetId> {
        let folded = name.to_lowercase();
        self.sheets
            .iter()
            .find(|s| {
                s.name.eq_ignore_ascii_case(name)
                    || !(s.name.is_ascii() && name.is_ascii()) && s.name.to_lowercase() == folded
            })
            .map(|s| s.id)
    }

    /// The sheet with cells called `name`, ignoring case: what a formula
    /// can refer to. Excel refuses one that refers to a chart sheet, on
    /// entry and in a file.
    pub fn worksheet_by_name(&self, name: &str) -> Option<SheetId> {
        self.sheet_by_name(name)
            .filter(|s| !self.is_chart_sheet(*s))
    }

    /// Adds a sheet after `after` (or at the end), named `name` or the next
    /// free "SheetN".
    pub fn add_sheet(
        &mut self,
        name: Option<&str>,
        after: Option<SheetId>,
    ) -> Result<SheetId, SheetError> {
        let name = match name {
            Some(name) => {
                self.validate_name(name, None)?;
                name.to_owned()
            }
            None => {
                let taken: HashSet<String> =
                    self.sheets.iter().map(|s| s.name.to_lowercase()).collect();
                (self.sheets.len() + 1..)
                    .find(|n| !taken.contains(&format!("sheet{n}")))
                    .map(|n| format!("Sheet{n}"))
                    .expect("some number is free")
            }
        };
        let id = SheetId(self.next_id);
        self.next_id += 1;
        let at = after
            .and_then(|a| self.sheet_index(a))
            .map_or(self.sheets.len(), |i| i + 1);
        self.sheets.insert(
            at,
            SheetData {
                id,
                name,
                chart_sheet: false,
                grid: Grid::default(),
                visibility: SheetVisibility::Visible,
                file_id: None,
                drawings_from: None,
                tab_color: None,
                background: None,
                view: None,
                view_areas: Vec::new(),
            },
        );
        Ok(id)
    }

    /// The `sheetId` the file the sheet was loaded from gave it, if any. It
    /// follows the sheet through renames and moves, and is how a save finds
    /// the sheet's part in that file again; a sheet made in zcel has none.
    pub fn file_sheet_id(&self, sheet: SheetId) -> Option<u32> {
        self.data(sheet).and_then(|s| s.file_id)
    }

    /// The `sheetId` of the sheet in the loaded file whose drawing part
    /// the sheet's drawings were read from: its own, or for a copy, the
    /// one it was copied from. `None` for a sheet whose drawings were all
    /// made in zcel.
    pub fn drawings_file_sheet(&self, sheet: SheetId) -> Option<u32> {
        self.data(sheet).and_then(|s| s.drawings_from.or(s.file_id))
    }

    /// Records the `sheetId` a file gave the sheet; see
    /// [`Book::file_sheet_id`]. Meant for loading.
    pub fn set_file_sheet_id(&mut self, sheet: SheetId, id: Option<u32>) {
        if let Some(data) = self.sheets.iter_mut().find(|s| s.id == sheet) {
            data.file_id = id;
            self.file_sheets.extend(id);
        }
    }

    /// The numbers of the file's sheets that were read and are still in it
    /// as far as the book knows.
    pub fn file_sheets(&self) -> impl Iterator<Item = u32> + '_ {
        self.file_sheets.difference(&self.gone_file_sheets).copied()
    }

    /// Says that the file has no part of the sheet's any more: it is
    /// written like a sheet made since, and its drawings are still those
    /// of the part they were read from.
    pub fn leave_file_sheet(&mut self, sheet: SheetId) {
        if let Some(data) = self.sheets.iter_mut().find(|s| s.id == sheet) {
            data.drawings_from = data.drawings_from.or(data.file_id);
            data.file_id = None;
        }
    }

    /// Remembers what the drawings of the file's sheet `file_sheet` are
    /// made of. The elements drawings were read from name it by numbers
    /// that hold in that file alone, and a save can write another in its
    /// place: without the sheet, whose copies need it, or in a format that
    /// has no such numbers. Its parts are always those of the first file, for
    /// no drawing is read again; a later save only says more of them gone.
    pub fn keep_drawing_parts(&mut self, file_sheet: u32, parts: Arc<drawings::DrawingParts>) {
        self.drawing_parts.insert(file_sheet, parts);
    }

    /// Remembers that the file was written without its sheet `file_sheet`,
    /// which Undo can still put back.
    pub fn forget_file_sheet(&mut self, file_sheet: u32) {
        self.gone_file_sheets.insert(file_sheet);
    }

    /// Whether [`Book::forget_file_sheet`] was told of it.
    pub fn is_file_sheet_gone(&self, file_sheet: u32) -> bool {
        self.gone_file_sheets.contains(&file_sheet)
    }

    /// What [`Book::keep_drawing_parts`] remembered.
    pub fn drawing_parts(&self, file_sheet: u32) -> Option<&Arc<drawings::DrawingParts>> {
        self.drawing_parts.get(&file_sheet)
    }

    pub fn sheet_visibility(&self, sheet: SheetId) -> SheetVisibility {
        self.data(sheet)
            .map_or(SheetVisibility::Visible, |s| s.visibility)
    }

    /// Hides or shows a sheet. The last visible sheet cannot be hidden.
    pub fn set_sheet_visibility(
        &mut self,
        sheet: SheetId,
        visibility: SheetVisibility,
    ) -> Result<(), SheetError> {
        let index = self.sheet_index(sheet).ok_or(SheetError::NoSuchSheet)?;
        let hiding = visibility != SheetVisibility::Visible
            && self.sheets[index].visibility == SheetVisibility::Visible;
        if hiding && self.visible_sheet_ids().len() == 1 {
            return Err(SheetError::LastSheet);
        }
        self.sheets[index].visibility = visibility;
        Ok(())
    }

    /// Ids of the sheets that have tabs, in tab order.
    pub fn visible_sheet_ids(&self) -> Vec<SheetId> {
        self.sheets
            .iter()
            .filter(|s| s.visibility == SheetVisibility::Visible)
            .map(|s| s.id)
            .collect()
    }

    /// The first sheet with a tab: the one to show when a book opens.
    pub fn first_visible_sheet(&self) -> SheetId {
        self.visible_sheet_ids()
            .first()
            .copied()
            .unwrap_or_else(|| self.first_sheet())
    }

    /// Renames a sheet, rewriting formulas that refer to it by name.
    pub fn rename_sheet(&mut self, sheet: SheetId, name: &str) -> Result<(), SheetError> {
        self.validate_name(name, Some(sheet))?;
        let old = self
            .data(sheet)
            .ok_or(SheetError::NoSuchSheet)?
            .name
            .clone();
        // Copies of one tree all name the sheet or none does; each tree
        // whose text changes is written anew once, for all of them.
        let mut renamed: FastMap<usize, Arc<formula::SharedTree>> = FastMap::default();
        for addr in self.formulas_reading(sheet) {
            let cell = self.cell_mut(addr).expect("formula cells exist");
            match &mut cell.content {
                Content::Copy(c) => {
                    let key = Arc::as_ptr(&c.tree) as usize;
                    if let Some(tree) = renamed.get(&key) {
                        c.tree = tree.clone();
                        continue;
                    }
                    let text = formula::rename_sheet_references(c.tree.text(), &old, Some(name));
                    if text != c.tree.text() {
                        c.tree = Arc::new(c.tree.with_text(&text));
                    }
                    renamed.insert(key, c.tree.clone());
                }
                _ => {
                    let src = cell.text.strip_prefix('=').unwrap_or(&cell.text);
                    let src = formula::rename_sheet_references(src, &old, Some(name));
                    cell.text = format!("={src}").into();
                }
            }
        }
        renamed.retain(|old, tree| Arc::as_ptr(tree) as usize != *old);
        if !renamed.is_empty() {
            Arc::make_mut(&mut self.runs).retree(&renamed);
        }
        self.rename_sheet_in_names(sheet, &old, Some(name));
        self.rename_sheet_in_tables(&old, Some(name));
        self.rename_sheet_in_validations(&old, Some(name));
        self.rename_sheet_in_links(&old, Some(name));
        self.rename_sheet_in_charts(&old, Some(name));
        self.rename_sheet_in_sparklines(&old, Some(name));
        self.rename_sheet_in_pivots(&old, name);
        self.rename_sheet_in_conditional(&old, Some(name));
        self.rename_sheet_in_kept(&old, Some(name));
        self.rename_sheet_in_consolidations(&old, name);
        if let Some(data) = self.sheets.iter_mut().find(|s| s.id == sheet) {
            data.name = name.to_owned();
        }
        Ok(())
    }

    /// Deletes a sheet, and the names that belong to it. Formulas and names
    /// elsewhere that read it get `#REF!` in place of those references.
    pub fn remove_sheet(&mut self, sheet: SheetId) -> Result<(), SheetError> {
        self.take_sheet(sheet).map(drop)
    }

    /// Deletes a sheet like [`Book::remove_sheet`], but hands it back with
    /// its cells and the formulas that read it as they were, so
    /// [`Book::restore_sheet`] can put it back.
    pub fn take_sheet(&mut self, sheet: SheetId) -> Result<RemovedSheet, SheetError> {
        let index = self.sheet_index(sheet).ok_or(SheetError::NoSuchSheet)?;
        let visible = self.sheets[index].visibility == SheetVisibility::Visible;
        if self.sheets.len() == 1 || (visible && self.visible_sheet_ids().len() == 1) {
            return Err(SheetError::LastSheet);
        }
        let on_it = |i: &usize| self.pivots[*i].sheet == sheet;
        let going: Vec<usize> = (0..self.pivots.len()).filter(on_it).collect();
        self.keep_items_of_slicers(&going);
        let old = self.sheets[index].name.clone();
        let reader_addrs: Vec<Addr> = self
            .formulas_reading(sheet)
            .into_iter()
            .filter(|a| a.sheet != sheet)
            .collect();
        let mut readers: Vec<(Addr, CellInput)> = reader_addrs
            .iter()
            .map(|a| {
                let cell = self.cell(*a).expect("formula cells exist");
                let input = CellInput::Typed(cell.input().into_owned());
                (*a, input.formatted(cell.implicit.clone()))
            })
            .collect();
        let at_list: Vec<CellRef> = self.sheets[index].grid.cells.keys().collect();
        let mut cells = Vec::with_capacity(at_list.len());
        for at in at_list {
            if let Some(cell) = self.take(Addr { sheet, at }) {
                cells.push((at, cell));
            }
        }
        self.dependents.forget_sheet(sheet);
        let tables = self.tables.extract_if(.., |t| t.sheet == sheet).collect();
        let columns = self.table_formulas();
        self.calc.forget_sheet(sheet);
        self.lookups.invalidate_sheet(sheet);
        let mut data = self.sheets.remove(index);
        data.grid.cells.extend(cells);
        let had_names = !self.names.is_empty();
        self.rename_sheet_in_names(sheet, &old, None);
        self.rename_sheet_in_tables(&old, None);
        self.rename_sheet_in_validations(&old, None);
        self.rename_sheet_in_links(&old, None);
        self.rename_sheet_in_conditional(&old, None);
        readers.extend(
            self.rename_sheet_in_kept(&old, None)
                .into_iter()
                .map(|(addr, kept)| (addr, CellInput::Kept(kept))),
        );
        // Charts of its pivot tables keep what they draw.
        let mut charts = self.unlink_pivot_charts(&|p| p.sheet == sheet);
        let changed = self.delete_sheet_in_charts(&old);
        charts.splice(0..0, changed);

        for addr in &reader_addrs {
            let input = self
                .cell(*addr)
                .expect("formula cells exist")
                .input()
                .into_owned();
            let src = input.strip_prefix('=').unwrap_or(&input);
            let rewritten = format!("={}", formula::rename_sheet_references(src, &old, None));
            let format = self.cell(*addr).and_then(|c| c.implicit.clone());
            self.write_input(*addr, &rewritten);
            self.set_implied_format(*addr, format);
        }
        if had_names {
            self.names_changed(reader_addrs);
        } else {
            self.recalculate(&reader_addrs);
        }
        Ok(RemovedSheet {
            index,
            data,
            tables,
            columns,
            readers,
            charts,
        })
    }

    /// Puts a sheet taken out with [`Book::take_sheet`] back where it was,
    /// with the same id and its cells, and gives the formulas that read it
    /// their references back. Names, validation rules and conditional
    /// formats elsewhere that referred to it stay as its removal left
    /// them. Does nothing if the sheet is already in the book; a sheet
    /// whose name was taken meanwhile gets the next free `SheetN`.
    pub fn restore_sheet(&mut self, removed: RemovedSheet) {
        let RemovedSheet {
            index,
            mut data,
            tables,
            columns,
            readers,
            charts,
        } = removed;
        let sheet = data.id;
        if self.sheet_index(sheet).is_some() {
            return;
        }
        if self.validate_name(&data.name, None).is_err() {
            data.name = (self.sheets.len() + 1..)
                .map(|n| format!("Sheet{n}"))
                .find(|n| self.sheet_by_name(n).is_none())
                .expect("some number is free");
        }
        let cells: Vec<(CellRef, Cell)> =
            std::mem::take(&mut data.grid.cells).into_iter().collect();
        self.sheets.insert(index.min(self.sheets.len()), data);
        self.restore_table_formulas(columns);
        for mut table in tables {
            // Another may have taken the name meanwhile.
            if self.table_named(&table.name).is_some() {
                table.name = self.fresh_table_name();
            }
            self.tables.push(table);
        }
        let mut touched = Vec::with_capacity(cells.len() + readers.len());
        for (at, cell) in cells {
            let addr = Addr { sheet, at };
            self.put(addr, cell);
            touched.push(addr);
        }
        for (addr, input) in readers {
            self.write_cell_input(addr, &input);
            touched.push(addr);
        }
        self.restore_charts(charts);
        self.recalculate(&touched);
    }

    /// Copies a sheet, cells, formatting, settings, drawings and all, to a
    /// new sheet right after it named `<name> (2)` (or the next free
    /// number). The copy's formulas read what the original's read, the
    /// original sheet included. Its charts and sparklines read the copy
    /// where the original's read the original, as Excel's copies do; what
    /// they read on other sheets stays. So do its tables, which are copied
    /// under names of their own, and what names them on the copy.
    pub fn duplicate_sheet(&mut self, sheet: SheetId) -> Result<SheetId, SheetError> {
        let index = self.sheet_index(sheet).ok_or(SheetError::NoSuchSheet)?;
        let mut data = self.sheets[index].clone();
        let base = data.name.clone();
        data.name = (2..)
            .map(|n| format!("{base} ({n})"))
            .find(|n| self.validate_name(n, None).is_ok())
            .expect("some number is free");
        if data.name.chars().count() > MAX_SHEET_NAME {
            return Err(SheetError::NameTooLong);
        }
        let id = SheetId(self.next_id);
        self.next_id += 1;
        data.id = id;
        // The copy has no part in the file the original came from, but
        // what its drawings refer to is in the original's.
        data.drawings_from = data.drawings_from.or(data.file_id);
        data.file_id = None;
        data.visibility = SheetVisibility::Visible;
        // Excel's copy of a sheet is not watched.
        data.grid.watches.clear();
        drawings::leave_pivots(&mut data.grid, sheet);
        drawings::retarget(&mut data.grid, &base, &data.name);
        sparklines::retarget(&mut data.grid, &base, &data.name);
        let cells: Vec<(CellRef, Cell)> =
            std::mem::take(&mut data.grid.cells).into_iter().collect();
        self.sheets.insert(index + 1, data);
        self.copy_print_names(sheet, id, &base);
        let renames = self.copy_tables(sheet, id);
        let mut touched = Vec::with_capacity(cells.len());
        for (at, mut cell) in cells {
            let addr = Addr { sheet: id, at };
            if let Some(input) = tables::renamed_input(&cell, &renames) {
                self.write_cell_input(addr, &input);
                if let Some(c) = self.cell_mut(addr) {
                    c.implicit = cell.implicit;
                }
                touched.push(addr);
                continue;
            }
            // What the copy's formulas read on their own sheet is on the
            // copy.
            match &mut cell.content {
                Content::Formula(f) => f.deps = self.dependencies(id, Some(at), &f.expr),
                Content::Copy(c) if c.deps.is_some() => {
                    c.deps = Some(Box::new(self.dependencies(id, Some(at), &c.expr())));
                }
                _ => {}
            }
            self.put(addr, cell);
            touched.push(addr);
        }
        self.recalculate(&touched);
        self.renumber_pivot_charts(id);
        Ok(id)
    }

    /// Moves a sheet to position `index` in tab order.
    pub fn move_sheet(&mut self, sheet: SheetId, index: usize) {
        if let Some(from) = self.sheet_index(sheet) {
            let data = self.sheets.remove(from);
            self.sheets.insert(index.min(self.sheets.len()), data);
        }
    }

    fn validate_name(&self, name: &str, renaming: Option<SheetId>) -> Result<(), SheetError> {
        if name.trim().is_empty() {
            return Err(SheetError::EmptyName);
        }
        if name.chars().count() > MAX_SHEET_NAME {
            return Err(SheetError::NameTooLong);
        }
        if let Some(c) = name
            .chars()
            .find(|c| matches!(c, ':' | '\\' | '/' | '?' | '*' | '[' | ']'))
        {
            return Err(SheetError::InvalidCharacter(c));
        }
        if name.starts_with('\'') || name.ends_with('\'') {
            return Err(SheetError::InvalidCharacter('\''));
        }
        match self.sheet_by_name(name) {
            Some(existing) if Some(existing) != renaming => Err(SheetError::DuplicateName(
                self.sheet_name(existing).to_owned(),
            )),
            _ => Ok(()),
        }
    }

    /// Formula cells (on any sheet) that read anything on `sheet`, sorted.
    fn formulas_reading(&self, sheet: SheetId) -> Vec<Addr> {
        let mut out = self.dependents.formulas_reading(sheet);
        self.every_copy_in_runs(&mut out);
        out
    }

    fn data(&self, sheet: SheetId) -> Option<&SheetData> {
        self.sheets.iter().find(|s| s.id == sheet)
    }

    fn grid(&self, sheet: SheetId) -> Option<&Grid> {
        self.data(sheet).map(|s| &s.grid)
    }

    fn grid_mut(&mut self, sheet: SheetId) -> Option<&mut Grid> {
        self.sheets
            .iter_mut()
            .find(|s| s.id == sheet)
            .map(|s| &mut s.grid)
    }

    fn cell(&self, addr: Addr) -> Option<&Cell> {
        self.grid(addr.sheet)?.cells.get(&addr.at)
    }

    fn cell_mut(&mut self, addr: Addr) -> Option<&mut Cell> {
        self.grid_mut(addr.sheet)?.cells.get_mut(&addr.at)
    }

    // ---- Cells -----------------------------------------------------------

    /// The displayed value: a constant, or a formula's current result.
    pub fn get(&self, sheet: SheetId, at: CellRef) -> Option<&CellValue> {
        self.cell(Addr { sheet, at })
            .map(Cell::value)
            .or_else(|| self.spilled_value(sheet, at))
    }

    /// The raw text the user entered in a cell, including any leading `=`.
    /// Made for the occasion for a formula sharing its tree with copies
    /// beside it, so held by value then.
    pub fn input(&self, sheet: SheetId, at: CellRef) -> Option<Cow<'_, str>> {
        self.cell(Addr { sheet, at }).map(Cell::input)
    }

    /// What the formula bar shows of a cell, and what editing it starts
    /// from: a formula or text as it was entered, and a constant written
    /// out from its value in the way the cell's format is typed, so that
    /// `007` shows as `7`, `$5` as `5` and `3 PM` as `3:00:00 PM`.
    pub fn edit_text(&self, sheet: SheetId, at: CellRef) -> Option<Cow<'_, str>> {
        let cell = self.cell(Addr { sheet, at })?;
        Some(match &cell.content {
            Content::Value(CellValue::Number(n)) => Cow::Owned(crate::entry::edit_number(
                *n,
                self.format_at(sheet, at),
                &EntryLocale::EN_US,
                self.date_system,
            )),
            Content::Value(v @ (CellValue::Bool(_) | CellValue::Error(_))) => {
                Cow::Owned(v.to_string())
            }
            // Text nobody typed after an apostrophe shows none.
            _ if !cell.quoted && cell.text_is_quoted() => Cow::Borrowed(&cell.text[1..]),
            _ => cell.input(),
        })
    }

    /// Whether the cell's entry was typed after an apostrophe.
    pub fn is_quoted(&self, sheet: SheetId, at: CellRef) -> bool {
        self.cell(Addr { sheet, at }).is_some_and(|c| c.quoted)
    }

    /// What typing puts in the cell as it is now: [`Book::input`] without an
    /// apostrophe that nobody typed.
    pub fn typed_text(&self, sheet: SheetId, at: CellRef) -> Option<Cow<'_, str>> {
        let cell = self.cell(Addr { sheet, at })?;
        Some(match !cell.quoted && cell.text_is_quoted() {
            true => Cow::Borrowed(&cell.text[1..]),
            false => cell.input(),
        })
    }

    /// Whether typing `text` in the cell would leave it as it is.
    pub fn holds_entry(&self, sheet: SheetId, at: CellRef, text: &str) -> bool {
        let Some(cell) = self.cell(Addr { sheet, at }) else {
            return text.is_empty();
        };
        // Entered again in a cell formatted as Text, all else becomes text.
        if self.keeps_text(sheet, at)
            && !text.starts_with('\'')
            && (cell.formula().is_some() || !matches!(cell.value(), CellValue::Text(_)))
        {
            return false;
        }
        if cell.quoted == cell.text_is_quoted() {
            return cell.input() == text;
        }
        // Text in a cell formatted as text stays text when typed again.
        let bare = cell.text.strip_prefix('\'') == Some(text);
        bare && self.keeps_text(sheet, at)
    }

    pub fn is_occupied(&self, sheet: SheetId, at: CellRef) -> bool {
        self.cell(Addr { sheet, at }).is_some()
    }

    /// The column of the nearest cell that holds something in the row of
    /// `at`, before it or `after` it. Takes time in the logarithm of what
    /// the row holds.
    pub fn next_in_row(&self, sheet: SheetId, at: CellRef, after: bool) -> Option<u32> {
        self.grid(sheet)?.cells.next_in_row(at.row, at.col, after)
    }

    /// Whether the cell holds a formula zcel evaluates. A kept formula
    /// (see [`Book::kept_formula`]) is not one.
    pub fn is_formula(&self, sheet: SheetId, at: CellRef) -> bool {
        self.cell(Addr { sheet, at })
            .is_some_and(|c| c.formula().is_some())
    }

    /// The formula a file stored in the cell that zcel cannot evaluate, if
    /// that is what the cell holds. Its input is `=` followed by the text.
    pub fn kept_formula(&self, sheet: SheetId, at: CellRef) -> Option<&KeptFormula> {
        self.cell(Addr { sheet, at }).and_then(Cell::kept)
    }

    /// How many formulas on `sheet` share their tree with copies of them
    /// beside them, rather than keeping one of their own (see
    /// `book/copies.rs`). For measuring.
    pub fn shared_formula_cells(&self, sheet: SheetId) -> usize {
        self.grid(sheet).map_or(0, |g| {
            g.cells
                .values()
                .filter(|c| matches!(c.content, Content::Copy(_)))
                .count()
        })
    }

    /// Whether the formula in a cell shares its tree with copies of it
    /// beside it (see `book/copies.rs`): its text is what copying the
    /// formula next to it there writes.
    pub fn is_shared_formula(&self, sheet: SheetId, at: CellRef) -> bool {
        self.cell(Addr { sheet, at })
            .is_some_and(|c| matches!(c.content, Content::Copy(_)))
    }

    pub fn has_formulas(&self, sheet: SheetId) -> bool {
        self.grid(sheet)
            .is_some_and(|g| g.cells.values().any(|c| c.formula().is_some()))
    }

    /// Cells on `sheet` that hold something.
    pub fn len(&self, sheet: SheetId) -> usize {
        self.grid(sheet).map_or(0, |g| g.cells.len())
    }

    /// Whether every sheet is empty.
    pub fn is_empty(&self) -> bool {
        self.sheets.iter().all(|s| s.grid.cells.is_empty())
    }

    /// Checks formula text (without its `=`) against this book's sheets.
    pub fn check_formula(&self, src: &str) -> Result<(), FormulaError> {
        let expr = self.parse_entry(src)?;
        self.check_tables(&expr)?;
        // `$5` reads as a name, which none can be: it was meant as an amount.
        let mut amount = None;
        expr.for_each_name(&mut |_, name| {
            if name
                .strip_prefix('$')
                .is_some_and(|n| n.is_empty() || n.starts_with(|c: char| c.is_ascii_digit()))
            {
                amount.get_or_insert_with(|| name.to_owned());
            }
        });
        if let Some(name) = amount {
            return Err(FormulaError {
                message: format!("\"{name}\" is not a name; type an amount without its $"),
                at: src.find(&name).unwrap_or_default(),
            });
        }
        formula::check_references(&expr)
    }

    /// Refuses a formula typed for a data validation or a conditional
    /// format that Excel does not take in one, though a file's may hold it
    /// and is worked out. Text that does not parse is left to the checks
    /// that say why.
    pub fn check_rule_formula(&self, src: &str) -> Result<(), String> {
        // Excel would open no file that keeps `C` or `R1C1` as a name.
        if formula::from_either_style(src, CellRef::new(0, 0)) != src {
            return Err("A rule takes references such as C5 or $C$5, not those of \
                        the R1C1 style (R5C3, R or C alone)."
                .to_owned());
        }
        let joins = formula::parse_with(src, &|name| self.worksheet_by_name(name))
            .is_ok_and(|expr| expr.joins_references());
        if joins {
            return Err("A rule cannot use unions, intersections, ranges between \
                        calculated references, runs of sheets or array constants. \
                        Define a name for them and use the name."
                .to_owned());
        }
        if self.names_tables(src) {
            return Err("A rule cannot use a table's name or its columns. \
                        Define a name for them and use the name."
                .to_owned());
        }
        Ok(())
    }

    /// Whether zcel can work out `src`, which may be a formula nobody
    /// could type: a file's.
    pub fn reads_formula(&self, src: &str) -> bool {
        formula::parse_with(src, &|name| self.worksheet_by_name(name))
            .is_ok_and(|expr| self.check_tables(&expr).is_ok() && !self.reads_program(&expr))
    }

    /// Every table a formula names must exist, as Excel insists on entry.
    fn check_tables(&self, expr: &Expr) -> Result<(), FormulaError> {
        let mut missing = None;
        expr.for_each_structured(&mut |s| {
            if let Some(name) = &s.table
                && self.table_named(name).is_none()
                && missing.is_none()
            {
                missing = Some(name.clone());
            }
        });
        match missing {
            Some(name) => Err(formula::formula_error(
                format!("There is no table named \"{name}\""),
                0,
            )),
            None => Ok(()),
        }
    }

    /// Formula text (without its `=`) from a file written before dynamic
    /// arrays, as it reads today: with `@` wherever the older rules
    /// applied implicit intersection, so it keeps the value it showed
    /// there instead of spilling. `None` when it reads the same either way,
    /// or does not parse.
    pub fn legacy_formula(&self, sheet: SheetId, src: &str) -> Option<String> {
        let (expr, spans) =
            formula::parse_spanned(src, &|name| self.worksheet_by_name(name)).ok()?;
        let many = |on: Option<SheetId>, name: &str| {
            match self.name_expr(on.unwrap_or(sheet), name) {
                Some(Expr::Range(r) | Expr::SheetRef(_, r)) => !r.is_single(),
                Some(Expr::External(e)) => !e.range.is_single(),
                Some(
                    Expr::Number(_)
                    | Expr::Text(_)
                    | Expr::Bool(_)
                    | Expr::Error(_)
                    | Expr::Ref(_)
                    | Expr::Empty,
                ) => false,
                // Anything computed may well be a range or an array.
                Some(_) => true,
                None => self.table_data(name).is_some_and(|(_, r)| !r.is_single()),
            }
        };
        formula::with_implicit_intersections(src, &expr, &spans, &many)
    }

    /// The text of [`Self::legacy_formula`] that reads as `src` today, when
    /// `src` has `@` where the older rules put it and nowhere else: Excel
    /// writes such a formula to files as it was before dynamic arrays.
    pub fn as_legacy(&self, sheet: SheetId, src: &str) -> Option<String> {
        formula::without_implicit(src)
            .into_iter()
            .find(|text| self.legacy_formula(sheet, text).as_deref() == Some(src))
    }

    /// The block a formula entered with Ctrl+Shift+Enter fills, when `at`
    /// is that formula's cell or one of the cells its result fills.
    pub fn fixed_array(&self, sheet: SheetId, at: CellRef) -> Option<CellRange> {
        let anchor = self
            .calc
            .spills
            .anchor_of(Addr { sheet, at })
            .unwrap_or(Addr { sheet, at });
        let (rows, cols) = self.cell(anchor)?.formula()?.fixed()?;
        let range = CellRange::new(
            anchor.at,
            anchor.at.offset(i64::from(rows) - 1, i64::from(cols) - 1),
        );
        range.contains(at).then_some(range)
    }

    /// The blocks of Ctrl+Shift+Enter formulas that reach into `range`.
    pub fn fixed_arrays_in(&self, sheet: SheetId, range: CellRange) -> Vec<CellRange> {
        self.calc
            .spills
            .anchors_on(sheet)
            .filter_map(|at| self.fixed_array(sheet, at))
            .filter(|block| block.intersection(&range).is_some())
            .collect()
    }

    /// Enters `input` (a formula with its `=`) over `range` the way
    /// Ctrl+Shift+Enter does: its result fills the block, however many
    /// values it has, and the other cells of the block are cleared. A
    /// syntax error leaves the book unchanged. Returns what the block held,
    /// for undoing with [`Book::apply_inputs`].
    pub fn set_array_formula(
        &mut self,
        sheet: SheetId,
        range: CellRange,
        input: &str,
    ) -> Result<Vec<(SheetId, CellRef, CellInput)>, FormulaError> {
        let src = input.strip_prefix('=').unwrap_or(input);
        self.check_formula(src)?;
        let mut edits: Vec<(SheetId, CellRef, CellInput)> = self
            .inputs_in(sheet, range)
            .into_iter()
            .filter(|(at, _)| *at != range.start)
            .map(|(at, _)| (sheet, at, CellInput::Typed(String::new())))
            .collect();
        edits.push((
            sheet,
            range.start,
            CellInput::Array {
                formula: format!("={src}"),
                rows: range.rows(),
                cols: range.cols(),
            },
        ));
        Ok(self.apply_inputs(&edits))
    }

    /// The formula typing `input` enters when it starts with a sign or
    /// an `@` rather than `=`: `+A1*2` is `=+A1*2`. `None` when it is a
    /// number, or makes no formula and so is text. [`Book::set_input`]
    /// asks it; [`Book::apply_inputs`], which also takes data that nobody
    /// typed, does not.
    pub fn signed_formula(&self, input: &str) -> Option<String> {
        let formula = crate::entry::signed_formula(input)?;
        let expr = formula::parse_with(&formula[1..], &|name| self.worksheet_by_name(name)).ok()?;
        (crate::entry::is_meant(&expr) && self.check_tables(&expr).is_ok()).then_some(formula)
    }

    /// Sets a cell from raw user input and recalculates what depends on it.
    ///
    /// Input starting with `=` is a formula; a syntax error leaves the book
    /// unchanged. Empty input clears the cell.
    pub fn set_input(
        &mut self,
        sheet: SheetId,
        at: CellRef,
        input: &str,
    ) -> Result<(), FormulaError> {
        let addr = Addr { sheet, at };
        let entered = self.signed_formula(input);
        let input = entered.as_deref().unwrap_or(input);
        let content = match self.copy_of_neighbour(addr, input) {
            Some(copy) => Some((Content::Copy(Box::new(copy)), None)),
            None => self.content_of(input)?,
        };
        if let Some((Content::Formula(f), _)) = &content {
            formula::check_references(&f.expr)?;
        }
        self.write(addr, input, content);
        let mut changed = vec![addr];
        changed.extend(self.follow_table_headers(&[addr]));
        self.recalculate_written(&changed);
        self.imply_formats(&[(sheet, at)]);
        Ok(())
    }

    /// Writes many cells at once, recalculating once at the end, and returns
    /// what each cell held before (`""` for empty) so the batch can be undone
    /// with [`Book::apply_inputs`].
    ///
    /// Unlike [`Book::set_input`] this never fails: a formula with a syntax
    /// error is stored as text, which is what pasted data needs. Edits to
    /// sheets that do not exist are skipped.
    pub fn apply(
        &mut self,
        edits: &[(SheetId, CellRef, String)],
    ) -> Vec<(SheetId, CellRef, CellInput)> {
        // One at a time: a sorted list is millions of them.
        let typed = |input: &String| Cow::Owned(CellInput::Typed(input.clone()));
        let edits = edits.iter().map(|(sheet, at, i)| (*sheet, *at, typed(i)));
        self.apply_each(edits)
    }

    /// Like [`Book::apply`], also taking formulas kept from a file, which is
    /// how a batch it returned is undone or redone.
    pub fn apply_inputs(
        &mut self,
        edits: &[(SheetId, CellRef, CellInput)],
    ) -> Vec<(SheetId, CellRef, CellInput)> {
        let edits = edits.iter();
        self.apply_each(edits.map(|(sheet, at, i)| (*sheet, *at, Cow::Borrowed(i))))
    }

    fn apply_each<'a>(
        &mut self,
        edits: impl ExactSizeIterator<Item = (SheetId, CellRef, Cow<'a, CellInput>)>,
    ) -> Vec<(SheetId, CellRef, CellInput)> {
        let mut previous = Vec::with_capacity(edits.len());
        let mut changed = Vec::with_capacity(edits.len());
        let manual = !self.settings.automatic;
        let mut waiting = HashSet::new();
        for (sheet, at, input) in edits {
            if !self.contains_sheet(sheet) {
                continue;
            }
            let addr = Addr { sheet, at };
            let old = self
                .cell(addr)
                .map_or_else(|| CellInput::Typed(String::new()), Cell::to_input);
            previous.push((sheet, at, self.as_shown(addr, old)));
            self.write_cell_input(addr, &input);
            // The last input for a cell is the one that counts.
            if manual {
                match input.plain() {
                    CellInput::Shown { .. } => waiting.insert(addr),
                    _ => waiting.remove(&addr),
                };
            }
            changed.push(addr);
        }
        // Header cells name their table's columns.
        changed.extend(self.follow_table_headers(&changed));
        self.calc.shown = waiting;
        self.recalculate_written(&changed);
        self.calc.shown.clear();
        // Undo must restore in reverse so repeated cells end at their oldest value.
        previous.reverse();
        previous
    }

    /// What copying a formula puts in a cell: `input`, the formula with
    /// its references moved, and under manual calculation `shown`, the
    /// value its source shows, which the copy shows until it is calculated.
    pub fn copied_input(&self, input: String, shown: Option<&CellValue>) -> CellInput {
        match shown {
            Some(value) if !self.settings.automatic && input.starts_with('=') => CellInput::Shown {
                formula: input,
                value: value.clone(),
            },
            _ => CellInput::Typed(input),
        }
    }

    /// `input`, which puts back the cell at `addr`, with the value the cell
    /// shows if it waits to be calculated. Any other is computed again: a
    /// step undone in parts may show something else in between. So is an
    /// array that spills, for the rest of its values.
    fn as_shown(&self, addr: Addr, input: CellInput) -> CellInput {
        match input {
            CellInput::Typed(formula)
                if (self.calc.unfinished.contains(&addr)
                    || self.settings.automatic && self.is_put_off(addr))
                    && self.calc.spills.active_area(addr).is_none()
                    && let Some(value) = self.cell(addr).map(Cell::value).cloned() =>
            {
                CellInput::Shown { formula, value }
            }
            CellInput::Typed(text)
                if self.calc.is_pending(addr) && self.calc.spills.active_area(addr).is_none() =>
            {
                self.copied_input(text, self.cell(addr).map(Cell::value))
            }
            CellInput::Quoted { input, quoted } => self.as_shown(addr, *input).marked(quoted),
            CellInput::Formatted { input, format } => {
                self.as_shown(addr, *input).formatted(Some(format))
            }
            other => other,
        }
    }

    /// The block from `A1` to the last row and column that is occupied or
    /// shows a spilled value, or `None` for an empty sheet.
    pub fn used_range(&self, sheet: SheetId) -> Option<CellRange> {
        let cells = &self.grid(sheet)?.cells;
        // Arrays spill from occupied cells, so they only ever add to it.
        let spills = self.spill_areas(sheet);
        let last_row = cells.last_row()?;
        let last_col = cells.last_col()?;
        let last_row = spills.clone().map(|r| r.end.row).fold(last_row, u32::max);
        let last_col = spills.map(|r| r.end.col).fold(last_col, u32::max);
        Some(CellRange::new(
            CellRef::new(0, 0),
            CellRef::new(last_row, last_col),
        ))
    }

    /// The raw inputs of occupied cells in `range`, in row-major order.
    pub fn inputs_in(&self, sheet: SheetId, range: CellRange) -> Vec<(CellRef, Cow<'_, str>)> {
        self.grid(sheet)
            .into_iter()
            .flat_map(|g| g.cells.range(range))
            .map(|(at, c)| (at, c.input()))
            .collect()
    }

    /// Occupied cells inside `range` (in row-major order, though callers
    /// should not count on it). Takes time in the rows of the range that
    /// hold something and the cells found, not in the size of the sheet.
    pub fn values_in(
        &self,
        sheet: SheetId,
        range: CellRange,
    ) -> impl Iterator<Item = (CellRef, &CellValue)> {
        self.grid(sheet)
            .into_iter()
            .flat_map(move |g| g.cells.range(range))
            .map(|(at, c)| (at, c.value()))
    }

    /// Where the occupied cells of `range` are, in row-major order.
    pub fn occupied_cells(
        &self,
        sheet: SheetId,
        range: CellRange,
    ) -> impl Iterator<Item = CellRef> + '_ {
        self.grid(sheet)
            .into_iter()
            .flat_map(move |g| g.cells.range(range))
            .map(|(at, _)| at)
    }

    /// The last row and the last column that hold something, formulas'
    /// spilled values left out.
    pub fn last_occupied(&self, sheet: SheetId) -> Option<CellRef> {
        let cells = &self.grid(sheet)?.cells;
        Some(CellRef::new(cells.last_row()?, cells.last_col()?))
    }

    /// Clears every cell in `range`.
    pub fn clear_range(&mut self, sheet: SheetId, range: CellRange) {
        let cleared: Vec<Addr> = self
            .inputs_in(sheet, range)
            .into_iter()
            .map(|(at, _)| Addr { sheet, at })
            .collect();
        for addr in &cleared {
            self.remove(*addr);
        }
        self.recalculate_written(&cleared);
    }

    /// Where a data-edge jump (Ctrl/Cmd + arrow) from `from` lands.
    ///
    /// Inside a run of filled cells it stops at the last filled cell of the run;
    /// otherwise it stops at the next filled cell, or the sheet edge if none.
    pub fn jump(&self, sheet: SheetId, from: CellRef, dir: Direction) -> CellRef {
        let occupied = |at: CellRef| self.is_occupied(sheet, at);
        let Some(next) = from.step(dir) else {
            return from;
        };
        if occupied(from) && occupied(next) {
            let mut at = next;
            while let Some(n) = at.step(dir).filter(|n| occupied(*n)) {
                at = n;
            }
            return at;
        }

        // Nearest occupied cell beyond `from` on the same line, without
        // walking up to a million empty cells.
        let cells = self.grid(sheet).map(|g| &g.cells);
        let found = cells.and_then(|cells| match dir {
            Direction::Up => cells
                .next_in_col(from.col, from.row, false)
                .map(|row| CellRef::new(row, from.col)),
            Direction::Down => cells
                .next_in_col(from.col, from.row, true)
                .map(|row| CellRef::new(row, from.col)),
            Direction::Left => cells
                .next_in_row(from.row, from.col, false)
                .map(|col| CellRef::new(from.row, col)),
            Direction::Right => cells
                .next_in_row(from.row, from.col, true)
                .map(|col| CellRef::new(from.row, col)),
        });
        found.unwrap_or_else(|| {
            let (dr, dc) = dir.delta();
            let far = i64::from(MAX_ROWS.max(MAX_COLS));
            from.offset(dr * far, dc * far)
        })
    }

    fn content_of(
        &self,
        input: &str,
    ) -> Result<Option<(Content, Option<NumberFormat>)>, FormulaError> {
        Ok(match input.strip_prefix('=') {
            // Nothing after it: the sign itself, as in Excel.
            Some("") => Some((Content::Value(CellValue::Text(input.to_owned())), None)),
            Some(src) => {
                let expr = self.parse_entry(src)?;
                self.check_tables(&expr)?;
                let formula = Formula {
                    deps: Vec::new(), // resolved in `write`, which knows the sheet
                    expr,
                    value: CellValue::Number(0.),
                    fixed: None,
                };
                Some((Content::Formula(Box::new(formula)), None))
            }
            None => CellValue::parse_input_in(input, self.date_system)
                .map(|(value, format)| (Content::Value(value), format)),
        })
    }

    /// Content for `input`, storing a formula with a syntax error as text.
    fn lenient_content(&self, input: &str) -> Option<(Content, Option<NumberFormat>)> {
        self.content_of(input)
            .unwrap_or_else(|_| Some((Content::Value(CellValue::Text(input.to_owned())), None)))
    }

    /// Writes `input` to a cell, without recalculating.
    fn write_cell_input(&mut self, addr: Addr, input: &CellInput) {
        match input {
            CellInput::Shown { formula, value } => {
                self.write_input(addr, formula);
                if !self.settings.automatic {
                    self.set_result(addr, value.clone());
                }
                self.earlier.give(StoredValue {
                    sheet: addr.sheet,
                    at: addr.at,
                    value: value.clone(),
                    block: None,
                });
            }
            CellInput::Typed(input) => self.write_input(addr, input),
            CellInput::Kept(kept) => {
                let input = format!("={}", kept.formula);
                let content = Some((Content::Kept(Box::new(kept.clone())), None));
                self.write(addr, &input, content);
            }
            CellInput::Rich(rich) => {
                let (input, content) = rich_content(rich);
                self.write(addr, &input, Some((content, None)));
            }
            CellInput::Picture(picture) => self.store_picture(addr, picture),
            CellInput::Number { value, format } => {
                self.store_number(addr, *value, format.clone());
            }
            CellInput::Quoted { input, quoted } => {
                self.write_cell_input(addr, input);
                self.set_quoted_at(addr, *quoted);
            }
            CellInput::Formatted { input, format } => {
                self.write_cell_input(addr, input);
                self.set_implied_format(addr, Some(format.clone()));
            }
            CellInput::Array {
                formula,
                rows,
                cols,
            } => {
                let mut content = self.lenient_content(formula);
                if let Some((Content::Formula(f), _)) = &mut content {
                    f.fixed = Some((*rows, *cols));
                }
                self.write(addr, formula, content);
            }
        }
    }

    /// Writes text as typed, or as a rewrite of a formula's references
    /// made it, without recalculating: a copy of a neighbour's formula
    /// shares its tree, and anything else is parsed (see
    /// [`Book::lenient_content`]).
    fn write_input(&mut self, addr: Addr, input: &str) {
        let content = match self.copy_of_neighbour(addr, input) {
            Some(copy) => Some((Content::Copy(Box::new(copy)), None)),
            None => self.lenient_content(input),
        };
        self.write(addr, input, content);
    }

    /// Replaces a cell's content and dependency links, without recalculating.
    fn write(&mut self, addr: Addr, input: &str, content: Option<(Content, Option<NumberFormat>)>) {
        self.remove(addr);
        let Some((mut content, implicit)) = content else {
            return;
        };
        match &mut content {
            Content::Formula(f) => {
                self.earlier.wrote(addr);
                f.deps = self.dependencies(addr.sheet, Some(addr.at), &f.expr);
                let deps = f.deps.clone();
                self.link(addr, &deps);
            }
            Content::Copy(c) => {
                self.earlier.wrote(addr);
                if let Some(deps) = c.deps.clone() {
                    self.link(addr, &deps);
                }
                let expr = c.expr();
                #[cfg(debug_assertions)]
                {
                    let parsed = input.strip_prefix('=').and_then(|src| {
                        formula::parse_with(src, &|n| self.worksheet_by_name(n)).ok()
                    });
                    debug_assert_eq!(parsed.as_ref(), Some(&*expr), "a copy parses as its tree");
                }
                drop(expr);
                let (tree, offset) = (c.tree.clone(), c.offset);
                self.join_run(addr, &tree, offset);
            }
            Content::Kept(_) => self.has_kept = true,
            _ => {}
        }
        if let Some(grid) = self.grid_mut(addr.sheet) {
            // A copy's text is its tree's.
            let text = match content {
                Content::Copy(_) => Box::default(),
                _ => input.into(),
            };
            let mut cell = Cell {
                text,
                content,
                implicit,
                quoted: false,
            };
            cell.quoted = cell.text_is_quoted();
            grid.cells.insert(addr.at, cell);
        }
        if self.precision_as_displayed && !self.digits_stand {
            self.store_as_displayed(addr);
        }
    }

    // ---- Date system -------------------------------------------------------

    /// Which day the book's date serials count from: 1900 unless the file
    /// said otherwise.
    pub fn date_system(&self) -> DateSystem {
        self.date_system
    }

    /// Changes the date system. Serials stay as they are, so every date
    /// moves by four years; formulas are recalculated in the new system.
    pub fn set_date_system(&mut self, system: DateSystem) {
        if self.date_system == system {
            return;
        }
        let gives = |text: &str, n: f64| {
            matches!(
                CellValue::parse_input_in(text, system),
                Some((CellValue::Number(m), _)) if m == n
            )
        };
        self.date_system = system;
        let sheets: Vec<SheetId> = self.sheets.iter().map(|s| s.id).collect();
        for sheet in sheets {
            // A date in text is another number now.
            self.lookups.invalidate_sheet(sheet);
            // A date typed is what it was typed as no more: read again, as
            // when it is copied, it would be another day.
            let Some(grid) = self.grid_mut(sheet) else {
                continue;
            };
            let dates: Vec<(CellRef, f64)> = (grid.cells.iter())
                .filter_map(|(at, cell)| match cell.content {
                    Content::Value(CellValue::Number(n)) if !gives(&cell.text, n) => Some((at, n)),
                    _ => None,
                })
                .collect();
            for (at, n) in dates {
                if let Some(cell) = grid.cells.get_mut(&at) {
                    cell.text = n.to_string().into();
                }
            }
        }
        let formulas: Vec<Addr> = self
            .sheets
            .iter()
            .flat_map(|s| {
                s.grid
                    .cells
                    .iter()
                    .filter(|(_, c)| c.formula().is_some())
                    .map(move |(at, _)| Addr { sheet: s.id, at })
            })
            .collect();
        self.recalculate(&formulas);
    }

    // ---- Number formats and column widths ------------------------------

    /// The format a cell displays numbers with; `None` means General.
    ///
    /// A format applied to the cell's range wins; then a format stored for
    /// the cell (from a file), or for its row or its column; then the
    /// format its input implied.
    pub fn format_at(&self, sheet: SheetId, at: CellRef) -> Option<&NumberFormat> {
        let grid = self.grid(sheet)?;
        match self.applied_format(sheet, at) {
            // General itself: a format that only shows as General (see
            // `NumberFormat::is_plain_general`) is the cell's format.
            Some(f) if f.is_plain_general() => None,
            Some(f) => Some(f),
            None => grid.cells.get(&at)?.implicit.as_ref(),
        }
    }

    /// The format what is in a cell implies: `0%` for `12%`, or the one a
    /// formula gave when it was entered.
    pub fn implied_format(&self, sheet: SheetId, at: CellRef) -> Option<&NumberFormat> {
        self.grid(sheet)?.cells.get(&at)?.implicit.as_ref()
    }

    fn set_implied_format(&mut self, addr: Addr, format: Option<NumberFormat>) {
        if let Some(cell) = self.cell_mut(addr) {
            cell.implicit = format;
        }
    }

    /// Gives the formulas just entered in `cells` the formats Excel gives
    /// them, going by what they read and calculate (see
    /// `formula_format.rs`). Writing a formula otherwise gives it none: a
    /// file says what its formulas are shown in, a paste and undo bring
    /// their own, and a calculation changes no format.
    /// Returns the cells whose formula gives a format to cells in General
    /// alone: whatever else they had stays.
    pub fn imply_formats(&mut self, cells: &[(SheetId, CellRef)]) -> HashSet<(SheetId, CellRef)> {
        let mut given = Vec::new();
        let mut weak = HashSet::new();
        for &(sheet, at) in cells {
            if let Some(entered) = self.entered_format(sheet, at) {
                let addr = Addr { sheet, at };
                self.set_implied_format(addr, Some(entered.format));
                given.push(addr);
                if entered.weak {
                    weak.insert((sheet, at));
                }
            }
        }
        if given.is_empty() {
            return weak;
        }
        if self.precision_as_displayed {
            self.recalculate(&given);
        } else {
            self.appearance_changed();
        }
        weak
    }

    /// The format applied to a cell, or stored for it, its row or its
    /// column from a file, General included, leaving out the format its
    /// input implies.
    pub fn applied_format(&self, sheet: SheetId, at: CellRef) -> Option<&NumberFormat> {
        let grid = self.grid(sheet)?;
        grid.formats
            .last_at(at)
            .map(|(_, f)| f)
            .or_else(|| grid.cell_formats.get(&at))
            .or_else(|| grid.line_formats.at(at))
    }

    /// Stores a format for one cell, as files record them. Unlike
    /// [`Book::set_format`] this is meant for loading, not for undoable edits.
    pub fn set_cell_format(&mut self, sheet: SheetId, at: CellRef, format: Option<NumberFormat>) {
        if let Some(grid) = self.grid_mut(sheet) {
            match format {
                Some(f) => grid.cell_formats.insert(at, f),
                None => grid.cell_formats.remove(&at),
            };
        }
        self.appearance_changed();
    }

    /// What a cell shows: its value, with numbers in the cell's format,
    /// and nothing for a zero its sheet hides.
    pub fn display(&self, sheet: SheetId, at: CellRef) -> Option<String> {
        if self.hides_zero(sheet, at) {
            return Some(String::new());
        }
        Some(match self.get(sheet, at)? {
            CellValue::Number(n) => match self.format_at(sheet, at) {
                Some(format) => format.format_in(*n, self.date_system),
                None => crate::entry::general_shown(*n),
            },
            other => other.to_string(),
        })
    }

    /// What a cell shows on its sheet, under `format`: [`Self::display`]
    /// with text in the format's text section.
    pub fn shown_in(
        &self,
        sheet: SheetId,
        at: CellRef,
        format: Option<&NumberFormat>,
    ) -> Option<String> {
        if self.hides_zero(sheet, at) {
            return Some(String::new());
        }
        Some(match (self.get(sheet, at)?, format) {
            (CellValue::Number(n), Some(format)) => format.format_in(*n, self.date_system),
            (CellValue::Number(n), None) => crate::entry::general_shown(*n),
            (CellValue::Text(t), Some(format)) => format.format_text(t),
            (other, _) => other.to_string(),
        })
    }

    /// Applies `format` to every cell in `range`, including empty cells and
    /// cells filled later. Applying General shows plain numbers, even in
    /// cells typed as `12%`.
    pub fn set_format(&mut self, sheet: SheetId, range: CellRange, format: NumberFormat) {
        self.set_format_on(sheet, &[range], format);
    }

    /// [`Book::set_format`] of several ranges at once.
    pub fn set_format_on(&mut self, sheet: SheetId, ranges: &[CellRange], format: NumberFormat) {
        if let Some(grid) = self.grid_mut(sheet) {
            // Layers these hide completely are no longer needed.
            let hidden = spatial::held_by(ranges);
            grid.formats.retain(|(r, _)| !hidden(r));
            let laid = ranges.iter().map(|r| (*r, format.clone()));
            grid.formats.extend(laid);
        }
        self.appearance_changed();
    }

    /// All applied format layers of a sheet, for saving or undo.
    pub fn format_layers(&self, sheet: SheetId) -> &[(CellRange, NumberFormat)] {
        self.grid(sheet).map_or(&[], |g| g.formats.as_slice())
    }

    pub fn set_format_layers(&mut self, sheet: SheetId, layers: Vec<(CellRange, NumberFormat)>) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.formats = layers.into();
        }
    }

    /// The codes of the number formats the book's cells have been given,
    /// each once, in the order of the sheets.
    pub fn used_format_codes(&self) -> Vec<String> {
        let mut codes = Vec::new();
        let mut seen = HashSet::new();
        for sheet in self.sheet_ids() {
            let Some(grid) = self.grid(sheet) else {
                continue;
            };
            let mut cells: Vec<_> = grid.cell_formats.iter().collect();
            cells.sort_unstable_by_key(|(at, _)| **at);
            let layers = grid.formats.as_slice().iter().map(|(_, f)| f);
            let cells = cells.into_iter().map(|(_, f)| f);
            for format in layers.chain(grid.line_formats.values()).chain(cells) {
                if !format.is_plain_general() && seen.insert(format.code().to_owned()) {
                    codes.push(format.code().to_owned());
                }
            }
        }
        codes
    }

    /// Takes the number formats with these `codes` out of the book: the
    /// cells that have one are General, as Excel leaves them when a
    /// custom format is deleted. Returns the formats of the sheets that
    /// changed as they were, for [`Book::swap_sheet_formats`].
    pub fn delete_formats(&mut self, codes: &[String]) -> Vec<SheetFormats> {
        let gone = |f: &NumberFormat| codes.iter().any(|c| c == f.code());
        let mut changed = Vec::new();
        for sheet in self.sheet_ids() {
            let Some(grid) = self.grid_mut(sheet) else {
                continue;
            };
            let layers = grid.formats.as_slice();
            let stored = grid.cell_formats.values().chain(grid.line_formats.values());
            if !layers.iter().map(|(_, f)| f).chain(stored).any(gone) {
                continue;
            }
            let was = SheetFormats {
                sheet,
                layers: layers.to_vec(),
                cells: grid.cell_formats.clone(),
                lines: grid.line_formats.clone(),
            };
            let mut layers = was.layers.clone();
            let layers_formats = layers.iter_mut().map(|(_, f)| f);
            let stored = grid.cell_formats.values_mut();
            let stored = stored.chain(grid.line_formats.values_mut());
            for format in layers_formats.chain(stored) {
                if gone(format) {
                    *format = NumberFormat::general();
                }
            }
            grid.formats = layers.into();
            changed.push(was);
        }
        self.appearance_changed();
        changed
    }

    /// Gives sheets the number formats they had; returns those they have
    /// now, to change them back.
    pub fn swap_sheet_formats(&mut self, formats: Vec<SheetFormats>) -> Vec<SheetFormats> {
        let mut now = Vec::with_capacity(formats.len());
        for was in formats {
            if let Some(grid) = self.grid_mut(was.sheet) {
                now.push(SheetFormats {
                    sheet: was.sheet,
                    layers: grid.formats.as_slice().to_vec(),
                    cells: std::mem::replace(&mut grid.cell_formats, was.cells),
                    lines: std::mem::replace(&mut grid.line_formats, was.lines),
                });
                grid.formats = was.layers.into();
            }
        }
        self.appearance_changed();
        now
    }

    /// A column's width, if one was set, in the unit spreadsheet files use:
    /// the number of digit widths of the default font, padding included.
    /// Views turn it into pixels with their own font's digit width.
    pub fn col_width(&self, sheet: SheetId, col: u32) -> Option<f32> {
        self.col_width_setting(sheet, col).map(|w| w.chars)
    }

    /// A column's width, if one was set, and whether it was fitted.
    pub fn col_width_setting(&self, sheet: SheetId, col: u32) -> Option<ColWidth> {
        self.grid(sheet)?.col_widths.get(&col).copied()
    }

    /// Recomputes the formulas that read how cells look (CELL), after a
    /// format, style or width changed.
    pub(crate) fn appearance_changed(&mut self) {
        if self.calc.volatile().next().is_some() {
            self.recalculate(&[]);
        }
    }

    /// Sets (or with `None`, resets) a column's width by hand, in
    /// characters.
    pub fn set_col_width(&mut self, sheet: SheetId, col: u32, width: Option<f32>) {
        self.put_col_width(sheet, col, width.map(ColWidth::custom));
    }

    /// Sets a column's width as it was before, or fits it.
    pub fn put_col_width(&mut self, sheet: SheetId, col: u32, width: Option<ColWidth>) {
        if let Some(grid) = self.grid_mut(sheet) {
            match width {
                Some(w) => grid.col_widths.insert(col, w),
                None => grid.col_widths.remove(&col),
            };
        }
        self.appearance_changed();
    }

    /// Sets the widths of many columns at once, as a file gives them.
    pub fn put_col_widths(
        &mut self,
        sheet: SheetId,
        widths: impl IntoIterator<Item = (u32, ColWidth)>,
    ) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.col_widths.extend(widths);
        }
        self.appearance_changed();
    }

    /// Every column with a width, in characters, and how it came by it.
    pub fn col_width_settings(&self, sheet: SheetId) -> impl Iterator<Item = (u32, ColWidth)> + '_ {
        self.grid(sheet)
            .into_iter()
            .flat_map(|g| g.col_widths.iter().map(|(c, w)| (*c, *w)))
    }

    /// Every column with a width set, in characters.
    pub fn col_widths(&self, sheet: SheetId) -> impl Iterator<Item = (u32, f32)> + '_ {
        self.grid(sheet)
            .into_iter()
            .flat_map(|g| g.col_widths.iter().map(|(c, w)| (*c, w.chars)))
    }

    /// The columns with a width set in `cols`, in column order.
    pub fn col_widths_in(
        &self,
        sheet: SheetId,
        cols: std::ops::Range<u32>,
    ) -> impl Iterator<Item = (u32, f32)> + '_ {
        self.grid(sheet)
            .into_iter()
            .flat_map(move |g| g.col_widths.range(cols.clone()).map(|(c, w)| (*c, w.chars)))
    }

    // ---- Row heights -----------------------------------------------------

    /// A row's height, if one was set, in points as files store them.
    /// Views turn points into pixels at their own scale.
    pub fn row_height(&self, sheet: SheetId, row: u32) -> Option<RowHeight> {
        self.grid(sheet)?.row_heights.get(&row).copied()
    }

    /// Sets (or with `None`, resets) a row's height.
    pub fn set_row_height(&mut self, sheet: SheetId, row: u32, height: Option<RowHeight>) {
        if let Some(grid) = self.grid_mut(sheet) {
            match height {
                Some(h) => grid.row_heights.insert(row, h),
                None => grid.row_heights.remove(&row),
            };
        }
    }

    /// Every row with a height set, in row order.
    pub fn row_heights(&self, sheet: SheetId) -> impl Iterator<Item = (u32, RowHeight)> + '_ {
        self.grid(sheet)
            .into_iter()
            .flat_map(|g| g.row_heights.iter().map(|(r, h)| (*r, *h)))
    }

    /// The rows with a height set in `rows`, in row order.
    pub fn row_heights_in(
        &self,
        sheet: SheetId,
        rows: std::ops::Range<u32>,
    ) -> impl Iterator<Item = (u32, RowHeight)> + '_ {
        self.grid(sheet)
            .into_iter()
            .flat_map(move |g| g.row_heights.range(rows.clone()).map(|(r, h)| (*r, *h)))
    }

    /// The height of the sheet's rows that have none of their own, in
    /// points: the sheet's own default, or the default font's.
    pub fn default_row_height(&self, sheet: SheetId) -> f32 {
        self.custom_default_row_height(sheet)
            .unwrap_or(self.default_font.row_points)
    }

    /// The sheet's own default row height, in points, when it sets one
    /// other than the default font's (as `customHeight` marks it).
    pub fn custom_default_row_height(&self, sheet: SheetId) -> Option<f32> {
        self.grid(sheet).and_then(|g| g.default_row_height)
    }

    /// Sets the height of the rows without one of their own (`None` for
    /// the default font's).
    pub fn set_default_row_height(&mut self, sheet: SheetId, points: Option<f32>) {
        let natural = self.default_font.row_points;
        if let Some(grid) = self.grid_mut(sheet) {
            grid.default_row_height = points.filter(|p| *p != natural);
        }
    }

    /// How wide the sheet's columns without a width of their own are, as
    /// its file says (`defaultColWidth` and `baseColWidth`); both unset
    /// for a new sheet, whose columns are eight digits wide and padded.
    pub fn default_col_width(&self, sheet: SheetId) -> DefaultColWidth {
        self.grid(sheet)
            .map(|g| g.default_col_width)
            .unwrap_or_default()
    }

    /// The width the sheet's file gives columns that nobody sized, where it
    /// says one: made on another screen it is another than zcel's.
    pub fn plain_col_width(&self, sheet: SheetId) -> Option<f32> {
        self.grid(sheet)?.plain_col_width
    }

    pub fn set_plain_col_width(&mut self, sheet: SheetId, width: Option<f32>) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.plain_col_width = width;
        }
    }

    /// Sets how wide the sheet's columns without a width of their own
    /// are.
    pub fn set_default_col_width(&mut self, sheet: SheetId, width: DefaultColWidth) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.default_col_width = width;
        }
    }

    /// The workbook's default font (the Normal style's): what text whose
    /// style names no family or size is in, Calibri 11 in a new book.
    pub fn default_font(&self) -> crate::DefaultFont {
        self.default_font
    }

    /// Sets the workbook's default font, as a file has it. Rows without a
    /// height of their own, on sheets without one of their own, take its.
    pub fn set_default_font(&mut self, font: crate::DefaultFont) {
        self.default_font = font;
    }

    /// The height a row takes, in points: its own, or the sheet's default.
    pub fn row_points(&self, sheet: SheetId, row: u32) -> f32 {
        self.row_height(sheet, row)
            .map_or_else(|| self.default_row_height(sheet), |h| h.points)
    }

    /// The rows and columns of `sheet` that stay in view while the rest
    /// scrolls.
    pub fn frozen(&self, sheet: SheetId) -> Frozen {
        self.grid(sheet).map(|g| g.frozen).unwrap_or_default()
    }

    /// Freezes rows and columns of `sheet` (or with [`Frozen::NONE`],
    /// unfreezes them).
    pub fn set_frozen(&mut self, sheet: SheetId, frozen: Frozen) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.frozen = frozen;
        }
    }

    /// Whether `sheet` draws gridlines between its cells. Sheets do
    /// unless told not to.
    pub fn show_gridlines(&self, sheet: SheetId) -> bool {
        self.grid(sheet).is_none_or(|g| !g.gridlines_hidden)
    }

    pub fn set_show_gridlines(&mut self, sheet: SheetId, show: bool) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.gridlines_hidden = !show;
        }
    }

    /// Whether `sheet` shows the formulas and inputs of its cells in
    /// place of their values.
    pub fn show_formulas(&self, sheet: SheetId) -> bool {
        self.grid(sheet).is_some_and(|g| g.show_formulas)
    }

    pub fn set_show_formulas(&mut self, sheet: SheetId, show: bool) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.show_formulas = show;
        }
    }

    /// Whether `sheet` shows the cells whose value is zero. Sheets do
    /// unless told not to.
    pub fn show_zeros(&self, sheet: SheetId) -> bool {
        self.grid(sheet).is_none_or(|g| !g.zeros_hidden)
    }

    pub fn set_show_zeros(&mut self, sheet: SheetId, show: bool) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.zeros_hidden = !show;
        }
    }

    /// Whether the cell's value is a zero its sheet does not show. A
    /// format with a section of its own for zeros shows them all the
    /// same, as in Excel; a value that only rounds to zero is not one.
    pub fn hides_zero(&self, sheet: SheetId, at: CellRef) -> bool {
        !self.show_zeros(sheet)
            && matches!(self.get(sheet, at), Some(CellValue::Number(n)) if *n == 0.)
            && !self
                .format_at(sheet, at)
                .is_some_and(NumberFormat::has_zero_section)
    }

    /// Whether `sheet` shows its row numbers and column letters. Sheets
    /// do unless told not to.
    pub fn show_headings(&self, sheet: SheetId) -> bool {
        self.grid(sheet).is_none_or(|g| !g.headings_hidden)
    }

    pub fn set_show_headings(&mut self, sheet: SheetId, show: bool) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.headings_hidden = !show;
        }
    }

    /// Whether `sheet` runs from right to left, its first column at the
    /// right of the window.
    pub fn right_to_left(&self, sheet: SheetId) -> bool {
        self.grid(sheet).is_some_and(|g| g.right_to_left)
    }

    pub fn set_right_to_left(&mut self, sheet: SheetId, on: bool) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.right_to_left = on;
        }
    }

    /// Whether `sheet` shows its rulers in Page Layout view.
    pub fn show_ruler(&self, sheet: SheetId) -> bool {
        self.grid(sheet).is_none_or(|g| !g.ruler_hidden)
    }

    pub fn set_show_ruler(&mut self, sheet: SheetId, show: bool) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.ruler_hidden = !show;
        }
    }

    /// Whether `sheet` shows the white space round its pages in Page
    /// Layout view: their margins and the gaps between them.
    pub fn show_white_space(&self, sheet: SheetId) -> bool {
        self.grid(sheet).is_none_or(|g| !g.white_space_hidden)
    }

    pub fn set_show_white_space(&mut self, sheet: SheetId, show: bool) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.white_space_hidden = !show;
        }
    }

    /// How large the sheet's cells were last drawn, in percent, when
    /// known.
    pub fn sheet_zoom(&self, sheet: SheetId) -> Option<u16> {
        self.grid(sheet).and_then(|g| g.zoom)
    }

    pub fn set_sheet_zoom(&mut self, sheet: SheetId, percent: Option<u16>) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.zoom = percent;
        }
    }

    // ---- Inserting and deleting rows and columns ------------------------

    /// Inserts or deletes whole rows or columns of `sheet`. Cells after them
    /// move, and formulas on every sheet are rewritten to keep reading the
    /// same cells: references shift, ranges grow or shrink, and references
    /// to deleted cells become `#REF!`. Format and style layers, stored cell
    /// formats and styles, column widths and merged cells move with the
    /// cells.
    ///
    /// Inserting is refused when it would push cells that hold something
    /// off the end of the sheet. The result undoes the edit exactly when
    /// passed to [`Book::undo_lines`] before anything else changes.
    pub fn edit_lines(&mut self, sheet: SheetId, edit: LineEdit) -> Result<LinesUndo, LinesError> {
        self.edit_runs(sheet, vec![edit])
    }

    /// Makes `edits` in turn in one pass over the cells and formulas, which
    /// deletes thousands of rows apart from one another in the time of a
    /// few. `None`, having done nothing, for edits that have to be made one
    /// by one: it takes rows deleted from the last ones up, or inserted
    /// from the first ones down, on a sheet without data tables.
    pub fn edit_lines_together(
        &mut self,
        sheet: SheetId,
        edits: Vec<LineEdit>,
    ) -> Option<Result<LinesUndo, LinesError>> {
        self.takes_runs(sheet, &edits)
            .then(|| self.edit_runs(sheet, edits))
    }

    /// Whether [`Book::edit_runs`] makes `edits` in one pass: rows, in an
    /// order [`LineRuns`] takes, with no data table to refuse one halfway.
    fn takes_runs(&self, sheet: SheetId, edits: &[LineEdit]) -> bool {
        edits.iter().all(|e| e.axis == Axis::Rows)
            && self.grid(sheet).is_some_and(|g| g.data_tables.is_empty())
            && LineRuns::new(edits).is_some()
    }

    /// Makes `edits` as [`Book::edit_lines`] makes each in turn, passing
    /// over the cells and formulas once: one edit, or several that
    /// [`Book::takes_runs`].
    fn edit_runs(&mut self, sheet: SheetId, edits: Vec<LineEdit>) -> Result<LinesUndo, LinesError> {
        let grid = self.grid(sheet).ok_or(LinesError::NoSuchSheet)?;
        for edit in &edits {
            if !edit.is_valid() {
                return Err(LinesError::OutOfRange);
            }
            data_tables::check_lines(grid, edit)?;
        }
        let mut last = match edits.first().map(|e| e.axis) {
            Some(Axis::Cols) => grid.cells.last_col(),
            _ => grid.cells.last_row(),
        };
        for edit in edits.iter().filter(|e| e.insert) {
            if last.is_some_and(|line| line >= edit.axis.size() - edit.count) {
                return Err(LinesError::WouldPushOff(edit.axis));
            }
            last = last.and_then(|line| edit.map_line(line));
        }
        let layout = Layout {
            formats: grid.formats.clone(),
            cell_formats: grid.cell_formats.clone(),
            styles: grid.styles.clone(),
            cell_styles: grid.cell_styles.clone(),
            col_styles: grid.col_styles.clone(),
            row_styles: grid.row_styles.clone(),
            line_formats: grid.line_formats.clone(),
            col_widths: grid.col_widths.clone(),
            row_heights: grid.row_heights.clone(),
            hidden_rows: grid.hidden_rows.clone(),
            hidden_cols: grid.hidden_cols.clone(),
            outline: grid.outline.clone(),
            filter: grid.filter.clone(),
            merges: grid.merges.clone(),
            links: grid.links.clone(),
            notes: grid.notes.clone(),
            conditional: grid.conditional.clone(),
            page: grid.page.clone(),
            protected_ranges: grid.protected_ranges.clone(),
            data_tables: grid.data_tables.clone(),
            advanced_filter: grid.advanced_filter,
            sort_state: grid.sort_state.clone(),
            ignored_errors: grid.ignored_errors.clone(),
            custom_views: grid.custom_views.clone(),
            watches: grid.watches.clone(),
            scenarios: grid.scenarios.clone(),
        };
        let names = self.names.clone();
        let validations = self.validation_snapshot();
        let tables = self.tables.clone();
        let drawings = self.drawing_snapshot();
        let sparklines = self.sparkline_snapshot();
        let pivots = self.pivot_snapshot();
        let mut headers = Vec::new();
        for edit in &edits {
            self.edit_lines_in_names(sheet, edit);
            self.edit_lines_in_validations(sheet, edit);
            headers.extend(self.edit_lines_in_tables(sheet, edit));
            self.unlink_pivot_charts(&|p| p.sheet == sheet && edit.map_range(p.range).is_none());
            self.edit_lines_in_charts(sheet, edit);
            self.edit_lines_in_sparklines(sheet, edit);
            self.edit_lines_in_pivots(sheet, edit);
        }
        let made = self.lines_made(sheet, &edits);
        let (before, mut touched) = self.shift_lines(sheet, &edits);
        touched.extend(self.name_table_headers(sheet, headers));
        touched.extend(self.data_tables_without_input(sheet));
        // Formulas that moved, or read names that moved, follow the names.
        if !names.is_empty() {
            touched.extend(self.relink_name_users());
        }
        if tables.iter().any(|t| t.sheet == sheet) {
            touched.extend(self.relink_structured());
        }
        self.recalculate(&touched);
        self.settle_slicers();
        Ok(LinesUndo {
            sheet,
            edits,
            before,
            layout,
            names,
            validations,
            tables,
            drawings,
            sparklines,
            pivots,
            made,
        })
    }

    /// Reverses an [`Book::edit_lines`] or [`Book::edit_lines_together`].
    /// Returns the sheet and the edits that redo it.
    pub fn undo_lines(&mut self, undo: LinesUndo) -> (SheetId, Vec<LineEdit>) {
        let LinesUndo {
            sheet,
            edits,
            before,
            layout,
            names,
            validations,
            tables,
            drawings,
            sparklines,
            pivots,
            made,
        } = undo;
        self.names = names;
        self.tables = tables;
        self.restore_validations(validations);
        let back: Vec<LineEdit> = edits.iter().rev().map(|e| e.inverse()).collect();
        self.lines_undone(sheet, &back, made);
        let (_, mut touched) = self.shift_lines(sheet, &back);
        // A data table that comes back different, its input cell there
        // again, is computed again.
        touched.extend(self.data_tables_not_yet(sheet, &layout.data_tables));
        if let Some(grid) = self.grid_mut(sheet) {
            grid.formats = layout.formats;
            grid.cell_formats = layout.cell_formats;
            grid.styles = layout.styles;
            grid.cell_styles = layout.cell_styles;
            grid.col_styles = layout.col_styles;
            grid.row_styles = layout.row_styles;
            grid.line_formats = layout.line_formats;
            grid.col_widths = layout.col_widths;
            grid.row_heights = layout.row_heights;
            grid.hidden_rows = layout.hidden_rows;
            grid.hidden_cols = layout.hidden_cols;
            grid.outline = layout.outline;
            grid.filter = layout.filter;
            grid.merges = layout.merges;
            grid.links = layout.links;
            grid.notes = layout.notes;
            grid.conditional = layout.conditional;
            grid.page = layout.page;
            grid.protected_ranges = layout.protected_ranges;
            grid.data_tables = layout.data_tables;
            grid.advanced_filter = layout.advanced_filter;
            grid.sort_state = layout.sort_state;
            grid.ignored_errors = layout.ignored_errors;
            grid.custom_views = layout.custom_views;
            grid.watches = layout.watches;
            grid.scenarios = layout.scenarios;
        }
        self.restore_drawings(drawings);
        self.restore_sparklines(sparklines);
        self.restore_pivots(pivots);
        // The copies put back join their runs together. Those on other
        // sheets (formulas reading this one) leave theirs one by one.
        let back: FastSet<CellRef> = before
            .iter()
            .filter(|(addr, _)| addr.sheet == sheet)
            .map(|(addr, _)| addr.at)
            .collect();
        self.leave_runs_where(sheet, |at| back.contains(&at));
        let mut rejoin = Vec::new();
        // With calculation off, a formula comes back with the result it
        // showed: what it reads may not be computed yet.
        let mut results = Vec::new();
        for (addr, cell) in before {
            if let Content::Copy(c) = &cell.content {
                rejoin.push((addr, c.tree.clone(), c.offset));
            }
            if !self.settings.automatic
                && let Some(f) = cell.formula()
            {
                results.push((addr, f.value().clone()));
            }
            self.put_cell(addr, cell, false);
            touched.push(addr);
        }
        self.join_runs(rejoin);
        if !self.names.is_empty() {
            touched.extend(self.relink_name_users());
        }
        if self.tables.iter().any(|t| t.sheet == sheet) {
            touched.extend(self.relink_structured());
        }
        self.recalculate(&touched);
        // One may have waited to be calculated when it went.
        self.calc.wait_for(results.iter().map(|(addr, _)| *addr));
        for (addr, value) in results {
            // A spill's results are its anchor's to fill.
            if self.calc.spills.active_area(addr).is_none() {
                self.set_result(addr, value);
            }
        }
        (sheet, edits)
    }

    /// Moves the cells, references and layout of `sheet` for `edit`, without
    /// recalculating. Returns the cells it deleted or rewrote, as they were
    /// and where they were, and every cell that needs recalculating.
    fn shift_lines(
        &mut self,
        sheet: SheetId,
        edits: &[LineEdit],
    ) -> (Vec<(Addr, Cell)>, Vec<Addr>) {
        match edits {
            [edit] => self.shift_lines_as(sheet, edits, edit),
            _ => {
                let runs = LineRuns::new(edits).expect("edits made as one");
                self.shift_lines_as(sheet, edits, &runs)
            }
        }
    }

    /// [`Book::shift_lines`], `moves` being what `edits` do together.
    fn shift_lines_as(
        &mut self,
        sheet: SheetId,
        edits: &[LineEdit],
        moves: &impl LinesMap,
    ) -> (Vec<(Addr, Cell)>, Vec<Addr>) {
        let (axis, first) = (moves.axis(), moves.first());
        let readers = self.formulas_reading(sheet);
        let mut rewrites: FastMap<Addr, String> = FastMap::default();
        for &addr in &readers {
            let cell = self.cell(addr).expect("formula cells exist");
            // References that all end before the edit read the same cells
            // afterwards, in the same words.
            let reaches = cell.formula().is_some_and(|f| {
                f.deps(addr.sheet)
                    .iter()
                    .any(|(s, r)| *s == sheet && axis.of(r.start).max(axis.of(r.end)) >= first)
            });
            if !reaches {
                continue;
            }
            let input = cell.input();
            let src = input.strip_prefix('=').unwrap_or(&input);
            let on_edited_sheet = |name: Option<&str>| match name {
                None => addr.sheet == sheet,
                Some(name) => self.sheet_by_name(name) == Some(sheet),
            };
            let text = formula::follow_lines(src, moves, &on_edited_sheet);
            if text != src {
                rewrites.insert(addr, format!("={text}"));
            }
        }
        for edit in edits {
            self.shift_conditional(sheet, edit);
        }
        let kept = self.kept_after_lines(sheet, moves);

        if let Some(grid) = self.grid_mut(sheet) {
            grid.formats = std::mem::take(&mut grid.formats)
                .into_iter()
                .filter_map(|(range, f)| Some((moves.range(range)?, f)))
                .collect();
            grid.cell_formats = std::mem::take(&mut grid.cell_formats)
                .into_iter()
                .filter_map(|(at, f)| Some((moves.cell(at)?, f)))
                .collect();
            grid.styles = std::mem::take(&mut grid.styles)
                .into_iter()
                .filter_map(|(range, p)| Some((moves.range(range)?, p)))
                .collect();
            grid.cell_styles = std::mem::take(&mut *grid.cell_styles)
                .into_iter()
                .filter_map(|(at, s)| Some((moves.cell(at)?, s)))
                .collect::<HashMap<_, _>>()
                .into();
            match axis {
                Axis::Cols => {
                    grid.col_widths = std::mem::take(&mut grid.col_widths)
                        .into_iter()
                        .filter_map(|(col, w)| Some((moves.line(col)?, w)))
                        .collect();
                }
                Axis::Rows => {
                    grid.row_heights = std::mem::take(&mut grid.row_heights)
                        .into_iter()
                        .filter_map(|(row, h)| Some((moves.line(row)?, h)))
                        .collect();
                }
            }
            match edits {
                [edit] => {
                    hidden::shift_lines(grid, edit);
                    outline::shift_lines(grid, edit);
                }
                // Each would go through every group, and a list with
                // subtotals has thousands of both.
                _ => outline::shift_runs(grid, edits, moves),
            }
            for edit in edits {
                data_tables::shift_lines(grid, edit);
                error_check::shift_lines(grid, edit);
                watches::shift_lines(grid, edit);
                scenarios::shift_lines(grid, edit);
                advanced_filter::shift_lines(grid, edit);
                filter::shift_lines(grid, edit);
                merges::shift_lines(grid, edit);
                links::shift_lines(grid, edit);
                notes::shift_lines(grid, edit);
                drawings::shift_lines(grid, edit);
                styles::shift_line_styles(grid, edit);
                print::shift_lines(grid, edit);
                custom_views::shift_lines(grid, edit);
                grid.protected_ranges = std::mem::take(&mut grid.protected_ranges)
                    .iter()
                    .filter_map(|r| r.after(edit))
                    .collect();
            }
        }

        // Cells move as they are, whole rows at a time; formulas that move
        // or whose text changes are unlinked first and relinked where they
        // land, the latter rewritten in place.
        let moved = |addr: &Addr| addr.sheet == sheet && axis.of(addr.at) >= first;
        // A cell moving in or out of a spill's way changes it; without
        // spills on the sheet, every formula reading a moving cell is among
        // `readers` already.
        let spills_here = self.calc.spills.anchors_on(sheet).next().is_some();
        // Copies are relinked through their runs, not their references.
        type Deps = Vec<(SheetId, CellRange)>;
        let mut moving: Vec<(CellRef, Option<Deps>)> = Vec::new();
        let mut values: Vec<CellRef> = Vec::new();
        if let Some(grid) = self.grid(sheet) {
            for (at, cell) in grid.cells.range(lines_from(axis, first)) {
                match cell.formula() {
                    Some(f) => moving.push((at, f.linked().map(<[_]>::to_vec))),
                    None if spills_here => values.push(at),
                    None => {}
                }
            }
        }
        let mut in_place: Vec<Addr> = rewrites.keys().filter(|a| !moved(a)).copied().collect();
        in_place.sort_unstable();
        self.keep_arrays(sheet, &in_place, moves);
        // The copies that move leave their runs together.
        self.leave_runs_where(sheet, |at| axis.of(at) >= first);
        for &addr in &in_place {
            match self
                .cell(addr)
                .and_then(Cell::formula)
                .map(FormulaOf::linked)
            {
                Some(Some(deps)) => {
                    let deps = deps.to_vec();
                    self.unlink(addr, &deps);
                }
                Some(None) => self.leave_run(addr),
                None => {}
            }
            self.calc.forget(addr);
            self.calc.spills.vacated(addr);
        }
        for (at, deps) in &moving {
            let addr = Addr { sheet, at: *at };
            match deps {
                Some(deps) => self.unlink(addr, deps),
                None => self.leave_run(addr),
            }
            self.calc.forget(addr);
        }
        if spills_here {
            for at in moving.iter().map(|(at, _)| at).chain(&values) {
                self.calc.spills.vacated(Addr { sheet, at: *at });
            }
        }
        // Rows and columns move whole, not cell by cell through `take`,
        // so what lookups know of the sheet goes at once.
        self.lookups.invalidate_sheet(sheet);
        let deleted = self
            .grid_mut(sheet)
            .map(|g| g.cells.shift(moves))
            .unwrap_or_default();
        let mut before: Vec<(Addr, Cell)> = deleted
            .into_iter()
            .map(|(at, cell)| (Addr { sheet, at }, cell))
            .collect();
        // Kept formulas are not linked: they move with their cells, and
        // their text is rewritten where they land.
        for (from, rewritten) in kept {
            let to = match from.sheet == sheet {
                true => moves.cell(from.at),
                false => Some(from.at),
            };
            let Some(at) = to else {
                continue;
            };
            if let Some(old) = self.replace_kept(
                Addr {
                    sheet: from.sheet,
                    at,
                },
                rewritten,
            ) {
                before.push((from, old));
            }
        }

        // Readers left in place still read cells that moved or went away.
        let mut touched: Vec<Addr> = readers
            .iter()
            .filter(|a| !moved(a) && !rewrites.contains_key(*a))
            .copied()
            .collect();
        let mut rewritten = Vec::with_capacity(rewrites.len());
        let mut rejoin = Vec::new();
        for (at, deps) in moving {
            let from = Addr { sheet, at };
            let Some(to) = moves.cell(at) else {
                continue;
            };
            let to = Addr { sheet, at: to };
            match (rewrites.remove(&from), deps) {
                (Some(input), _) => {
                    if let Some(old) = self.rewrite_formula(to, input) {
                        before.push((from, old));
                    }
                    rewritten.push(to);
                }
                (None, Some(deps)) => self.link(to, &deps),
                (None, None) => {
                    if let Some(Content::Copy(c)) = self.cell(to).map(|c| &c.content) {
                        rejoin.push((to, c.tree.clone(), c.offset));
                    }
                }
            }
            touched.push(to);
        }
        for addr in in_place {
            let input = rewrites.remove(&addr).expect("listed above");
            if let Some(old) = self.rewrite_formula(addr, input) {
                before.push((addr, old));
            }
            rewritten.push(addr);
            touched.push(addr);
        }
        self.join_runs(rejoin);
        // With every formula linked again, by what it reads for those
        // rewritten, rewritten copies share again.
        rewritten.sort_unstable();
        for &addr in &rewritten {
            if let Some(Content::Formula(f)) = self.cell(addr).map(|c| &c.content) {
                let deps = f.deps.clone();
                self.link(addr, &deps);
            }
        }
        let mut shared = Vec::new();
        for addr in rewritten {
            if let Some(copy) = self.share_if_copy(addr) {
                shared.push(copy);
            }
        }
        self.join_runs(shared);
        touched.extend(
            values
                .into_iter()
                .filter_map(|at| moves.cell(at))
                .map(|at| Addr { sheet, at }),
        );
        (before, touched)
    }

    /// Replaces an unlinked formula with `input` where it is, leaving the
    /// new one unlinked, and returns the cell as it was. Its references
    /// moved, not what it computes, so it keeps the format it had, and the
    /// block it fills.
    fn rewrite_formula(&mut self, addr: Addr, input: String) -> Option<Cell> {
        let old = self.cell(addr)?;
        let implicit = old.implicit.clone();
        let fixed = old.formula().and_then(FormulaOf::fixed);
        let quoted = old.quoted;
        // Not shared yet: its neighbours may be unlinked while their lines
        // move (see `Book::share_if_copy`).
        let (mut content, _) = self.lenient_content(&input)?;
        self.earlier.give(StoredValue {
            sheet: addr.sheet,
            at: addr.at,
            value: self.cell(addr)?.value().clone(),
            block: None,
        });
        if let Content::Formula(f) = &mut content {
            f.fixed = fixed;
            f.deps = self.dependencies(addr.sheet, Some(addr.at), &f.expr);
        }
        let cell = self.cell_mut(addr)?;
        Some(std::mem::replace(
            cell,
            Cell {
                text: input.into(),
                content,
                implicit,
                quoted,
            },
        ))
    }

    // ---- Dependency graph ------------------------------------------------

    /// Removes a cell and its formula's dependency links, without recalculating.
    fn remove(&mut self, addr: Addr) {
        self.take(addr);
    }

    /// Removes a cell, unlinking its formula, and returns it.
    ///
    /// Every change to what a cell holds comes through here (writing one
    /// takes out what was there first), so this is where lookup indexes
    /// over the cell go, whether or not it held anything.
    fn take(&mut self, addr: Addr) -> Option<Cell> {
        self.lookups.invalidate(addr.sheet, addr.at);
        let cell = self.grid_mut(addr.sheet)?.cells.remove(&addr.at)?;
        if let Some(f) = cell.formula() {
            match f.linked() {
                Some(deps) => self.unlink(addr, deps),
                None => self.leave_run(addr),
            }
            self.calc.forget(addr);
            // Its spill, if it had one, is gone.
            self.forget_spilled_lookups();
        }
        // A spill this cell was in the way of may have room now.
        self.calc.spills.vacated(addr);
        Some(cell)
    }

    /// Drops the lookup indexes over cells whose spilled values changed.
    fn forget_spilled_lookups(&mut self) {
        for (sheet, range) in self.calc.spills.take_changed() {
            self.lookups.invalidate_range(sheet, range);
        }
    }

    /// Stores a cell as it is, linking its formula, without recalculating.
    fn put(&mut self, addr: Addr, cell: Cell) {
        self.put_cell(addr, cell, true);
    }

    /// [`Book::put`], leaving a copy out of the runs unless `join`.
    fn put_cell(&mut self, addr: Addr, cell: Cell, join: bool) {
        self.remove(addr);
        match &cell.content {
            Content::Formula(f) => {
                let deps = f.deps.clone();
                self.link(addr, &deps);
            }
            // Linked by what it reads, whether or not runs are joined.
            Content::Copy(c) if c.deps.is_some() => {
                let deps = c.deps.clone().expect("checked");
                self.link(addr, &deps);
            }
            Content::Copy(c) if join => self.join_run(addr, &c.tree, c.offset),
            Content::Kept(_) => self.has_kept = true,
            _ => {}
        }
        if let Some(grid) = self.grid_mut(addr.sheet) {
            grid.cells.insert(addr.at, cell);
        }
    }

    fn link(&mut self, formula: Addr, deps: &[(SheetId, CellRange)]) {
        for (sheet, range) in deps {
            self.dependents.insert(*sheet, *range, formula);
        }
    }

    fn unlink(&mut self, formula: Addr, deps: &[(SheetId, CellRange)]) {
        for (sheet, range) in deps {
            self.dependents.remove(*sheet, *range, formula);
        }
    }

    /// Formula cells that read `addr` directly, sorted.
    fn dependents_of(&self, addr: Addr) -> Vec<Addr> {
        let mut out = Vec::new();
        self.dependents.readers_of(addr, &mut out);
        self.expand_runs(addr, &mut out);
        self.calc.readers_of(addr, &mut out);
        out.sort_unstable();
        out.dedup();
        out
    }
}

impl CellSource for Book {
    fn value(&self, sheet: SheetId, at: CellRef) -> Option<&CellValue> {
        self.get(sheet, at)
    }

    fn date_system(&self) -> DateSystem {
        self.date_system
    }

    fn for_each_cell(
        &self,
        sheet: SheetId,
        range: CellRange,
        f: &mut dyn FnMut(CellRef, &CellValue),
    ) {
        self.for_each_shown(sheet, range, f);
    }

    fn lookup_cache(&self) -> Option<&formula::LookupCache> {
        // Until spills that changed have dropped the indexes over them,
        // ranges are searched cell by cell.
        (!self.calc.spills.has_changed()).then_some(&self.lookups)
    }

    fn name(
        &self,
        sheet: SheetId,
        name: &str,
        origin: Option<CellRef>,
    ) -> Option<std::borrow::Cow<'_, Expr>> {
        self.name_expr_at(sheet, name, origin)
    }

    fn sheet_by_name(&self, name: &str) -> Option<SheetId> {
        self.worksheet_by_name(name)
    }

    fn tab_by_name(&self, name: &str) -> Option<SheetId> {
        Book::sheet_by_name(self, name)
    }

    fn is_formula(&self, sheet: SheetId, at: CellRef) -> bool {
        Book::is_formula(self, sheet, at)
    }

    fn pivot_tables(&self) -> &[PivotTable] {
        &self.pivots
    }

    fn pivot_worked(&self, index: usize) -> Option<PivotOutput> {
        self.pivot_output(index).ok()
    }

    fn spill_range(&self, sheet: SheetId, at: CellRef) -> Option<CellRange> {
        let addr = Addr { sheet, at };
        self.calc.spills.active_area(addr).or_else(|| {
            // A formula kept from a file covers the cells it spilled into
            // there, whose values are kept with it.
            let kept = self.cell(addr)?.kept()?;
            kept.array.filter(|_| kept.dynamic)
        })
    }

    fn sheets_between(&self, first: SheetId, last: SheetId) -> Vec<SheetId> {
        Book::sheets_between(self, first, last)
    }

    fn formula_text(&self, sheet: SheetId, at: CellRef) -> Option<String> {
        let cell = self.cell(Addr { sheet, at })?;
        match &cell.content {
            Content::Formula(_) | Content::Copy(_) | Content::Kept(_) => {
                Some(cell.input().into_owned())
            }
            Content::Value(_) | Content::Rich(_) => None,
        }
    }

    fn sheet_index(&self, sheet: SheetId) -> Option<u32> {
        Book::sheet_index(self, sheet).map(|i| i as u32 + 1)
    }

    fn sheet_count(&self) -> u32 {
        self.sheets.len() as u32
    }

    fn is_row_hidden(&self, sheet: SheetId, row: u32) -> bool {
        Book::is_row_hidden(self, sheet, row)
    }

    fn number_format_code(&self, sheet: SheetId, at: CellRef) -> Option<String> {
        self.format_at(sheet, at).map(|f| f.code().to_owned())
    }

    fn h_align(&self, sheet: SheetId, at: CellRef) -> crate::style::HAlign {
        self.style_at(sheet, at).h_align
    }

    fn is_unlocked(&self, sheet: SheetId, at: CellRef) -> bool {
        self.style_at(sheet, at).unlocked
    }

    fn col_width(&self, sheet: SheetId, col: u32) -> Option<f32> {
        Book::col_width(self, sheet, col)
    }

    fn sheet_name(&self, sheet: SheetId) -> Option<String> {
        self.contains_sheet(sheet)
            .then(|| Book::sheet_name(self, sheet).to_owned())
    }

    fn calc_automatic(&self) -> bool {
        self.settings.automatic
    }

    fn external_sheet(&self, book: &str, sheet: &str) -> Option<&ExternalSheet> {
        Book::external_sheet(self, book, sheet)
    }

    fn external_name(&self, book: &str, name: &str) -> Option<ExternalTarget> {
        Book::external_name(self, book, name)
    }

    fn table_range(
        &self,
        sref: &formula::StructuredRef,
        sheet: SheetId,
        origin: Option<CellRef>,
    ) -> std::result::Result<(SheetId, CellRange), crate::CellError> {
        self.resolve_structured(sref, sheet, origin)
    }
}

fn area(range: &CellRange) -> u64 {
    u64::from(range.rows()) * u64::from(range.cols())
}

/// Every cell from row (or column) `start` of the sheet onwards.
fn lines_from(axis: Axis, start: u32) -> CellRange {
    let last = CellRef::new(MAX_ROWS - 1, MAX_COLS - 1);
    match axis {
        Axis::Rows => CellRange::new(CellRef::new(start, 0), last),
        Axis::Cols => CellRange::new(CellRef::new(0, start), last),
    }
}

/// Every coordinate of `range`, row by row.
fn cells_of(range: &CellRange) -> impl Iterator<Item = CellRef> {
    let r = *range;
    (r.start.row..=r.end.row)
        .flat_map(move |row| (r.start.col..=r.end.col).map(move |col| CellRef::new(row, col)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: SheetId = SheetId(0);

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn book(inputs: &[(&str, &str)]) -> Book {
        let mut book = Book::new();
        for (cell, input) in inputs {
            book.set_input(S, at(cell), input).unwrap();
        }
        book
    }

    fn show(book: &Book, cell: &str) -> String {
        book.display(S, at(cell)).unwrap_or_default()
    }

    #[test]
    fn set_and_clear() {
        let mut book = Book::new();
        let a1 = at("A1");
        book.set_input(S, a1, "3.5").unwrap();
        assert_eq!(book.get(S, a1), Some(&CellValue::Number(3.5)));
        assert_eq!(book.input(S, a1).as_deref(), Some("3.5"));
        book.set_input(S, a1, "").unwrap();
        assert!(book.is_empty());
    }

    #[test]
    fn keeps_raw_input() {
        let book = book(&[("A1", "3.50"), ("B1", "=A1*2")]);
        assert_eq!(book.input(S, at("A1")).as_deref(), Some("3.50"));
        assert_eq!(book.input(S, at("B1")).as_deref(), Some("=A1*2"));
        assert!(book.is_formula(S, at("B1")));
        assert_eq!(show(&book, "B1"), "7");
    }

    #[test]
    fn syntax_error_leaves_cell_untouched() {
        let mut book = book(&[("A1", "5")]);
        let err = book.set_input(S, at("A1"), "=1+").unwrap_err();
        assert_eq!(err.message, "Formula is incomplete");
        assert_eq!(show(&book, "A1"), "5");
    }

    #[test]
    fn apply_batches_and_returns_previous_inputs() {
        let mut book = book(&[("A1", "1"), ("B1", "=A1+A2")]);
        let edits = vec![
            (S, at("A1"), "5".to_owned()),
            (S, at("A2"), "=1+".to_owned()), // invalid formula: kept as text
            (S, at("A1"), "7".to_owned()),
        ];
        let previous = book.apply(&edits);
        assert_eq!(show(&book, "A2"), "=1+");
        assert_eq!(show(&book, "B1"), "#VALUE!");
        // Undoing restores the original values, even for repeated cells.
        book.apply_inputs(&previous);
        assert_eq!(book.input(S, at("A1")).as_deref(), Some("1"));
        assert_eq!(book.input(S, at("A2")), None);
        assert_eq!(show(&book, "B1"), "1");
        let inputs = book.inputs_in(S, CellRange::new(at("A1"), at("B9")));
        let inputs: Vec<(CellRef, &str)> = inputs.iter().map(|(at, i)| (*at, &**i)).collect();
        assert_eq!(inputs, [(at("A1"), "1"), (at("B1"), "=A1+A2")]);
    }

    #[test]
    fn used_range_spans_from_a1() {
        assert_eq!(Book::new().used_range(S), None);
        let book = book(&[("C2", "x"), ("B5", "y")]);
        assert_eq!(book.used_range(S).unwrap().to_string(), "A1:C5");
    }

    #[test]
    fn a_deleted_format_leaves_its_cells_general_on_every_sheet() {
        let mut book = Book::new();
        let one = book.first_sheet();
        let two = book.add_sheet(None, None).unwrap();
        let (a1, b2) = (CellRef::new(0, 0), CellRef::new(1, 1));
        let (kg, cm) = (NumberFormat::new("0 \"kg\""), NumberFormat::new("0 \"cm\""));
        book.set_format(one, CellRange::new(a1, b2), kg.clone());
        book.set_format(two, CellRange::new(b2, b2), cm.clone());
        book.set_cell_format(two, a1, Some(kg.clone()));
        let (kg, cm) = (kg.code().to_owned(), cm.code().to_owned());
        assert_eq!(book.used_format_codes(), [kg.clone(), cm.clone()]);
        let was = book.delete_formats(std::slice::from_ref(&kg));
        assert_eq!(book.used_format_codes(), std::slice::from_ref(&cm));
        assert!(book.format_at(one, a1).is_none() && book.format_at(two, a1).is_none());
        let now = book.swap_sheet_formats(was);
        assert_eq!(book.used_format_codes(), [kg, cm.clone()]);
        book.swap_sheet_formats(now);
        assert_eq!(book.used_format_codes(), [cm]);
    }

    #[test]
    fn typed_and_applied_formats() {
        let mut book = book(&[
            ("A1", "2026-11-07"),
            ("A2", "=A1+7"),
            ("A3", "=A2-A1"),
            ("B1", "12.5%"),
            ("B2", "0.5"),
            ("C1", "$1,200"),
            ("C2", "=SUM(C1:C1)*2"),
            ("C3", "=SUM(C1:C1)"),
        ]);
        assert_eq!(show(&book, "A1"), "11/7/2026");
        assert_eq!(show(&book, "A2"), "11/14/2026");
        assert_eq!(show(&book, "A3"), "7");
        assert_eq!(show(&book, "B1"), "12.50%");
        assert_eq!(show(&book, "C2"), "$2,400 ", "money by a number is money");
        assert_eq!(show(&book, "C3"), "$1,200 ");

        // Applied formats cover empty cells and beat typed ones, and later
        // layers win; General removes the typed format.
        let column_b = CellRange::new(at("B1"), at("B1048576"));
        book.set_format(S, column_b, NumberFormat::new("0.0"));
        assert_eq!(show(&book, "B2"), "0.5");
        assert_eq!(show(&book, "B1"), "0.1");
        book.set_format(S, CellRange::single(at("B1")), NumberFormat::general());
        assert_eq!(show(&book, "B1"), "0.125");
        book.set_input(S, at("B9"), "2").unwrap();
        assert_eq!(show(&book, "B9"), "2.0");
        // A layer covering an older one replaces it.
        book.set_format(S, column_b, NumberFormat::new("0%"));
        assert_eq!(book.format_layers(S).len(), 1);
    }

    /// The values Excel computed for the same cells, from the 1904 fixture
    /// in zcel_io's corpus.
    #[test]
    fn the_1904_date_system_moves_every_date_by_four_years() {
        let mut b = book(&[("B2", "44871")]);
        let s = b.first_sheet();
        b.set_format(
            s,
            CellRange::single(at("B2")),
            NumberFormat::new("yyyy-mm-dd"),
        );
        assert_eq!(b.display(s, at("B2")).as_deref(), Some("2022-11-06"));
        b.set_date_system(DateSystem::From1904);
        assert_eq!(b.date_system(), DateSystem::From1904);
        assert_eq!(b.display(s, at("B2")).as_deref(), Some("2026-11-07"));
        for (cell, input) in [
            ("B4", "=DATE(2026,11,7)"),
            ("B5", "=YEAR(B2)"),
            ("B6", "=B2+1"),
            ("B8", "=WEEKDAY(B2)"),
            ("B9", "=EDATE(B2,1)"),
            ("B10", "=TEXT(B2,\"dddd d mmmm yyyy\")"),
            ("B11", "=DAY(EOMONTH(B2,0))"),
            ("B12", "=DATEDIF(DATE(2026,1,1),B2,\"d\")"),
            ("B13", "=TODAY()>DATE(2026,1,1)"),
            ("B14", "=WORKDAY(B2,1)"),
            ("B15", "=YEAR(DATEVALUE(\"2026-11-07\"))"),
            ("C1", "2026-11-07"),
        ] {
            b.set_input(s, at(cell), input).unwrap();
        }
        let shown = |cell: &str| b.display(s, at(cell)).unwrap();
        assert_eq!(shown("B4"), "11/7/2026");
        assert_eq!(b.get(s, at("B4")), Some(&CellValue::Number(44871.)));
        assert_eq!(shown("B5"), "2026");
        assert_eq!(shown("B6"), "2026-11-08");
        assert_eq!(shown("B8"), "7", "a Saturday");
        // EDATE and WORKDAY give numbers no format, as in Excel.
        assert_eq!(shown("B9"), "44901");
        assert_eq!(shown("B10"), "Saturday 7 November 2026");
        assert_eq!(shown("B11"), "30");
        assert_eq!(shown("B12"), "310");
        assert_eq!(shown("B13"), "TRUE");
        assert_eq!(shown("B14"), "44873", "the Monday after");
        assert_eq!(shown("B15"), "2026");
        // Typed dates are stored as 1904 serials too.
        assert_eq!(b.get(s, at("C1")), Some(&CellValue::Number(44871.)));
        assert_eq!(shown("C1"), "11/7/2026");
        // Going back recalculates everything in the 1900 system.
        b.set_date_system(DateSystem::From1900);
        assert_eq!(b.display(s, at("B5")).as_deref(), Some("2022"));
        assert_eq!(b.get(s, at("B4")), Some(&CellValue::Number(46333.)));
    }

    /// What was typed as a date is a serial, whose text would be another
    /// one in the other system.
    #[test]
    fn a_typed_date_is_the_same_number_however_the_system_changes() {
        let mut b = book(&[("A1", "3/4/2024"), ("A2", "5")]);
        let serial = |b: &Book, at_: &str| match b.get(S, at(at_)) {
            Some(CellValue::Number(n)) => *n,
            other => panic!("{other:?}"),
        };
        for system in [DateSystem::From1904, DateSystem::From1900] {
            b.set_date_system(system);
            assert_eq!(serial(&b, "A1"), 45355.);
            // Copied, and put back after something else was typed.
            let input = b.input(S, at("A1")).unwrap().into_owned();
            b.set_input(S, at("A3"), &input).unwrap();
            assert_eq!(serial(&b, "A3"), 45355.);
            let before = b.apply(&[(S, at("A1"), "1".to_owned())]);
            b.apply_inputs(&before);
            assert_eq!(serial(&b, "A1"), 45355.);
        }
        assert_eq!(b.display(S, at("A1")).as_deref(), Some("3/4/2024"));
    }

    #[test]
    fn dates_and_times_show_as_such_where_excel_shows_them() {
        let book = book(&[
            ("A1", "2026-01-31"),
            ("A2", "=EDATE(A1, 1)"),
            ("A3", "=EOMONTH(46333, 0)"),
            ("A4", "=TIME(14, 30, 0)"),
            ("A5", "=WEEKDAY(A1)"),
            ("A6", "=DATE(2026, 2, 28)"),
        ]);
        assert_eq!(show(&book, "A2"), "46081");
        assert_eq!(show(&book, "A3"), "46356");
        assert_eq!(show(&book, "A4"), "2:30 PM");
        assert_eq!(show(&book, "A6"), "2/28/2026");
        assert_eq!(show(&book, "A5"), "7", "a weekday is a plain number");
    }

    #[test]
    fn stored_cell_formats_sit_between_applied_and_typed_ones() {
        let mut book = book(&[("A1", "1234.5"), ("A2", "50%")]);
        book.set_cell_format(S, at("A1"), Some(NumberFormat::new("\"$\"#,##0.00")));
        book.set_cell_format(S, at("A2"), Some(NumberFormat::new("0.0%")));
        assert_eq!(show(&book, "A1"), "$1,234.50");
        assert_eq!(show(&book, "A2"), "50.0%", "stored beats typed");
        book.set_format(S, CellRange::single(at("A1")), NumberFormat::general());
        assert_eq!(show(&book, "A1"), "1234.5", "applied beats stored");
    }

    /// Excel leaves every value as it was, on deleting and on undoing it.
    #[test]
    fn undoing_deleted_lines_with_calculation_off_brings_the_results_back() {
        // The order the cells come back in is not the order they read
        // each other in, so a long chain across two sheets.
        let mut book = Book::new();
        let second = book.add_sheet(None, None).unwrap();
        book.set_input(S, at("A1"), "3").unwrap();
        book.set_input(S, at("D1"), "=A1+4").unwrap();
        for row in 2..=30 {
            let input = format!("=D{}+1", row - 1);
            book.set_input(S, at(&format!("D{row}")), &input).unwrap();
            let input = format!("=Sheet1!D{row}*2");
            book.set_input(second, at(&format!("A{row}")), &input)
                .unwrap();
        }
        let mut settings = book.calc_settings();
        settings.automatic = false;
        book.set_calc_settings(settings);
        // A result that waits is shown as it stands.
        book.set_input(S, at("A1"), "100").unwrap();
        let shown = |book: &Book| -> Vec<Option<CellValue>> {
            (1..=30)
                .flat_map(|row| {
                    [
                        book.get(S, at(&format!("D{row}"))).cloned(),
                        book.get(second, at(&format!("A{row}"))).cloned(),
                    ]
                })
                .collect()
        };
        let before = shown(&book);
        assert_eq!(before[0], Some(CellValue::Number(7.)));
        let undo = book.edit_lines(S, LineEdit::delete(Axis::Cols, 3, 1));
        book.undo_lines(undo.unwrap());
        assert_eq!(shown(&book), before);
        book.calculate_now();
        assert_eq!(
            book.get(second, at("A30")),
            Some(&CellValue::Number((104. + 29.) * 2.))
        );
    }

    /// A formula that waits to be calculated waits where it moved to.
    #[test]
    fn a_formula_moved_with_calculation_off_still_waits() {
        for delete in [true, false] {
            let mut book = book(&[("A1", "3"), ("E1", "=A1*3")]);
            let mut settings = book.calc_settings();
            settings.automatic = false;
            book.set_calc_settings(settings);
            book.set_input(S, at("A1"), "100").unwrap();
            let (edit, moved) = if delete {
                (LineEdit::delete(Axis::Cols, 2, 1), "D1")
            } else {
                (LineEdit::insert(Axis::Cols, 2, 1), "F1")
            };
            let undo = book.edit_lines(S, edit).unwrap();
            let mut there = book.clone();
            there.calculate_now();
            assert_eq!(show(&there, moved), "300", "delete: {delete}");
            book.undo_lines(undo);
            book.calculate_now();
            assert_eq!(show(&book, "E1"), "300", "delete: {delete}, undone");
        }
    }

    #[test]
    fn recalculates_dependents_in_order() {
        // Diamond: D1 reads B1 and C1, which both read A1.
        let mut book = book(&[
            ("D1", "=B1+C1"),
            ("B1", "=A1*10"),
            ("C1", "=A1+1"),
            ("A1", "1"),
        ]);
        assert_eq!(show(&book, "D1"), "12");
        book.set_input(S, at("A1"), "2").unwrap();
        assert_eq!(show(&book, "D1"), "23");
        // Rewriting a formula relinks its dependencies.
        book.set_input(S, at("B1"), "=C1").unwrap();
        book.set_input(S, at("A1"), "0").unwrap();
        assert_eq!(show(&book, "D1"), "2");
    }

    #[test]
    fn ranges_track_changes_inside_them() {
        let mut book = book(&[
            ("A1", "1"),
            ("A2", "2"),
            ("B1", "=SUM(A1:A3)"),
            ("B2", "=SUM(A1:A100000)"),
        ]);
        let both = |b: &Book| (show(b, "B1"), show(b, "B2"));
        assert_eq!(both(&book), ("3".into(), "3".into()));
        book.set_input(S, at("A3"), "4").unwrap();
        book.set_input(S, at("A99999"), "10").unwrap();
        assert_eq!(both(&book), ("7".into(), "17".into()));
        book.clear_range(S, CellRange::new(at("A1"), at("A2")));
        assert_eq!(both(&book), ("4".into(), "14".into()));
        // Removing the wide formula stops tracking its range.
        book.set_input(S, at("B2"), "").unwrap();
        assert_eq!(book.dependents.len(), 1);
    }

    #[test]
    fn cycles_show_zero_and_recover() {
        let mut book = book(&[("A1", "=B1+1"), ("B1", "=A1+1"), ("C1", "=A1")]);
        for cell in ["A1", "B1", "C1"] {
            assert_eq!(show(&book, cell), "0", "{cell}");
        }
        assert_eq!(
            book.circular_references(),
            vec![(S, at("A1")), (S, at("B1"))]
        );
        // Breaking the cycle recalculates everything that was stuck on it.
        book.set_input(S, at("B1"), "5").unwrap();
        assert_eq!(show(&book, "A1"), "6");
        assert_eq!(show(&book, "C1"), "6");
        assert!(book.circular_references().is_empty());

        book.set_input(S, at("D1"), "=D1").unwrap();
        assert_eq!(show(&book, "D1"), "0");
        assert_eq!(book.circular_references(), vec![(S, at("D1"))]);
    }

    #[test]
    fn long_chains_do_not_overflow_the_stack() {
        let mut book = book(&[("A1", "1")]);
        for row in 2..=20_000 {
            let cell = CellRef::new(row - 1, 0);
            book.set_input(S, cell, &format!("=A{}+1", row - 1))
                .unwrap();
        }
        assert_eq!(show(&book, "A20000"), "20000");
        book.set_input(S, at("A1"), "101").unwrap();
        assert_eq!(show(&book, "A20000"), "20100");
    }

    #[test]
    fn clear_range_only_touches_range() {
        let mut book = book(&[("A1", "x"), ("B2", "x"), ("C3", "x")]);
        let range = CellRange::new(at("A1"), at("B2"));
        assert_eq!(book.values_in(S, range).count(), 2);
        book.clear_range(S, range);
        assert_eq!(book.len(S), 1);
        assert!(book.is_occupied(S, at("C3")));
    }

    #[test]
    fn for_each_in_is_row_major_for_any_range_size() {
        let book = book(&[("B2", "d"), ("A2", "c"), ("B1", "b"), ("A1", "a")]);
        for range in [
            CellRange::new(at("A1"), at("B2")),
            CellRange::new(at("A1"), at("Z1000")),
        ] {
            let mut seen = String::new();
            book.for_each_in(S, range, &mut |v| seen += &v.to_string());
            assert_eq!(seen, "abcd");
        }
    }

    #[test]
    fn data_edge_jumps() {
        // Column A: rows 1-3 filled, gap, row 7 filled.
        let book = book(&[("A1", "x"), ("A2", "x"), ("A3", "x"), ("A7", "x")]);
        let jump = |from: &str, dir| book.jump(S, at(from), dir);
        // Inside a run: go to its end.
        assert_eq!(jump("A1", Direction::Down), at("A3"));
        // At the end of a run: go to the next filled cell.
        assert_eq!(jump("A3", Direction::Down), at("A7"));
        // Nothing beyond: go to the sheet edge.
        assert_eq!(jump("A7", Direction::Down), CellRef::new(MAX_ROWS - 1, 0));
        assert_eq!(jump("A7", Direction::Up), at("A3"));
        assert_eq!(jump("A1", Direction::Up), at("A1"));
        // Empty cell on an empty row: go to the right edge.
        assert_eq!(jump("C5", Direction::Right), CellRef::new(4, MAX_COLS - 1));
        assert_eq!(jump("C2", Direction::Left), at("A2"));
    }

    #[test]
    fn formulas_read_and_recalculate_across_sheets() {
        let mut book = Book::new();
        let sales = book.add_sheet(Some("Q1 Sales"), None).unwrap();
        book.set_input(sales, at("A1"), "100").unwrap();
        book.set_input(sales, at("A2"), "50").unwrap();
        book.set_input(S, at("A1"), "='Q1 Sales'!A1*2").unwrap();
        book.set_input(S, at("A2"), "=SUM('q1 sales'!A1:A100)")
            .unwrap();
        assert_eq!(
            (show(&book, "A1"), show(&book, "A2")),
            ("200".into(), "150".into())
        );
        book.set_input(sales, at("A1"), "1").unwrap();
        assert_eq!(
            (show(&book, "A1"), show(&book, "A2")),
            ("2".into(), "51".into())
        );
        // Unqualified references stay on the formula's own sheet.
        book.set_input(sales, at("B1"), "=A1+A2").unwrap();
        assert_eq!(book.display(sales, at("B1")).as_deref(), Some("51"));
        assert_eq!(
            book.set_input(S, at("A3"), "=Nope!A1").unwrap_err().message,
            "There is no sheet named \"Nope\""
        );
    }

    /// Everything visible about a book, to check that undo restores it.
    fn snapshot(book: &Book) -> Vec<String> {
        let mut out = Vec::new();
        for sheet in book.sheet_ids() {
            let grid = book.grid(sheet).unwrap();
            let mut cells: Vec<_> = grid.cells.keys().collect();
            cells.sort_unstable();
            for at in cells {
                let (input, shown) = (book.input(sheet, at), book.display(sheet, at));
                out.push(format!("{sheet:?} {at} {input:?} {shown:?}"));
            }
            out.push(format!("{:?}", grid.formats));
            let mut cell_formats: Vec<_> = grid.cell_formats.iter().collect();
            cell_formats.sort_unstable_by_key(|(at, _)| **at);
            out.push(format!(
                "{cell_formats:?} {:?} {:?}",
                grid.col_widths, grid.row_heights
            ));
        }
        out
    }

    #[test]
    fn inserting_rows_moves_cells_and_references() {
        let mut book = book(&[
            ("A1", "1"),
            ("A2", "2"),
            ("A3", "3"),
            ("B1", "=SUM(A1:A3)"),
            ("B2", "=A3*10"),
            ("B3", "=$A$1+A2"),
        ]);
        let other = book.add_sheet(Some("Other"), None).unwrap();
        book.set_input(other, at("A1"), "=Sheet1!A3+SUM(Sheet1!A1:A3)")
            .unwrap();
        book.set_cell_format(S, at("A3"), Some(NumberFormat::new("0.00")));
        let before = snapshot(&book);

        let undo = book
            .edit_lines(S, LineEdit::insert(Axis::Rows, 1, 2))
            .unwrap();
        assert_eq!(book.input(S, at("A5")).as_deref(), Some("3"));
        assert_eq!(book.input(S, at("B1")).as_deref(), Some("=SUM(A1:A5)"));
        assert_eq!(book.input(S, at("B4")).as_deref(), Some("=A5*10"));
        assert_eq!(book.input(S, at("B5")).as_deref(), Some("=$A$1+A4"));
        assert_eq!(
            book.input(other, at("A1")).as_deref(),
            Some("=Sheet1!A5+SUM(Sheet1!A1:A5)")
        );
        assert_eq!(show(&book, "A5"), "3.00", "stored formats move too");
        assert!(!book.is_occupied(S, at("A2")));

        // The moved cells keep recalculating, through their new positions.
        book.set_input(S, at("A5"), "30").unwrap();
        assert_eq!(show(&book, "B4"), "300");
        assert_eq!(book.display(other, at("A1")).as_deref(), Some("63"));
        book.set_input(S, at("A2"), "100").unwrap();
        assert_eq!(show(&book, "B1"), "133", "the range grew over the new rows");

        book.set_input(S, at("A2"), "").unwrap();
        book.set_input(S, at("A5"), "3").unwrap();
        book.undo_lines(undo);
        assert_eq!(snapshot(&book), before);
    }

    #[test]
    fn deleting_rows_and_columns_leaves_ref_errors_and_undoes_exactly() {
        let mut book = book(&[
            ("A1", "1"),
            ("A2", "2"),
            ("A3", "3"),
            ("A4", "4"),
            ("B1", "=SUM(A1:A4)"),
            ("B2", "=A2*2"),
            ("B4", "=A4+A1"),
            ("C1", "=SUM(A2:A3)"),
            ("D1", "=SUM(A3:A4)"),
        ]);
        book.set_format(
            S,
            CellRange::new(at("A3"), at("A4")),
            NumberFormat::new("0.0"),
        );
        book.set_col_width(S, 2, Some(20.));
        book.set_row_height(S, 0, Some(RowHeight::custom(30.)));
        book.set_row_height(S, 3, Some(RowHeight::fitted(45.)));
        let before = snapshot(&book);

        let undo = book
            .edit_lines(S, LineEdit::delete(Axis::Rows, 1, 2)) // rows 2 and 3
            .unwrap();
        assert_eq!(book.input(S, at("A2")).as_deref(), Some("4"));
        assert_eq!(book.input(S, at("B1")).as_deref(), Some("=SUM(A1:A2)"));
        assert_eq!(show(&book, "B1"), "5");
        assert_eq!(
            book.input(S, at("B2")).as_deref(),
            Some("=A2+A1"),
            "B4 moved up"
        );
        assert_eq!(book.input(S, at("C1")).as_deref(), Some("=SUM(#REF!)"));
        assert_eq!(show(&book, "C1"), "#REF!");
        assert_eq!(book.input(S, at("D1")).as_deref(), Some("=SUM(A2:A2)"));
        assert_eq!(
            show(&book, "A2"),
            "4.0",
            "the format layer shrank with the rows"
        );
        assert_eq!(book.format_layers(S)[0].0.to_string(), "A2");
        assert_eq!(book.len(S), 6);
        assert_eq!(book.row_height(S, 0), Some(RowHeight::custom(30.)));
        assert_eq!(
            book.row_height(S, 1),
            Some(RowHeight::fitted(45.)),
            "moved up"
        );
        assert_eq!(book.row_height(S, 3), None);

        let (sheet, edits) = book.undo_lines(undo);
        assert_eq!(snapshot(&book), before);
        assert_eq!(show(&book, "C1"), "5");

        // Redoing gives the same result as the first time.
        let undo = book.edit_lines(sheet, edits[0]).unwrap();
        assert_eq!(book.input(S, at("D1")).as_deref(), Some("=SUM(A2:A2)"));
        book.undo_lines(undo);

        // Deleting column A breaks everything that read it; widths move left.
        let undo = book
            .edit_lines(S, LineEdit::delete(Axis::Cols, 0, 1))
            .unwrap();
        assert_eq!(book.input(S, at("A1")).as_deref(), Some("=SUM(#REF!)"));
        assert_eq!(book.input(S, at("A4")).as_deref(), Some("=#REF!+#REF!"));
        assert_eq!(book.col_width(S, 1), Some(20.));
        assert_eq!(book.col_width(S, 2), None);
        book.undo_lines(undo);
        assert_eq!(snapshot(&book), before);
    }

    #[test]
    fn row_heights_are_per_sheet_and_follow_inserted_rows() {
        let mut book = book(&[("A1", "1")]);
        let other = book.add_sheet(None, None).unwrap();
        assert_eq!(book.row_height(S, 0), None);
        assert_eq!(book.row_points(S, 0), DEFAULT_ROW_POINTS);
        book.set_default_row_height(S, Some(18.));
        assert_eq!(book.default_row_height(S), 18.);
        assert_eq!(
            book.default_row_height(other),
            DEFAULT_ROW_POINTS,
            "per sheet"
        );
        book.set_row_height(S, 2, Some(RowHeight::custom(30.)));
        assert_eq!(book.row_points(S, 2), 30.);
        assert_eq!(book.row_points(S, 1), 18.);
        assert_eq!(book.row_height(other, 2), None);

        let undo = book
            .edit_lines(S, LineEdit::insert(Axis::Rows, 0, 2))
            .unwrap();
        assert_eq!(book.row_height(S, 4), Some(RowHeight::custom(30.)));
        assert_eq!(book.row_height(S, 2), None);
        assert_eq!(
            book.row_heights_in(S, 0..3).count(),
            0,
            "only rows with a height set are listed"
        );
        assert_eq!(
            book.row_heights_in(S, 0..5).collect::<Vec<_>>(),
            [(4, RowHeight::custom(30.))]
        );
        // Column edits leave row heights alone.
        book.edit_lines(S, LineEdit::insert(Axis::Cols, 0, 1))
            .unwrap();
        assert_eq!(book.row_height(S, 4), Some(RowHeight::custom(30.)));
        book.undo_lines(undo);
        assert_eq!(book.row_height(S, 2), Some(RowHeight::custom(30.)));
        book.set_row_height(S, 2, None);
        assert_eq!(book.row_heights(S).count(), 0);
        book.set_default_row_height(S, Some(DEFAULT_ROW_POINTS));
        assert_eq!(book.default_row_height(S), DEFAULT_ROW_POINTS);
    }

    #[test]
    fn rows_nobody_resized_take_the_default_fonts_height() {
        let mut book = book(&[("A1", "1")]);
        assert_eq!(book.default_font(), crate::DefaultFont::calibri());
        assert!(book.default_font().is_calibri_11());
        let other = book.add_sheet(None, None).unwrap();
        book.set_default_row_height(other, Some(30.));
        book.set_default_font(crate::DefaultFont {
            family: crate::FontFamily::named("Arial"),
            size: crate::FontSize::from_points(10.),
            row_points: 12.75,
        });
        assert!(!book.default_font().is_calibri_11());
        assert_eq!(book.row_points(S, 5), 12.75);
        assert_eq!(book.custom_default_row_height(S), None);
        assert_eq!(book.row_points(other, 5), 30., "a sheet's own default wins");
        book.set_default_row_height(other, Some(12.75));
        assert_eq!(
            book.custom_default_row_height(other),
            None,
            "the font's own height is no custom one"
        );
    }

    #[test]
    fn frozen_panes_move_with_line_edits_and_undo() {
        let mut book = book(&[("A1", "1")]);
        let other = book.add_sheet(None, None).unwrap();
        assert_eq!(book.frozen(S), Frozen::NONE);
        book.set_frozen(S, Frozen::new(2, 1));
        assert_eq!(book.frozen(other), Frozen::NONE, "per sheet");

        let undo = book
            .edit_lines(S, LineEdit::insert(Axis::Rows, 0, 3))
            .unwrap();
        assert_eq!(book.frozen(S), Frozen::new(5, 1), "rows inserted above");
        book.undo_lines(undo);
        assert_eq!(book.frozen(S), Frozen::new(2, 1));

        let undo = book
            .edit_lines(S, LineEdit::delete(Axis::Cols, 0, 4))
            .unwrap();
        assert_eq!(book.frozen(S), Frozen::new(2, 0), "frozen column deleted");
        book.undo_lines(undo);
        assert_eq!(book.frozen(S), Frozen::new(2, 1));

        book.edit_lines(S, LineEdit::insert(Axis::Rows, 2, 1))
            .unwrap();
        assert_eq!(book.frozen(S), Frozen::new(2, 1), "inserted below");
        book.edit_lines(other, LineEdit::insert(Axis::Rows, 0, 1))
            .unwrap();
        assert_eq!(book.frozen(S), Frozen::new(2, 1), "other sheets' edits");
    }

    #[test]
    fn line_edits_that_cannot_happen_are_refused() {
        let mut book = book(&[("A1048576", "x")]);
        let before = snapshot(&book);
        assert_eq!(
            book.edit_lines(S, LineEdit::insert(Axis::Rows, 0, 1))
                .unwrap_err(),
            LinesError::WouldPushOff(Axis::Rows)
        );
        assert_eq!(
            book.edit_lines(S, LineEdit::delete(Axis::Cols, MAX_COLS - 1, 2))
                .unwrap_err(),
            LinesError::OutOfRange
        );
        assert_eq!(snapshot(&book), before);
        // Inserting columns is fine: nothing sits in the last column.
        book.edit_lines(S, LineEdit::insert(Axis::Cols, 0, 3))
            .unwrap();
        assert_eq!(book.input(S, at("D1048576")).as_deref(), Some("x"));
    }

    #[test]
    fn whole_column_ranges_stay_whole() {
        let mut book = book(&[("A5", "5"), ("B1", "=SUM(A1:A1048576)")]);
        book.edit_lines(S, LineEdit::insert(Axis::Rows, 0, 2))
            .unwrap();
        assert_eq!(
            book.input(S, at("B3")).as_deref(),
            Some("=SUM(A1:A1048576)")
        );
        assert_eq!(show(&book, "B3"), "5");
        book.edit_lines(S, LineEdit::delete(Axis::Rows, 0, 1))
            .unwrap();
        assert_eq!(
            book.input(S, at("B2")).as_deref(),
            Some("=SUM(A1:A1048576)")
        );
        book.set_input(S, at("A1"), "1").unwrap();
        assert_eq!(show(&book, "B2"), "6");
    }

    #[test]
    fn renaming_and_removing_sheets() {
        let mut book = Book::new();
        let data = book.add_sheet(None, None).unwrap();
        assert_eq!(book.sheet_name(data), "Sheet2");
        book.set_input(data, at("A1"), "7").unwrap();
        book.set_input(S, at("A1"), "=Sheet2!A1+1").unwrap();

        book.rename_sheet(data, "Inputs 2026").unwrap();
        assert_eq!(
            book.input(S, at("A1")).as_deref(),
            Some("='Inputs 2026'!A1+1")
        );
        assert_eq!(show(&book, "A1"), "8");
        assert_eq!(book.sheet_by_name("inputs 2026"), Some(data));

        for (name, err) in [
            ("", SheetError::EmptyName),
            ("a/b", SheetError::InvalidCharacter('/')),
            ("'quoted", SheetError::InvalidCharacter('\'')),
            ("SHEET1", SheetError::DuplicateName("Sheet1".into())),
            (&"x".repeat(32), SheetError::NameTooLong),
        ] {
            assert_eq!(book.rename_sheet(data, name), Err(err), "{name:?}");
        }
        assert_eq!(
            book.rename_sheet(data, "INPUTS 2026"),
            Ok(()),
            "same sheet, new case"
        );

        let middle = book.add_sheet(None, Some(S)).unwrap();
        assert_eq!(book.sheet_ids(), [S, middle, data]);
        assert_eq!(book.sheet_name(middle), "Sheet3");

        book.remove_sheet(data).unwrap();
        assert_eq!(book.input(S, at("A1")).as_deref(), Some("=#REF!+1"));
        assert_eq!(show(&book, "A1"), "#REF!");
        book.remove_sheet(middle).unwrap();
        assert_eq!(book.remove_sheet(S), Err(SheetError::LastSheet));
    }

    #[test]
    fn a_taken_sheet_goes_back_with_its_cells_and_readers() {
        let mut book = Book::new();
        let data = book.add_sheet(Some("Data"), None).unwrap();
        let last = book.add_sheet(None, None).unwrap();
        book.set_input(data, at("A1"), "7").unwrap();
        book.set_input(data, at("A2"), "=A1*2").unwrap();
        book.set_input(S, at("A1"), "=Data!A2+1").unwrap();
        assert_eq!(show(&book, "A1"), "15");

        let removed = book.take_sheet(data).unwrap();
        assert_eq!((removed.id(), removed.name()), (data, "Data"));
        assert_eq!(book.sheet_ids(), [S, last]);
        assert_eq!(book.input(S, at("A1")).as_deref(), Some("=#REF!+1"));

        book.restore_sheet(removed);
        assert_eq!(
            book.sheet_ids(),
            [S, data, last],
            "back in its place, with its id"
        );
        assert_eq!(book.input(data, at("A2")).as_deref(), Some("=A1*2"));
        assert_eq!(book.input(S, at("A1")).as_deref(), Some("=Data!A2+1"));
        assert_eq!(
            show(&book, "A1"),
            "15",
            "recalculated through the restored sheet"
        );
        book.set_input(data, at("A1"), "10").unwrap();
        assert_eq!(show(&book, "A1"), "21", "dependencies link again");
    }

    #[test]
    fn hidden_sheets_keep_their_place_but_not_a_tab() {
        let mut b = Book::new();
        let s1 = b.first_sheet();
        let s2 = b.add_sheet(Some("Data"), None).unwrap();
        assert_eq!(b.set_sheet_visibility(s2, SheetVisibility::Hidden), Ok(()));
        assert_eq!(b.visible_sheet_ids(), vec![s1]);
        assert_eq!(b.sheet_ids(), vec![s1, s2]);
        assert_eq!(b.sheet_visibility(s2), SheetVisibility::Hidden);
        // The last visible sheet can be neither hidden nor deleted.
        assert_eq!(
            b.set_sheet_visibility(s1, SheetVisibility::VeryHidden),
            Err(SheetError::LastSheet)
        );
        assert_eq!(b.remove_sheet(s1), Err(SheetError::LastSheet));
        // Hiding the first sheet makes the next one the one a book opens on.
        b.set_sheet_visibility(s2, SheetVisibility::Visible)
            .unwrap();
        b.set_sheet_visibility(s1, SheetVisibility::Hidden).unwrap();
        assert_eq!(b.first_visible_sheet(), s2);
        assert_eq!(b.remove_sheet(s1), Ok(()));
        assert_eq!(b.sheet_ids(), vec![s2]);
    }

    fn kept(formula: &str, value: CellValue) -> CellInput {
        CellInput::Kept(KeptFormula {
            formula: formula.to_owned(),
            value,
            array: None,
            dynamic: false,
        })
    }

    #[test]
    fn a_kept_formula_shows_its_stored_value_and_feeds_other_formulas() {
        let mut book = book(&[("B1", "=A1*2")]);
        let previous =
            book.apply_inputs(&[(S, at("A1"), kept("A:A B1:B9", CellValue::Number(21.)))]);
        assert_eq!(
            previous,
            vec![(S, at("A1"), CellInput::Typed(String::new()))]
        );
        assert_eq!(book.input(S, at("A1")).as_deref(), Some("=A:A B1:B9"));
        assert_eq!(book.get(S, at("A1")), Some(&CellValue::Number(21.)));
        assert_eq!(book.display(S, at("A1")).as_deref(), Some("21"));
        assert_eq!(book.get(S, at("B1")), Some(&CellValue::Number(42.)));
        assert!(!book.is_formula(S, at("A1")));
        assert_eq!(
            book.kept_formula(S, at("A1")).map(|k| k.formula.as_str()),
            Some("A:A B1:B9")
        );
        // Nothing recalculates it: it is a constant with formula text.
        book.set_input(S, at("B2"), "5").unwrap();
        assert_eq!(book.get(S, at("A1")), Some(&CellValue::Number(21.)));
    }

    #[test]
    fn overwriting_a_kept_formula_undoes_back_to_it() {
        let mut book = Book::new();
        let kept_input = kept("Sheet1:Sheet3!A1", CellValue::Text("x".into()));
        book.apply_inputs(&[(S, at("A1"), kept_input.clone())]);
        let previous = book.apply(&[(S, at("A1"), "7".to_owned())]);
        assert_eq!(previous, vec![(S, at("A1"), kept_input)]);
        assert_eq!(book.get(S, at("A1")), Some(&CellValue::Number(7.)));
        assert!(book.kept_formula(S, at("A1")).is_none());
        let redo = book.apply_inputs(&previous);
        assert_eq!(redo, vec![(S, at("A1"), CellInput::Typed("7".into()))]);
        assert_eq!(
            book.input(S, at("A1")).as_deref(),
            Some("=Sheet1:Sheet3!A1")
        );
        assert_eq!(book.get(S, at("A1")), Some(&CellValue::Text("x".into())));
        // Clearing it undoes the same way.
        let previous = book.apply(&[(S, at("A1"), String::new())]);
        assert!(!book.is_occupied(S, at("A1")));
        book.apply_inputs(&previous);
        assert!(book.kept_formula(S, at("A1")).is_some());
    }

    fn kept_text(book: &Book, sheet: SheetId, cell: &str) -> Option<String> {
        book.kept_formula(sheet, at(cell))
            .map(|k| k.formula.clone())
    }

    #[test]
    fn kept_formulas_follow_renamed_and_deleted_sheets_as_in_excel() {
        let mut book = Book::new();
        let other = book.add_sheet(Some("Other"), None).unwrap();
        let both = kept("SUM(Other!A2:'Other'!B3)", CellValue::Number(2.));
        book.apply_inputs(&[(S, at("C1"), both.clone())]);
        // Excel for Windows: `SUM('New Name'!A2:'New Name'!B3)`.
        book.rename_sheet(other, "New Name").unwrap();
        assert_eq!(
            kept_text(&book, S, "C1").as_deref(),
            Some("SUM('New Name'!A2:'New Name'!B3)")
        );
        assert_eq!(
            book.input(S, at("C1")).as_deref(),
            Some("=SUM('New Name'!A2:'New Name'!B3)")
        );
        assert_eq!(book.get(S, at("C1")), Some(&CellValue::Number(2.)));
        // Deleting the sheet leaves `#REF!` where it was named, and putting
        // it back gives the formula back as it was.
        let removed = book.take_sheet(other).unwrap();
        assert_eq!(
            kept_text(&book, S, "C1").as_deref(),
            Some("SUM(#REF!:#REF!)")
        );
        book.restore_sheet(removed);
        assert_eq!(
            kept_text(&book, S, "C1").as_deref(),
            Some("SUM('New Name'!A2:'New Name'!B3)")
        );
        assert_eq!(book.get(S, at("C1")), Some(&CellValue::Number(2.)));
    }

    #[test]
    fn kept_formulas_follow_inserted_and_deleted_lines_as_in_excel() {
        let mut book = Book::new();
        let other = book.add_sheet(Some("Other"), None).unwrap();
        let block = KeptFormula {
            formula: "A2:B3:C4".to_owned(),
            value: CellValue::Number(1.),
            array: Some(CellRange::new(at("D5"), at("D6"))),
            dynamic: true,
        };
        book.apply_inputs(&[
            (S, at("B1"), kept("SUM(A2:B3:C4)", CellValue::Number(1.))),
            (
                S,
                at("C1"),
                kept("SUM(Other!A2:'Other'!B3)", CellValue::Number(2.)),
            ),
            (
                other,
                at("A1"),
                kept("SUM(Sheet1!A2:Sheet1!B3)", CellValue::Number(3.)),
            ),
            (S, at("D5"), CellInput::Kept(block.clone())),
        ]);
        let before = everything(&book);
        // A row inserted at 2: Excel makes `SUM(A3:B4:C5)` and leaves the
        // references to the other sheet alone.
        let undo = book
            .edit_lines(S, LineEdit::insert(Axis::Rows, 1, 1))
            .unwrap();
        assert_eq!(kept_text(&book, S, "B1").as_deref(), Some("SUM(A3:B4:C5)"));
        assert_eq!(
            kept_text(&book, S, "C1").as_deref(),
            Some("SUM(Other!A2:'Other'!B3)")
        );
        assert_eq!(
            kept_text(&book, other, "A1").as_deref(),
            Some("SUM(Sheet1!A3:Sheet1!B4)")
        );
        assert_eq!(book.get(other, at("A1")), Some(&CellValue::Number(3.)));
        // An array formula moves with its block.
        let moved = book.kept_formula(S, at("D6")).unwrap();
        assert_eq!(moved.formula, "A3:B4:C5");
        assert_eq!(moved.array, Some(CellRange::new(at("D6"), at("D7"))));
        book.undo_lines(undo);
        assert_eq!(everything(&book), before);
        assert_eq!(book.kept_formula(S, at("D5")), Some(&block));

        // Columns too, and a deleted row shrinks the ranges across it and
        // takes the references into it.
        book.edit_lines(S, LineEdit::insert(Axis::Cols, 1, 1))
            .unwrap();
        assert_eq!(kept_text(&book, S, "C1").as_deref(), Some("SUM(A2:C3:D4)"));
        book.edit_lines(S, LineEdit::delete(Axis::Cols, 1, 1))
            .unwrap();
        book.edit_lines(S, LineEdit::delete(Axis::Rows, 2, 1))
            .unwrap();
        assert_eq!(kept_text(&book, S, "B1").as_deref(), Some("SUM(A2:B2:C3)"));
        book.edit_lines(S, LineEdit::delete(Axis::Rows, 2, 1))
            .unwrap();
        assert_eq!(
            kept_text(&book, S, "B1").as_deref(),
            Some("SUM(A2:B2:#REF!)")
        );
    }

    #[test]
    fn a_kept_formula_copied_shifts_its_references_and_waits_for_a_value() {
        let k = KeptFormula {
            formula: "SUM(A2:B3:C4)".to_owned(),
            value: CellValue::Number(6.),
            array: None,
            dynamic: false,
        };
        let copy = k.copied(7, 0);
        assert_eq!(copy.formula, "SUM(A9:B10:C11)");
        assert_eq!(copy.value, CellValue::Error(crate::CellError::NA));
        // With nothing to shift, it computes what the original does.
        let fixed = KeptFormula {
            formula: "SUM($A$2:$B$3:$C$4)".to_owned(),
            ..k.clone()
        };
        assert_eq!(fixed.copied(7, 0), fixed);
        let moved = k.moved("SUM(J10:K11:L12)".to_owned(), 0, 4);
        assert_eq!(moved.value, CellValue::Number(6.));
    }

    #[test]
    fn sorting_moves_a_kept_formula_as_it_is() {
        let mut book = book(&[("A1", "b"), ("A2", "a")]);
        book.apply_inputs(&[(S, at("B1"), kept("A:A", CellValue::Number(1.)))]);
        let range = CellRange::new(at("A1"), at("B2"));
        book.sort(S, range, &[SortKey::ascending(0)]).unwrap();
        assert_eq!(book.input(S, at("A1")).as_deref(), Some("a"));
        assert_eq!(book.input(S, at("B2")).as_deref(), Some("=A:A"));
        assert_eq!(book.get(S, at("B2")), Some(&CellValue::Number(1.)));
        assert!(book.kept_formula(S, at("B2")).is_some());
    }

    /// Every value shown on every sheet, with each cell's input.
    fn everything(book: &Book) -> Vec<String> {
        let mut out = Vec::new();
        for sheet in book.sheet_ids() {
            let Some(used) = book.used_range(sheet) else {
                continue;
            };
            for (at, input) in book.inputs_in(sheet, used) {
                let shown = book.display(sheet, at);
                out.push(format!("{sheet:?} {at} {input:?} {shown:?}"));
            }
        }
        out
    }

    #[test]
    fn incremental_recalculation_matches_recalculating_everything() {
        // A small deterministic generator, so failures repeat.
        let mut state = 0x2545_f491_4f6c_dd1du64;
        let mut next = move |below: u32| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % u64::from(below)) as u32
        };
        let mut book = Book::new();
        let other = book.add_sheet(Some("Other"), None).unwrap();
        let sheets = [S, other];
        let (rows, cols) = (25, 6);
        let mut undo: Option<LinesUndo> = None;
        for step in 0..1_500 {
            let sheet = sheets[next(2) as usize];
            match next(20) {
                0..=13 => {
                    let at = CellRef::new(next(rows), next(cols));
                    // Formulas read only columns to their left, so there
                    // are no cycles, and line edits keep it so.
                    let left = |n: u32| crate::column_name(n % at.col.max(1));
                    let row = |n: u32| n % rows + 1;
                    let input = match (at.col, next(9)) {
                        (0, _) | (_, 0..=2) => next(100).to_string(),
                        (_, 3) => format!("={}{}*2", left(next(9)), row(next(99))),
                        (_, 4) => {
                            let (a, b) = (row(next(99)), row(next(99)));
                            let c = left(next(9));
                            format!("=SUM({c}{}:{c}{})", a.min(b), a.max(b))
                        }
                        (_, 5) => format!("=COUNT({0}:{0})+SUM({0}:{0})", left(next(9))),
                        (_, 6) => format!(
                            "=SUM(A{0}:{1}{0})",
                            row(next(99)),
                            crate::column_name(at.col - 1)
                        ),
                        (_, 7) if sheet == S => format!("=Other!A{}+1", row(next(99))),
                        _ => String::new(),
                    };
                    book.set_input(sheet, at, &input).unwrap();
                    undo = None;
                }
                14 => {
                    let range = CellRange::new(
                        CellRef::new(next(rows), next(cols)),
                        CellRef::new(next(rows), next(cols)),
                    );
                    book.clear_range(sheet, range);
                    undo = None;
                }
                15..=17 => {
                    let axis = if next(3) == 0 { Axis::Cols } else { Axis::Rows };
                    let start = next(if axis == Axis::Rows { rows } else { cols });
                    let count = 1 + next(3);
                    let edit = if next(2) == 0 {
                        LineEdit::insert(axis, start, count)
                    } else {
                        LineEdit::delete(axis, start, count)
                    };
                    undo = book.edit_lines(sheet, edit).ok();
                }
                // Undo only reverses the latest edit exactly.
                _ => {
                    if let Some(u) = undo.take() {
                        book.undo_lines(u);
                    }
                }
            }
            if step % 10 == 0 {
                let mut fresh = book.clone();
                fresh.calculate_all();
                assert_eq!(everything(&book), everything(&fresh), "step {step}");
            }
        }
    }

    #[test]
    fn a_book_stays_send() {
        fn send<T: Send>(_: &T) {}
        send(&Book::new());
    }
}
