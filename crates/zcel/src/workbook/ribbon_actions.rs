//! What the ribbon's content (`crate::ribbon::content`) takes from the
//! workbook's modules, which are private to it: their actions, and the
//! menus they already build for the menu bar, so that a dropdown of the
//! ribbon and a submenu of the bar keep one definition.

use gpui::{Menu, MenuItem};

pub use super::{ClearNotes, FormatAccounting, FormatComma};
use super::{
    FormatCurrency, FormatGeneral, FormatNumber, FormatPercent, FormatScientific, FormatShortDate,
    FormatTime,
};
use crate::state::PivotDesign;

pub use super::access_pane::{AltText, CheckAccessibility};
pub use super::advanced_filter::{AdvancedFilterDialog, ClearFilter, ReapplyFilter};
pub use super::apply_names::ApplyNames;
pub use super::arrange::{
    ArrangeAll, HideWindow, ResetWindowPosition, SynchronousScrolling, UnhideWindow,
    ViewSideBySide, WindowFacts, switch_menu,
};
pub use super::autosum::AutoSum;
pub use super::background::SheetBackground;
pub use super::book_themes::{colors_menu, effects_menu, fonts_menu, themes_menu};
pub use super::break_preview::{ViewNormal, ViewPageBreakPreview};
pub use super::calc::{CalculateNow, CalculateSheet};
pub use super::cell_pictures::{PlaceInCell, insert_menu as insert_picture_menu};
pub use super::cell_styles::CellStyles;
pub use super::chart_design::{MoveChart, SwitchRowColumn, element_menu, layout_menu};
pub use super::chart_parts::{ResetChartPart, part_menu as chart_part_menu};
pub use super::chart_styles::ChartStylesGallery;
pub use super::charts::EditChart;
pub use super::checkboxes::InsertCheckbox;
pub use super::clipboard::PasteSpecialDialog;
pub use super::commands::{
    AutoFitColumnWidth, AutoFitRowHeight, CalcMode, MoveOrCopySheet, NextComment, NextNote,
    PageFacts, PreviousComment, PreviousNote, TogglePrintGridlines, TogglePrintHeadings,
    calculation_menu, fit_menu, margins_menu, orientation_menu, page_orientation_menu, paper_menu,
};
pub use super::consolidate::ConsolidateDialog;
pub use super::copy_picture::{CopyAsPicture, PasteAsLinkedPicture, PasteAsPicture};
pub use super::create_names::CreateFromSelection;
pub use super::custom_views::OpenCustomViews;
pub use super::diagrams::{DesignSmartArt, EditSmartArt, InsertSmartArt};
pub use super::direction::ToggleRightToLeft;
pub use super::drawings::{
    BringToFront, ClearSparklines, ColumnSparklines, LineSparklines, SendToBack, WinLossSparklines,
};
pub use super::duplicates::RemoveDuplicatesDialog;
pub use super::edit_ranges::AllowEditRanges;
pub use super::equation::{
    EquationGallery, EquationLinear, EquationNormalText, EquationProfessional, InsertEquation,
    Which as EquationWhich,
};
pub use super::error_checking::ErrorChecking;
pub use super::evaluate::EvaluateFormula;
pub use super::excel_keys::{DeleteCells, InsertCells};
pub use super::focus_cell::{FocusCell, ToggleFocusCell, focus_cell_menu};
pub use super::forecast_sheet::ForecastSheetDialog;
pub use super::format_cells::{FormatCells, FormatCellsOn, Tab as FormatCellsPage};
pub use super::format_painter::FormatPainter;
pub use super::format_pane::FormatObjectOn;
pub use super::function_dialogs::InsertFunction;
pub use super::header_picture::{FormatHeaderPicture, InsertHeaderPicture};
pub use super::insert_chart::{
    InsertChartDialog, InsertChartOn, Page as ChartPage, combo_items, form_items,
};
pub use super::links::{InsertHyperlink, OpenHyperlink, RemoveHyperlink};
pub use super::merges::MergeAndCenter;
pub use super::names::{DefineName, NameManager};
pub use super::navigation::ToggleNavigation;
pub use super::notes::{
    ConvertToComments, DeleteComment, DeleteNote, EditNote, NewComment, ShowAllNotes, ToggleNote,
};
pub use super::office_clipboard::OfficeClipboard;
pub use super::options::OpenOptions;
pub use super::outline::{
    AutoOutline, ClearOutline, GroupLines, HideDetail, OutlineSettings, ShowDetail, UngroupLines,
};
pub use super::page_layout::{
    GoToFooter, GoToHeader, HEADER_PRESETS, InsertHeaderElement, InsertHeaderFooter,
    SetHeaderPreset, ToggleHeaderOption, ToggleRuler, ViewPageLayout, header_preset_name,
};
pub use super::performance_pane::CheckPerformance;
pub use super::picture_tools::{
    CompressPictures, CropPicture, InsertWordArt, PictureArtisticEffects, PictureColors,
    PictureCorrections, PictureStylesGallery, PictureTransparency, ResetPicture,
    WordArtStylesGallery, border_menu, change_menu, crop_menu,
    effects_menu as picture_effects_menu, reset_menu, text_effects_menu,
};
pub use super::pivot_charts::{
    CollapseChartAxis, ExpandChartAxis, InsertPivotChart, ToggleAllFieldButtons, field_buttons_menu,
};
pub use super::pivot_dialogs::{
    PivotCalculatedField, PivotCalculatedItem, PivotGroup, PivotGroupField, PivotUngroup,
    PivotValueSettings,
};
pub use super::pivot_drill::{
    PivotCollapseField, PivotExpandField, PivotShowDetails, TogglePivotButtons, TogglePivotHeaders,
};
pub use super::pivot_manage::{
    ChangePivotSource, MovePivot, clear_items as pivot_clear_items,
    select_items as pivot_select_items,
};
pub use super::pivot_pages::ShowReportFilterPages;
pub use super::pivot_recommend::RecommendedPivotTables;
pub use super::pivot_styles::{
    PivotStyles, TogglePivotBandedColumns, TogglePivotBandedRows, TogglePivotColumnHeaders,
    TogglePivotRowHeaders,
};
pub use super::pivots::{
    InsertPivotTable, PivotFieldSettings, PivotFields, PivotGetPivotData, PivotOptions,
    RefreshAllPivots, RefreshPivot,
};
pub use super::print::{OpenPageSetup, PageSetupOn, Tab as PageSetupPage};
pub use super::protection::{ProtectSheet, ProtectWorkbook, UnprotectSheet, UnprotectWorkbook};
pub use super::screenshot::screenshot_menu;
pub use super::select_objects::SelectObjects;
pub use super::selection_pane::ToggleSelectionPane;
pub use super::series_dialog::{FillJustify, FillLeft, FillSeries, FillUp, FlashFill};
pub use super::shape_tools::{
    ApplyShapeFill, ApplyShapeOutline, ApplyShapeText, ApplyTextOutline, BringForward,
    ChangeShapeGallery, DrawTextBox, SendBackward, ShapeFillGallery, ShapeStylesGallery,
    ShapeTextGallery, ShapesGallery, TextOutlineGallery, TypeShapeHeight, TypeShapeWidth,
    align_menu, group_menu, inches, outline_menu, rotate_menu,
};
pub use super::sheet_group::FillAcrossWorksheets;
pub use super::signature_line::{InsertSignatureLine, signature_menu};
pub use super::sizes::{ColumnWidthDialog, DefaultWidthDialog, RowHeightDialog};
pub use super::slicers::{
    FilterConnections, InsertSlicer, ReportConnections, SlicerSettingsDialog, SlicerStyles,
    TypeInSlicerBox,
};
pub use super::smartart_design::{
    AddSmartArtBullet, AddSmartArtShape, EditSmartArtShape, SmartArtLayouts, SmartArtStyles,
    add_shape_menu, smartart_colors_menu,
};
pub use super::solver::OpenSolver;
pub use super::sort::SortDialog;
pub use super::sparkline_dialog::SparklineOptions;
pub use super::sparkline_edit::{
    ClearSparklineGroups, EditSingleSparklineData, EditSparklineData, GroupSparklines,
    SetSparklineKind, SparklineStyles, ToggleSparklinePoint, UngroupSparklines,
};
pub use super::special_dialog::{GoToSpecial, SelectSpecial};
pub use super::spelling::CheckSpelling;
pub use super::split::{RemoveSplit, SplitPanes};
pub use super::statistics::WorkbookStatistics;
pub use super::status::ZoomActual;
pub use super::styling::{
    AlignBottom, AlignCenter, AlignLeft, AlignMiddle, AlignRight, AlignTop, BorderBottom,
    ClearFormatting, DecreaseFontSize, DecreaseIndent, FillYellow, FontColorRed, IncreaseFontSize,
    IncreaseIndent, ToggleBold, ToggleDoubleUnderline, ToggleItalic, ToggleLocked, ToggleUnderline,
    ToggleWrap,
};
pub use super::subtotal::SubtotalDialog;
pub use super::symbol::InsertSymbol;
pub use super::tables::{
    ConvertToRange, InsertTable, RenameTable, ResizeTable, TableStyles, ToggleBandedColumns,
    ToggleBandedRows, ToggleFilterButtons, ToggleFirstColumn, ToggleHeaderRow, ToggleLastColumn,
    ToggleTotalRow,
};
pub use super::tabs::{DuplicateSheet, HideSheet, UnhideSheets};
pub use super::task_pane::ShowComments;
pub use super::text_to_columns::TextToColumnsWizard;
pub use super::timelines::{
    InsertTimeline, TimelineStyles, ToggleTimelineHeader, ToggleTimelineLabel, ToggleTimelineLevel,
    ToggleTimelineScrollbar,
};
pub use super::toolpak::DataAnalysis;
pub use super::tracing::{RemoveArrows, TraceDependents, TracePrecedents};
pub use super::validation::{
    CircleInvalidData, ClearValidation, ClearValidationCircles, ValidateData,
};
pub use super::views::{ToggleFormulaBar, ToggleHeadings};
pub use super::watch_window::WatchWindow;
pub use super::windows::NewWindowOnBook;
pub use super::workbook_links::WorkbookLinks;
pub use super::zoom_dialog::{OpenZoom, ZoomToSelection};
pub use crate::state::format_object::FormatPage;
pub use zcel_io::diagrams::Design;

/// The items of the submenu called `name` among `items`.
fn submenu(items: Vec<MenuItem>, name: &str) -> Vec<MenuItem> {
    items
        .into_iter()
        .find_map(|item| match item {
            MenuItem::Submenu(Menu { name: n, items, .. }) if n == name => Some(items),
            _ => None,
        })
        .unwrap_or_default()
}

/// `items` without the separators the menu bar's menus begin with.
fn plain(items: Vec<MenuItem>) -> Vec<MenuItem> {
    items
        .into_iter()
        .filter(|item| !matches!(item, MenuItem::Separator))
        .collect()
}

/// An item for a command zcel lacks: listed where Excel lists it,
/// disabled.
pub fn missing_item(name: &'static str) -> MenuItem {
    MenuItem::Action {
        name: name.into(),
        action: Box::new(gpui::NoAction),
        os_action: None,
        checked: false,
        disabled: true,
    }
}

/// The Font list: the theme's two fonts first, as Excel's Theme Fonts,
/// which give a cell the heading or the body font whatever it becomes.
pub fn font_menu(facts: &crate::ribbon::facts::Facts) -> Vec<MenuItem> {
    let (major, minor) = &facts.theme_fonts;
    let mut items = vec![
        MenuItem::action(
            format!("{major} (Headings)"),
            super::styling::FontThemeHeadings,
        ),
        MenuItem::action(format!("{minor} (Body)"), super::styling::FontThemeBody),
        MenuItem::separator(),
    ];
    items.extend(submenu(super::styling::menu_items(), "Font"));
    items
}

pub fn font_size_menu() -> Vec<MenuItem> {
    submenu(super::styling::menu_items(), "Font Size")
}

pub fn font_color_menu() -> Vec<MenuItem> {
    submenu(super::styling::menu_items(), "Font Color")
}

pub fn fill_color_menu() -> Vec<MenuItem> {
    submenu(super::styling::menu_items(), "Fill Color")
}

pub fn borders_menu() -> Vec<MenuItem> {
    submenu(super::styling::menu_items(), "Borders")
}

pub fn merge_menu() -> Vec<MenuItem> {
    plain(super::merges::menu_items())
}

pub fn paste_menu(f: &crate::ribbon::facts::Facts) -> Vec<MenuItem> {
    let mut items = plain(super::clipboard::menu_items());
    items.push(MenuItem::separator());
    items.push(MenuItem::action("Picture", PasteAsPicture).disabled(!f.cells_to_picture));
    items.push(
        MenuItem::action("Linked Picture", PasteAsLinkedPicture).disabled(!f.cells_to_picture),
    );
    items
}

/// The AutoSum button's list.
pub fn autosum_menu() -> Vec<MenuItem> {
    let mut items = super::autosum::menu_items();
    items.push(MenuItem::separator());
    items.push(MenuItem::action("More Functions\u{2026}", InsertFunction));
    items
}

/// A category's functions, for the Function Library.
pub fn function_menu(category: zcel_core::formula::Category) -> Vec<MenuItem> {
    super::function_dialogs::category_menu(category)
}

/// Use in Formula's list of names.
pub fn use_in_formula_menu(names: &[gpui::SharedString]) -> Vec<MenuItem> {
    super::create_names::use_in_formula_menu(names)
}

pub fn recent_functions_menu() -> Vec<MenuItem> {
    super::function_dialogs::recent_menu()
}

/// The Error Checking button's list.
pub fn error_checking_menu(facts: &crate::ribbon::facts::Facts) -> Vec<MenuItem> {
    super::error_checking::menu_items(&facts.circular)
}

/// The Remove Arrows button's list.
pub fn remove_arrows_menu() -> Vec<MenuItem> {
    super::tracing::menu_items()
}

/// The What-If Analysis button's list.
pub fn what_if_menu() -> Vec<MenuItem> {
    super::what_if::menu_items()
}

pub fn conditional_menu() -> Vec<MenuItem> {
    submenu(super::conditional::menu_items(), "Conditional Formatting")
}

pub fn print_area_menu() -> Vec<MenuItem> {
    submenu(super::print::menu_items(), "Print Area")
}

/// `grouped` is whether sheets are, when Excel greys Reset All Page
/// Breaks and not the others.
pub fn page_breaks_menu(grouped: bool) -> Vec<MenuItem> {
    let items = submenu(super::print::menu_items(), "Page Breaks").into_iter();
    let off = |item: &MenuItem| {
        let MenuItem::Action { action, .. } = item else {
            return false;
        };
        action.partial_eq(&super::print::ResetPageBreaks)
    };
    items
        .map(|item| {
            let off = grouped && off(&item);
            item.disabled(off)
        })
        .collect()
}

/// The Tab Color submenu of a sheet tab's menu.
pub fn tab_color_item() -> MenuItem {
    super::tabs::color_menu()
}

/// The number formats the Number Format box lists.
pub fn number_format_menu() -> Vec<MenuItem> {
    vec![
        MenuItem::action("General", FormatGeneral),
        MenuItem::action("Number", FormatNumber),
        MenuItem::action("Currency", FormatCurrency),
        MenuItem::action("Percent", FormatPercent),
        MenuItem::action("Scientific", FormatScientific),
        MenuItem::action("Short Date", FormatShortDate),
        MenuItem::action("Time", FormatTime),
        MenuItem::separator(),
        MenuItem::action("More Number Formats\u{2026}", FormatCells),
    ]
}

/// The layout commands of the PivotTable Design menu called `menu`
/// ("Report Layout", "Subtotals", "Grand Totals"), those `keep` lets
/// through, each ticked where it is among the choices `on` that hold.
pub fn pivot_design_menu(
    menu: &str,
    on: &[PivotDesign],
    keep: fn(&PivotDesign) -> bool,
) -> Vec<MenuItem> {
    super::pivots::design_menus()
        .into_iter()
        .filter(|(name, _)| *name == menu)
        .flat_map(|(_, commands)| commands)
        .filter(|(_, design)| keep(design))
        .map(|(label, design)| {
            let name = if on.contains(&design) {
                format!("\u{2713} {label}")
            } else {
                format!("    {label}")
            };
            MenuItem::action(name, super::pivots::DesignPivot { design })
        })
        .collect()
}
