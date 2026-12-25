//! The PivotTable Analyze and Design tabs, shown while the active cell
//! is in a PivotTable. Left out of Analyze: OLAP Tools.

use super::*;
use crate::state::PivotDesign;

pub const PIVOT_ANALYZE: Tab = Tab {
    id: "pivot_analyze",
    label: "PivotTable Analyze",
    keytip: "JT",
    context: Some(Context::PivotTable),
    steps: steps::PIVOT_ANALYZE,
    groups: &[
        Group {
            id: "pivot_analyze.pivottable",
            label: "PivotTable",
            keytip: "ZP",
            icon: zcel("pivot_table"),
            controls: &[
                new(
                    "pivot_analyze.pivottable.pivottable_name",
                    "PivotTable Name",
                    "N",
                    Kind::TextField { width: 98. },
                    Icon::None,
                    act!(ra::PivotOptions),
                )
                .with(st::pivot_name)
                .says("The PivotTable's name, changed in its options."),
                split(
                    "pivot_analyze.pivottable.options",
                    "Options",
                    "T",
                    fluent("settings"),
                    act!(ra::PivotOptions),
                    |f| {
                        let mark = if f.pivot_formulas { "✓ " } else { "" };
                        vec![
                            MenuItem::action("Options", ra::PivotOptions),
                            // Greyed without a report filter and on a
                            // protected sheet, as in Excel.
                            MenuItem::action(
                                "Show Report Filter Pages\u{2026}",
                                ra::ShowReportFilterPages,
                            )
                            .disabled(!f.pivot_pages || f.sheet_protected || f.is_final),
                            MenuItem::action(
                                format!("{mark}Generate GetPivotData"),
                                ra::PivotGetPivotData,
                            ),
                        ]
                    },
                )
                .with(st::pivot)
                .says("Name the PivotTable and choose its grand totals."),
            ],
            launcher: None,
            templates: &[Template(&[Stack(
                3,
                &[
                    Text("PivotTable Name:"),
                    Field("pivottable_name", 0),
                    Lab("options"),
                ],
            )])],
        },
        Group {
            id: "pivot_analyze.active_field",
            label: "Active Field",
            keytip: "ZA",
            icon: fluent("table_settings"),
            controls: &[
                new(
                    "pivot_analyze.active_field.pivotfield_name",
                    "PivotField Name",
                    "M",
                    Kind::TextField { width: 712. / 7. },
                    Icon::None,
                    Run::Action(|f| {
                        if f.pivot_value {
                            Box::new(ra::PivotValueSettings)
                        } else {
                            Box::new(ra::PivotFieldSettings)
                        }
                    }),
                )
                .with(st::pivot_field_name)
                .says("The name of the active field, changed in its settings."),
                button(
                    "pivot_analyze.active_field.field_settings",
                    "Field Settings",
                    "G",
                    zcel("pivot_field_settings"),
                    Run::Action(|f| {
                        if f.pivot_value {
                            Box::new(ra::PivotValueSettings)
                        } else {
                            Box::new(ra::PivotFieldSettings)
                        }
                    }),
                )
                .with(st::pivot)
                .says("Change how the field of the active cell is named and summarised."),
                button(
                    "pivot_analyze.active_field.show_details",
                    "Show Details",
                    "D",
                    fluent("list"),
                    act!(ra::PivotShowDetails),
                )
                .with(st::pivot_details)
                .says("List the records behind the value on a sheet of their own."),
                button(
                    "pivot_analyze.active_field.expand_field",
                    "Expand Field",
                    "X",
                    fluent("add_square"),
                    act!(ra::PivotExpandField),
                )
                .with(st::pivot_expand)
                .says("Show what is under every item of the active field."),
                button(
                    "pivot_analyze.active_field.collapse_field",
                    "Collapse Field",
                    "P",
                    fluent("subtract_square"),
                    act!(ra::PivotCollapseField),
                )
                .with(st::pivot_expand)
                .says("Hide what is under every item of the active field."),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Stack(
                        3,
                        &[
                            Text("Active Field:"),
                            Field("pivotfield_name", 0),
                            Lab("field_settings"),
                        ],
                    ),
                    Large("show_details"),
                    Stack(2, &[Lab("expand_field"), Lab("collapse_field")]),
                ]),
                Template(&[
                    Stack(
                        3,
                        &[
                            Text("Active Field:"),
                            Field("pivotfield_name", 0),
                            Lab("field_settings"),
                        ],
                    ),
                    Large("show_details"),
                    Stack(2, &[Ico("expand_field"), Ico("collapse_field")]),
                ]),
            ],
        },
        Group {
            id: "pivot_analyze.group",
            label: "Group",
            keytip: "ZG",
            icon: fluent("group"),
            controls: &[
                button(
                    "pivot_analyze.group.group_selection",
                    "Group Selection",
                    "K",
                    fluent("group"),
                    act!(ra::PivotGroup),
                )
                .with(st::pivot)
                .says("Group the selected items, or dates and numbers by a step."),
                button(
                    "pivot_analyze.group.ungroup",
                    "Ungroup...",
                    "U",
                    fluent("group_dismiss"),
                    act!(ra::PivotUngroup),
                )
                .with(st::pivot)
                .says("Take the group of the active cell apart."),
                button(
                    "pivot_analyze.group.group_field",
                    "Group Field",
                    "R",
                    fluent("group_list"),
                    act!(ra::PivotGroupField),
                )
                .with(st::pivot)
                .says("Group the active field's dates or numbers by a step."),
            ],
            launcher: None,
            templates: &[Template(&[Stack(
                3,
                &[Lab("group_selection"), Lab("ungroup"), Lab("group_field")],
            )])],
        },
        Group {
            id: "pivot_analyze.filter",
            label: "Filter",
            keytip: "ZF",
            icon: fluent("filter"),
            controls: &[
                button(
                    "pivot_analyze.filter.insert_slicer",
                    "Insert Slicer...",
                    "SF",
                    zcel("slicer"),
                    act!(ra::InsertSlicer),
                )
                .with(st::pivot)
                .says("Put buttons on the sheet that filter the PivotTable by a field."),
                button(
                    "pivot_analyze.filter.insert_timeline",
                    "Insert Timeline...",
                    "ST",
                    fluent("calendar_clock"),
                    act!(ra::InsertTimeline),
                )
                .with(st::pivot)
                .says("Put a line of dates on the sheet that filters the PivotTable by them."),
                button(
                    "pivot_analyze.filter.filter_connections",
                    "Filter Connections...",
                    "SC",
                    fluent("table_settings"),
                    act!(ra::FilterConnections),
                )
                .with(st::pivot_filters)
                .says("Choose the slicers and timelines that filter the PivotTable."),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Large("insert_slicer"),
                    Large("insert_timeline"),
                    Large("filter_connections"),
                ]),
                Template(&[Stack(
                    3,
                    &[
                        Lab("insert_slicer"),
                        Lab("insert_timeline"),
                        Lab("filter_connections"),
                    ],
                )]),
            ],
        },
        Group {
            id: "pivot_analyze.data",
            label: "Data",
            keytip: "ZD",
            icon: fluent("arrow_sync"),
            controls: &[
                // New in Excel's ribbon between 14 and 24 December 2026.
                toggle(
                    "pivot_analyze.data.auto_refresh",
                    "Auto Refresh",
                    "C1",
                    fluent("arrow_sync"),
                    Run::Missing,
                )
                .missing(),
                split(
                    "pivot_analyze.data.refresh",
                    "Refresh",
                    "F",
                    fluent("arrow_sync"),
                    act!(ra::RefreshPivot),
                    |_| {
                        vec![
                            MenuItem::action("Refresh", ra::RefreshPivot),
                            MenuItem::action("Refresh All", ra::RefreshAllPivots),
                        ]
                    },
                )
                .with(st::pivot)
                .says("Read the PivotTable's data again."),
                split(
                    "pivot_analyze.data.change_data_source",
                    "Change Data Source...",
                    "I",
                    fluent("database_arrow_right"),
                    act!(ra::ChangePivotSource),
                    |_| {
                        vec![
                            MenuItem::action("Change Data Source...", ra::ChangePivotSource),
                            ra::missing_item("Connection Properties..."),
                        ]
                    },
                )
                .with(st::pivot)
                .says("Have the PivotTable read another range or table."),
            ],
            launcher: None,
            templates: &[Template(&[
                Large("auto_refresh"),
                Large("refresh"),
                Large("change_data_source"),
            ])],
        },
        Group {
            id: "pivot_analyze.actions",
            label: "Actions",
            keytip: "ZC",
            icon: fluent("arrow_move"),
            controls: &[
                dropdown(
                    "pivot_analyze.actions.clear",
                    "Clear",
                    "E",
                    fluent("eraser"),
                    |_| ra::pivot_clear_items(),
                )
                .with(st::pivot)
                .says("Take the PivotTable's fields or its filters off."),
                dropdown(
                    "pivot_analyze.actions.select",
                    "Select",
                    "W",
                    fluent("select_all_on"),
                    |_| {
                        let mut items = ra::pivot_select_items();
                        items.push(ra::missing_item("Enable Selection"));
                        items
                    },
                )
                .with(st::pivot)
                .says("Select the PivotTable, its labels or its values."),
                button(
                    "pivot_analyze.actions.move_pivottable",
                    "Move PivotTable",
                    "V",
                    fluent("arrow_move"),
                    act!(ra::MovePivot),
                )
                .with(st::pivot)
                .says("Move the PivotTable to other cells or to a new sheet."),
            ],
            launcher: None,
            templates: &[
                Template(&[Large("clear"), Large("select"), Large("move_pivottable")]),
                Template(&[Stack(
                    3,
                    &[Lab("clear"), Lab("select"), Lab("move_pivottable")],
                )]),
            ],
        },
        Group {
            id: "pivot_analyze.calculations",
            label: "Calculations",
            keytip: "ZX",
            icon: fluent("calculator"),
            controls: &[
                dropdown(
                    "pivot_analyze.calculations.fields_items_sets",
                    "Fields, Items, & Sets",
                    "J",
                    fluent("calculator"),
                    |_| {
                        vec![
                            MenuItem::action("Calculated Field\u{2026}", ra::PivotCalculatedField),
                            MenuItem::action("Calculated Item\u{2026}", ra::PivotCalculatedItem),
                        ]
                    },
                )
                .with(st::pivot)
                .says("Add a field or an item worked out by a formula."),
                button(
                    "pivot_analyze.calculations.relationships",
                    "Relationships",
                    "A",
                    fluent("flowchart"),
                    Run::Missing,
                )
                .missing(),
            ],
            launcher: None,
            templates: &[
                Template(&[Large("fields_items_sets"), Large("relationships")]),
                Template(&[Stack(3, &[Lab("fields_items_sets"), Lab("relationships")])]),
            ],
        },
        Group {
            id: "pivot_analyze.tools",
            label: "Tools",
            keytip: "ZT",
            icon: fluent("data_histogram"),
            controls: &[
                button(
                    "pivot_analyze.tools.pivotchart",
                    "PivotChart",
                    "C2",
                    fluent("data_histogram"),
                    act!(ra::InsertPivotChart),
                )
                .with(st::pivot)
                .says("Put a chart of the PivotTable on the sheet."),
                button(
                    "pivot_analyze.tools.recommended_pivottables",
                    "Recommended PivotTables",
                    "SP",
                    fluent("table_lightning"),
                    act!(ra::RecommendedPivotTables),
                )
                .says("Choose among PivotTables that suit the data."),
            ],
            launcher: None,
            templates: &[Template(&[
                Large("pivotchart"),
                Large("recommended_pivottables"),
            ])],
        },
        Group {
            id: "pivot_analyze.show",
            label: "Show",
            keytip: "ZW",
            icon: fluent("eye"),
            controls: &[
                toggle(
                    "pivot_analyze.show.field_list",
                    "Field List",
                    "L",
                    fluent("panel_right"),
                    act!(ra::PivotFields),
                )
                .with(st::field_list)
                .says("Show the pane that arranges the PivotTable's fields."),
                toggle(
                    "pivot_analyze.show.buttons",
                    "+/- Buttons",
                    "B",
                    fluent("add_subtract_circle"),
                    act!(ra::TogglePivotButtons),
                )
                .with(st::pivot_buttons)
                .says("Show the buttons that expand and collapse items."),
                toggle(
                    "pivot_analyze.show.field_headers",
                    "Field Headers",
                    "H",
                    fluent("table_freeze_row"),
                    act!(ra::TogglePivotHeaders),
                )
                .with(st::pivot_headers)
                .says("Show the headings of the row and column fields."),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Large("field_list"),
                    Large("buttons"),
                    Large("field_headers"),
                ]),
                Template(&[Stack(
                    3,
                    &[Lab("field_list"), Lab("buttons"), Lab("field_headers")],
                )]),
            ],
        },
    ],
};

pub const PIVOT_DESIGN: Tab = Tab {
    id: "pivot_design",
    label: "Design",
    keytip: "JY",
    context: Some(Context::PivotTable),
    steps: steps::PIVOT_DESIGN,
    groups: &[
        Group {
            id: "pivot_design.layout",
            label: "Layout",
            keytip: "ZA",
            icon: fluent("table_simple"),
            controls: &[
                dropdown(
                    "pivot_design.layout.subtotals",
                    "Subtotals",
                    "T",
                    zcel("pivot_subtotals"),
                    |f| ra::pivot_design_menu("Subtotals", &f.pivot_design, |_| true),
                )
                .with(st::pivot)
                .says("Show a subtotal for each group, above it or below, or none."),
                dropdown(
                    "pivot_design.layout.grand_totals",
                    "Grand Totals",
                    "G",
                    zcel("pivot_grand_totals"),
                    |f| ra::pivot_design_menu("Grand Totals", &f.pivot_design, |_| true),
                )
                .with(st::pivot)
                .says("Show totals of the rows, of the columns, of both or of neither."),
                dropdown(
                    "pivot_design.layout.report_layout",
                    "Report Layout",
                    "P",
                    zcel("pivot_report_layout"),
                    |f| {
                        ra::pivot_design_menu("Report Layout", &f.pivot_design, |d| {
                            !matches!(d, PivotDesign::BlankRows(_))
                        })
                    },
                )
                .with(st::pivot)
                .says("Lay the row fields out in one column or in a column each."),
                dropdown(
                    "pivot_design.layout.blank_rows",
                    "Blank Rows",
                    "B",
                    zcel("pivot_blank_rows"),
                    |f| {
                        ra::pivot_design_menu("Report Layout", &f.pivot_design, |d| {
                            matches!(d, PivotDesign::BlankRows(_))
                        })
                    },
                )
                .with(st::pivot)
                .says("Leave a blank line after each group, or none."),
            ],
            launcher: None,
            templates: &[Template(&[
                Large("subtotals"),
                Large("grand_totals"),
                Separator,
                Large("report_layout"),
                Large("blank_rows"),
            ])],
        },
        Group {
            id: "pivot_design.pivottable_style_options",
            label: "PivotTable Style Options",
            keytip: "ZO",
            icon: fluent("checkbox_checked"),
            controls: &[
                check(
                    "pivot_design.pivottable_style_options.row_headers",
                    "Row Headers",
                    "W",
                    act!(ra::TogglePivotRowHeaders),
                )
                .with(st::pivot_row_headers)
                .says("Set the labels down the side apart."),
                check(
                    "pivot_design.pivottable_style_options.column_headers",
                    "Column Headers",
                    "H",
                    act!(ra::TogglePivotColumnHeaders),
                )
                .with(st::pivot_column_headers)
                .says("Set the labels across the top apart."),
                check(
                    "pivot_design.pivottable_style_options.banded_rows",
                    "Banded Rows",
                    "R",
                    act!(ra::TogglePivotBandedRows),
                )
                .with(st::pivot_banded_rows)
                .says("Shade every other row, or rule between them."),
                check(
                    "pivot_design.pivottable_style_options.banded_columns",
                    "Banded Columns",
                    "U",
                    act!(ra::TogglePivotBandedColumns),
                )
                .with(st::pivot_banded_columns)
                .says("Shade every other column, or rule between them."),
            ],
            launcher: None,
            templates: &[Template(&[Stack(
                2,
                &[
                    Lab("row_headers"),
                    Lab("column_headers"),
                    Lab("banded_rows"),
                    Lab("banded_columns"),
                ],
            )])],
        },
        Group {
            id: "pivot_design.pivottable_styles",
            label: "PivotTable Styles",
            keytip: "ZS",
            icon: fluent("paint_brush"),
            controls: &[new(
                "pivot_design.pivottable_styles.quick_styles",
                "Quick Styles",
                "S",
                Kind::Gallery {
                    columns: &[7, 6, 5, 4],
                    item: 480. / 7.,
                },
                fluent("table"),
                act!(ra::PivotStyles),
            )
            .with(st::pivot)
            .says("Choose the PivotTable's colours and lines.")],
            launcher: None,
            templates: &[
                Template(&[Gallery("quick_styles", 0)]),
                Template(&[Gallery("quick_styles", 1)]),
                Template(&[Gallery("quick_styles", 2)]),
                Template(&[Gallery("quick_styles", 3)]),
                Template(&[Large("quick_styles")]),
            ],
        },
    ],
};
