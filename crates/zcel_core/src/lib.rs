//! Core spreadsheet engine for zcel.
//!
//! This crate is UI-agnostic: it knows nothing about GPUI and can be tested
//! and benchmarked in isolation.

mod address;
pub mod autocorrect;
pub mod autosum;
mod book;
mod calc_run;
pub mod chart;
pub mod checkbox;
mod collation;
pub mod conditional;
pub mod control;
pub mod delimited;
pub mod diagram;
mod editor;
pub mod entry;
pub mod fill;
mod flash_fill;
pub mod format;
pub mod formula;
mod free_number;
pub mod justify;
mod lines;
pub mod math;
pub mod paint;
mod panes;
pub mod print;
mod properties;
pub mod quick_analysis;
mod range;
pub mod rich;
mod search;
pub mod series;
pub mod shape;
mod sheet_id;
pub mod signature;
mod solver;
pub mod spelling;
pub mod style;
pub mod theme;
pub mod toolpak;
pub mod turned;
pub mod validation;
mod value;

pub use address::{CellRef, Direction, MAX_COLS, MAX_ROWS, ParseCellRefError, column_name};
pub use book::{
    Arrival, AutoFilter, Book, BoxCorner, CarriedSheet, CellInput, ColWidth, ColumnFilter,
    Condition, Criteria, CustomView, DEFAULT_ROW_POINTS, DateGroup, DefinedName, DynamicKind,
    ExternalBook, ExternalBookName, ExternalSheet, ExternalTarget, FilterBounds, FilterList,
    FilterOp, FilterSnapshot, HiddenView, Hyperlink, KeptFormula, LineSet, LineSplit, LinesUndo,
    LinkEdits, LinkSnapshot, LinkTarget, LinkUpdate, LinkUse, Links, Look, LookPart,
    MAX_MERGE_CELLS, Mention, MergeError, NameChoice, NameError, NoButton, Note, NoteBox,
    NoteSnapshot, RemovedSheet, Reply, Rewritten, RowHeight, SavedLooks, SheetCustomView,
    SheetError, SheetFormats, SheetOrigin, SheetView, SheetViewMode, SheetVisibility, SheetsCopied,
    SheetsUndo, SortBy, SortCondition, SortError, SortKey, SortState, SortUndo, StyleEdit, Table,
    TableColumn, TableError, TableStyleInfo, ValidationRule, ValidationSnapshot, ViewsSnapshot,
    compare_values, new_guid,
};
pub use book::{
    CommentMeta, NO_PROVIDER, Person, comment_time_now, comment_time_shown, new_comment_id,
};
pub use book::{
    DEFAULT_PIVOT_STYLE, DEFAULT_TABLE_STYLE, TableStyleError, TableStylesSnapshot,
    builtin_pivot_styles,
};
pub use book::{
    DEFAULT_SLICER_STYLE, MAX_SLICER_COLUMNS, SLICER_BUTTON_HEIGHT, SLICER_SIZE, Slicer,
    SlicerCache, SlicerCross, SlicerItem, SlicerPick, SlicerSource, SlicerTies,
};
pub use book::{
    DEFAULT_TIMELINE_STYLE, TIMELINE_SIZE, Timeline, TimelineCache, TimelineChoice, TimelineLevel,
    TimelineShown, TimelineTies, timeline_days_label,
};
pub use book::{
    FilterColors, FilterScope, Inserted, OFFICE_THEME, ShiftCells, ShiftError, ShownLook,
    TOTALS_FUNCTIONS, TableElement, TableFormat, TableInput, TableLooks, TableRename,
    TableStyleDef, TableStyleKept, TotalsCell, TotalsFunction, Unlist, builtin_table_styles,
    table_cell_look, under_table_look, valid_table_name,
};
pub use book::{PasswordHash, ProtectedRange, SPIN_COUNT, SheetProtection, WorkbookProtection};
pub use book::{
    SLICER_STYLES, SlicerBar, SlicerBox, SlicerButtonLook, SlicerHeader, SlicerLayout, SlicerLook,
    slicer_layout, slicer_look, slicer_marks,
};
pub use book::{
    TIMELINE_STYLES, TimelineBar, TimelineBlock, TimelineLayout, TimelineLook, TimelineSpot,
    timeline_layout, timeline_look, timeline_marks,
};

pub use book::ArgumentValue;
pub use book::CHART_SHEET_SIZE;
pub use book::FileResult;
pub use book::StoredValue;
pub use book::ThemeSnapshot;
pub use book::calc_threads;
pub use book::marked_decorative;
pub use book::picture_place;
pub use book::{AccessIssue, AccessPlace, AccessRule, contrast, readable_colors};
pub use book::{
    AdvancedFilter, AdvancedFilterEdits, AdvancedFilterError, AdvancedFilterOptions,
    AdvancedFilterUndo, CRITERIA_NAME, EXTRACT_NAME,
};
pub use book::{
    Aggregate, BaseItem, CalculatedItem, DataField, DateUnit, FieldGroup, FieldKind, FieldLayout,
    GroupBy, Grouping, PIVOT_ANY, PIVOT_FOLDED, PivotArea, PivotAreaKind, PivotAxis, PivotCompare,
    PivotDetails, PivotDim, PivotDrill, PivotError, PivotField, PivotFormat, PivotFormatKind,
    PivotLabelFilter, PivotLabelTest, PivotLayout, PivotLine, PivotNumFmt, PivotOptions,
    PivotOutput, PivotPart, PivotReference, PivotSnapshot, PivotSort, PivotSortBy, PivotSource,
    PivotStyleInfo, PivotSubtotals, PivotTable, PivotTopOf, PivotValueFilter, PivotValueTest,
    RecommendedPivot, ShowAs, pivot_cell_look, under_pivot_look,
};
pub use book::{
    Anchor, Carried, CarriedPart, CarriedRel, CarriedTarget, Diagram, Drawing, DrawingId,
    DrawingKind, DrawingParts, DrawingSnapshot, Drawings, EMU_PER_PIXEL, Embedded, Follows, Gone,
    LoadedDrawing, Marker, Picture, PictureFormat, Rules,
};
pub use book::{
    AxisBound, EmptyAs, SPARKLINE_STYLES, Sparkline, SparklineColors, SparklineGroup,
    SparklineKind, SparklineRangeError, SparklineSnapshot, SparklineStyle, Sparklines, StyleColor,
    sparkline_layout, theme_palette_tints,
};
pub use book::{BatchError, BatchUndo, SheetEdit};
pub use book::{BookStatistics, SheetStatistics, StatisticLine};
pub use book::{CalcSettings, ConditionalEval, RuleError};
pub use book::{ColumnType, DateFields, TextNumbers, TextSplit, TextToColumns, TextToColumnsError};
pub use book::{CompatFeature, CompatIssue, ExcelVersion};
pub use book::{ConsolidateError, Consolidation};
pub use book::{DataTable, DataTableError, DataTableInput};
pub use book::{DataTableEdit, MakeDataTableError};
pub use book::{Duplicates, DuplicatesError};
pub use book::{ErrorCheck, ErrorCheckOptions, FormulaSteps, IgnoredError, StepPlace};
pub use book::{Excess, ExcessCells, SheetLooks};
pub use book::{ForecastDefaults, ForecastError, ForecastSheet};
pub use book::{GoalSeekError, GoalSought, goal_seek};
pub use book::{InspectItem, NO_ONE, PackageParts};
pub use book::{LabelSides, name_from_label};
pub use book::{MAX_OUTLINE_LEVEL, OutlineError, OutlineGroup, OutlineMark, OutlineUndo};
pub use book::{MAX_SCENARIO_CELLS, Scenario, ScenarioError, Scenarios};
pub use book::{MAX_STYLE_NAME, NamedStyle, StyleGroup, StylePart, StyleParts, StylesSnapshot};
pub use book::{PRINT_AREA_NAME, PRINT_TITLES_NAME};
pub use book::{Pick, Work};
pub use book::{SheetItem, SheetItemKind, SheetItemPlace};
pub use book::{
    SolvedVariable, SolverAnswer, SolverComparison, SolverConstraint, SolverModel,
    SolverModelError, SolverRelation, SolverReport, SolverRun,
};
pub use book::{SpecialCells, SpecialValues};
pub use book::{Subtotal, SubtotalError, SubtotalFunction};
pub use calc_run::CalcRun;
pub use conditional::{
    BarAxis, BarDirection, BarLook, Comparison, ConditionalLook, ConditionalRule, DataBar,
    IconLook, IconSet, IconStyle, IconThreshold, KeptFormat, Rule, ScalePoint, TextMatch,
    Threshold, ThresholdKind, TimePeriod,
};
pub use editor::TextBuffer;
pub use flash_fill::flash_fill;
pub use format::{DateSystem, NumberFormat, Rendered, canonical as canonical_format};
pub use formula::{FormulaError, RefStyle, StructuredRef, TableItems};
pub use free_number::free_number;
pub use lines::{Axis, LineEdit, LinesError};
pub(crate) use lines::{LineRuns, LinesMap};
pub use panes::{Frozen, PaneId, PaneSplit};
pub use properties::{DocProperties, DocProperty};
pub use range::CellRange;
pub use rich::{RichText, RunFont, TextRun, VertAlign};
pub use search::{Found, LookIn, Replacements, Search, SearchOptions, SearchOrder, Within};
pub use sheet_id::SheetId;
pub use solver::{
    Model as SolverTrials, Problem as SolverProblem, RowPrice, Sense, Sensitivity, Solved,
    SolverEngine, SolverGoal, SolverOptions, SolverProgress, SolverResult, Trial as SolverTrial,
    VariablePrice, solve,
};
pub use style::{
    Border, BorderStyle, Borders, CellStyle, Color, DefaultColWidth, DefaultFont, Diagonal,
    FillPattern, FontFamily, FontSize, Gradient, GradientBand, GradientFill, GradientKind, HAlign,
    ReadingOrder, Rotation, Script, Side, StyleName, StylePatch, ThemeFont, Underline, VAlign,
};
pub use theme::{EffectLooks, Theme, ThemeColors, ThemeEffects, ThemeFonts};
pub use validation::{DataValidation, ErrorStyle, ValidationError, ValidationKind, ValidationOp};
pub use value::{CellError, CellPicture, CellValue, format_general};
