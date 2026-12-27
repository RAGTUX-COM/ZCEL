//! The controls Excel greys while sheets are grouped. Read from Excel
//! 365 with `CommandBars.GetEnabledMso` over the controls zcel has, with
//! one sheet selected and then two (the name after each id is Excel's):
//! those enabled with one and disabled with two are here. Controls Excel
//! leaves on in a group (formats, sizes, rows and columns, the sheet
//! commands, names, Find and Replace, the page setup lists, page breaks,
//! the views, Show All Notes, Protect Workbook) are not. Those whose name
//! Excel does not answer to were read off its ribbon through UI
//! Automation.

use std::any::TypeId;

use gpui::{Action, MenuItem};

use super::content::TABS;
use super::facts::Facts;
use super::model::{Control, Kind, Run};

/// The ids of the controls off in a group.
pub const OFF_IN_GROUP: &[&str] = &[
    "home.styles.conditional_formatting", // ConditionalFormattingMenu
    "home.styles.format_as_table",        // FormatAsTableGallery
    "home.editing.sort_filter",           // SortFilterMenu
    "insert.tables.pivottable", // PivotTableSuggestion (PivotTableInsert read off either way)
    "insert.tables.recommended_pivottables", // PivotTableSuggestion
    "insert.tables.table",      // TableInsertExcel
    "insert.illustrations.pictures", // PictureInsertFromFile
    "insert.illustrations.shapes", // ShapesInsertGallery
    "insert.illustrations.smartart", // as the group's others
    "insert.charts.recommended_charts", // ChartInsert, the group's dialog
    "insert.charts.column",     // ChartTypeColumnInsertGallery
    "insert.charts.line",       // ChartTypeLineInsertGallery
    "insert.charts.pie",        // ChartTypePieInsertGallery
    // The other chart galleries, as the three read.
    "insert.charts.hierarchy",
    "insert.charts.statistic",
    "insert.charts.scatter",
    "insert.charts.waterfall",
    "insert.charts.combo",
    "insert.charts.pivotchart",
    "insert.charts.launcher",     // ChartInsert
    "insert.sparklines.line",     // SparklineLineInsert
    "insert.sparklines.column",   // SparklineColumnInsert
    "insert.sparklines.win_loss", // SparklineWinLossInsert
    // Slicer reads off with the PivotTable and table commands it is for.
    "insert.filters.slicer",                      // SlicerInsert
    "insert.filters.timeline",                    // TimelineInsert
    "insert.controls.checkbox",                   // read off the ribbon
    "insert.links.link",                          // HyperlinkInsert
    "insert.comments.comment",                    // InsertNewComment
    "insert.text.text_box",                       // TextBoxInsertExcel
    "insert.text.wordart",                        // WordArtInsertGallery
    "page_layout.page_setup.print_area",          // PrintAreaMenu
    "page_layout.page_setup.background",          // SheetBackground
    "formulas.formula_auditing.trace_precedents", // TracePrecedents
    "formulas.formula_auditing.trace_dependents", // TraceDependents
    "formulas.formula_auditing.remove_arrows",    // TraceRemoveAllArrows
    "formulas.formula_auditing.error_checking",   // ErrorChecking
    "formulas.formula_auditing.evaluate_formula", // FormulaEvaluate
    "data.queries_connections.refresh_all",       // RefreshAllMenu
    "data.sort_filter.sort_a_to_z",               // SortAscendingExcel
    "data.sort_filter.sort_z_to_a",               // SortDescendingExcel
    "data.sort_filter.sort",                      // SortDialog
    "data.sort_filter.filter",                    // Filter
    "data.sort_filter.clear",                     // as those beside it
    "data.sort_filter.reapply",                   // as those beside it
    "data.sort_filter.advanced",                  // AdvancedFilterDialog
    "data.data_tools.text_to_columns",            // ConvertTextToTable
    "data.data_tools.flash_fill",                 // read off the ribbon
    "data.data_tools.remove_duplicates",          // RemoveDuplicates
    "data.data_tools.data_validation",            // DataValidationMenu
    "data.data_tools.consolidate",                // Consolidate
    "data.forecast.what_if_analysis",             // WhatIfAnalysisMenu
    "data.forecast.forecast_sheet",               // read off the ribbon
    "data.analyze.solver",                        // as the What-If Analysis tools
    "data.outline.group",                         // OutlineGroupMenu
    "data.outline.ungroup",                       // OutlineUngroupMenu
    "data.outline.show_detail",                   // as the group's dialog
    "data.outline.hide_detail",                   // as the group's dialog
    "data.outline.launcher",                      // read off the ribbon
    "data.outline.subtotal",                      // OutlineSubtotals
    "data.analyze.data_analysis",                 // as those beside it
    "review.comments.new_comment",                // ReviewNewComment
    "review.comments.previous_comment",           // ReviewPreviousComment
    "review.comments.next_comment",               // ReviewNextComment
    "review.comments.show_comments",              // read off the ribbon
    "review.protect.allow_edit_ranges",           // read off the ribbon
    "review.protect.protect_sheet",               // SheetProtect
    "view.workbook_views.custom_views",           // ViewCustomViews
    // The commands of Insert, on Shape Format again.
    "shape_format.insert_shapes.shapes",   // ShapesInsertGallery
    "shape_format.insert_shapes.text_box", // TextBoxInsertExcel
    // Excel takes the PivotTable tabs away in a group, and what is on
    // them reads off.
    "pivot_analyze.pivottable.pivottable_name", // PivotTableName
    "pivot_analyze.pivottable.options",         // PivotTableOptionsMenu
    "pivot_analyze.active_field.pivotfield_name", // PivotTableFieldSettings
    "pivot_analyze.active_field.field_settings", // PivotTableFieldSettings
    "pivot_analyze.active_field.show_details",  // PivotTableExpandField
    "pivot_analyze.active_field.expand_field",  // PivotTableExpandField
    "pivot_analyze.active_field.collapse_field", // PivotCollapseField
    "pivot_analyze.group.group_selection",      // PivotTableGroupSelection
    "pivot_analyze.group.ungroup",              // as the selection's
    "pivot_analyze.group.group_field",          // PivotTableGroupField
    "pivot_analyze.filter.insert_slicer",       // SlicerInsert
    "pivot_analyze.filter.insert_timeline",     // TimelineInsert
    "pivot_analyze.filter.filter_connections",  // as those beside it
    "pivot_analyze.data.refresh",               // RefreshAllMenu
    "pivot_analyze.data.change_data_source",    // PivotTableChangeDataSource
    "pivot_analyze.actions.clear",              // PivotTableClearMenu
    "pivot_analyze.actions.select",             // PivotTableSelectEntireTable
    "pivot_analyze.actions.move_pivottable",    // PivotTableMove
    "pivot_analyze.calculations.fields_items_sets", // PivotTableFormulasMenu
    "pivot_analyze.tools.pivotchart",           // as the tab's other commands
    "pivot_analyze.tools.recommended_pivottables", // as Insert's
    "pivot_analyze.show.field_list",            // PivotFieldListShowHide
    "pivot_analyze.show.buttons",               // PivotPlusMinusButtonsShowHide
    "pivot_analyze.show.field_headers",         // as the two beside it
    "pivot_design.layout.subtotals",            // PivotTableLayoutSubtotals
    "pivot_design.layout.grand_totals",         // PivotTableLayoutGrandTotals
    "pivot_design.layout.report_layout",        // PivotTableLayoutReportLayout
    "pivot_design.layout.blank_rows",           // PivotTableLayoutBlankRows
    // The style options, as the gallery beside them reads.
    "pivot_design.pivottable_style_options.row_headers",
    "pivot_design.pivottable_style_options.column_headers",
    "pivot_design.pivottable_style_options.banded_rows",
    "pivot_design.pivottable_style_options.banded_columns",
    "pivot_design.pivottable_styles.quick_styles", // PivotTableStylesGallery
];

/// The tabs Excel shows in a group with everything on them greyed.
const TABS_OFF: &[&str] = &["table_design.", "sparkline."];

/// Whether `id` is a control Excel greys in a group.
pub fn off_in_group(id: &str) -> bool {
    OFF_IN_GROUP.contains(&id) || TABS_OFF.iter().any(|tab| id.starts_with(tab))
}

/// The actions `control` runs: its own, and those of its menu, the
/// submenus' included.
fn actions_of(control: &Control, facts: &Facts, into: &mut Vec<Box<dyn Action>>) {
    fn items(list: Vec<MenuItem>, into: &mut Vec<Box<dyn Action>>) {
        for item in list {
            match item {
                MenuItem::Action {
                    action, disabled, ..
                } if !disabled => into.push(action),
                MenuItem::Submenu(menu) => items(menu.items, into),
                _ => {}
            }
        }
    }
    if let Run::Action(build) = control.run {
        into.push(build(facts));
    }
    if let Kind::Split { menu } | Kind::Dropdown { menu } | Kind::Combo { menu, .. } = control.kind
    {
        items(menu(facts), into);
    }
}

/// Every action the ribbon runs, its menus' included, with the id of its
/// control.
#[cfg(test)]
pub fn every_action() -> Vec<(&'static str, Box<dyn Action>)> {
    let facts = Facts::default();
    let mut all = Vec::new();
    for tab in TABS {
        for group in tab.groups {
            for control in group.controls.iter().chain(&group.launcher) {
                let mut own = Vec::new();
                actions_of(control, &facts, &mut own);
                all.extend(own.into_iter().map(|a| (control.id, a)));
            }
        }
    }
    all
}

/// One action of each kind that is refused while sheets are grouped:
/// what the controls of [`OFF_IN_GROUP`] run, less what a control Excel
/// leaves on also runs (a dialog two controls open on different pages
/// stays). `extra` are commands Excel greys inside a menu that stays.
pub fn refused_in_group(extra: Vec<Box<dyn Action>>) -> Vec<Box<dyn Action>> {
    // The menus as they are with nothing refused, a filter to clear
    // among them.
    let facts = Facts {
        can_clear_filter: true,
        can_reapply_filter: true,
        ..Facts::default()
    };
    // What a menu greys in a group it does not leave on.
    let grouped = Facts {
        grouped: true,
        ..facts.clone()
    };
    let (mut off, mut on) = (extra, Vec::new());
    for tab in TABS {
        for group in tab.groups {
            for control in group.controls.iter().chain(&group.launcher) {
                if off_in_group(control.id) {
                    actions_of(control, &facts, &mut off);
                } else {
                    actions_of(control, &grouped, &mut on);
                }
            }
        }
    }
    let kind = |a: &dyn Action| a.as_any().type_id();
    let kept: Vec<TypeId> = on.iter().map(|a| kind(a.as_ref())).collect();
    let mut seen: Vec<TypeId> = Vec::new();
    off.retain(|a| {
        let kind = kind(a.as_ref());
        let new = !kept.contains(&kind) && !seen.contains(&kind);
        if new {
            seen.push(kind);
        }
        new
    });
    off
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ribbon::content;

    #[test]
    fn the_controls_excel_greys_in_a_group_are_zcels_and_go_off() {
        let grouped = Facts {
            grouped: true,
            ..Facts::default()
        };
        for id in OFF_IN_GROUP {
            let control = content::control(id).unwrap_or_else(|| panic!("no control {id}"));
            assert!(!control.state_in(&grouped).enabled, "{id}");
        }
        // The rest are as they were.
        for tab in TABS {
            for group in tab.groups {
                for control in group.controls.iter().chain(&group.launcher) {
                    if !off_in_group(control.id) {
                        assert_eq!(
                            control.state_in(&grouped).enabled,
                            control.state_in(&Facts::default()).enabled,
                            "{}",
                            control.id
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn what_those_controls_run_is_refused_but_not_what_others_run_too() {
        let refused = refused_in_group(Vec::new());
        let names: Vec<&str> = refused.iter().map(|a| a.name()).collect();
        for name in [
            "zcel::SortAscending",
            "zcel::ToggleFilter",
            "zcel::InsertTable",
            "zcel::GoalSeek",
            "zcel::OpenSolver",
            "zcel::FlashFill",
            // On two tabs, off on both.
            "zcel::DrawTextBox",
            "zcel::ShapesGallery",
            "zcel::ProtectSheet",
            // Only Table Design runs these, which Excel greys whole.
            "zcel::InsertPivotTable",
            "zcel::ToggleTotalRow",
            "zcel::ConvertToRange",
        ] {
            assert!(names.contains(&name), "{name} is not among {names:?}");
        }
        for name in ["zcel::ToggleBold", "zcel::FillDown", "zcel::FormatCellsOn"] {
            assert!(!names.contains(&name), "{name}");
        }
        assert!(names.len() > 30, "{names:?}");
    }
}
