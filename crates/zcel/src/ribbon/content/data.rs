//! The Data tab. Left out: Get & Transform Data (zcel has none of its
//! commands), Data Types and Analyze Data (online services).

use super::*;

pub const DATA: Tab = Tab {
    id: "data",
    label: "Data",
    keytip: "A",
    context: None,
    steps: steps::DATA,
    groups: &[
        Group {
            id: "data.queries_connections",
            label: "Queries & Connections",
            keytip: "ZC",
            icon: fluent("arrow_sync"),
            controls: &[
                split(
                    "data.queries_connections.refresh_all",
                    "Refresh All",
                    "R",
                    fluent("arrow_sync"),
                    act!(ra::RefreshAllPivots),
                    |_| {
                        vec![
                            MenuItem::action("Refresh All", ra::RefreshAllPivots),
                            MenuItem::action("Refresh", ra::RefreshPivot),
                        ]
                    },
                )
                .says("Read the data of every PivotTable again."),
                toggle(
                    "data.queries_connections.queries_connections",
                    "Queries & Connections",
                    "O",
                    fluent("panel_right"),
                    Run::Missing,
                )
                .missing(),
                button(
                    "data.queries_connections.properties",
                    "Properties",
                    "P1",
                    fluent("document_settings"),
                    Run::Missing,
                )
                .missing(),
                toggle(
                    "data.queries_connections.workbook_links",
                    "Workbook Links",
                    "K",
                    fluent("link_multiple"),
                    act!(ra::WorkbookLinks),
                )
                .with(st::workbook_links)
                .says(
                    "See the workbooks the formulas read, and refresh, change or break the links.",
                ),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Large("refresh_all"),
                    Stack(
                        3,
                        &[
                            Lab("queries_connections"),
                            Lab("properties"),
                            Lab("workbook_links"),
                        ],
                    ),
                ]),
                Template(&[
                    Large("refresh_all"),
                    Stack(
                        3,
                        &[
                            Ico("queries_connections"),
                            Ico("properties"),
                            Ico("workbook_links"),
                        ],
                    ),
                ]),
            ],
        },
        Group {
            id: "data.sort_filter",
            label: "Sort & Filter",
            keytip: "ZS",
            icon: fluent("arrow_sort"),
            controls: &[
                button(
                    "data.sort_filter.sort_a_to_z",
                    "Sort A to Z",
                    "SA",
                    fluent("text_sort_ascending"),
                    act!(wb::SortAscending),
                )
                .says("Put the rows in order of the active cell's column, lowest first."),
                button(
                    "data.sort_filter.sort_z_to_a",
                    "Sort Z to A",
                    "SD",
                    fluent("text_sort_descending"),
                    act!(wb::SortDescending),
                )
                .says("Put the rows in order of the active cell's column, highest first."),
                button(
                    "data.sort_filter.sort",
                    "Sort...",
                    "SS",
                    fluent("arrow_sort"),
                    act!(ra::SortDialog),
                )
                .says("Put the rows in order by several columns."),
                toggle(
                    "data.sort_filter.filter",
                    "Filter",
                    "T",
                    fluent("filter"),
                    act!(wb::ToggleFilter),
                )
                .with(st::filter)
                .says("Put filter buttons on the headings, or take them off."),
                button(
                    "data.sort_filter.clear",
                    "Clear",
                    "C",
                    fluent("filter_dismiss"),
                    act!(ra::ClearFilter),
                )
                .with(st::clear_filter)
                .says("Show the rows the filter hides, and keep its buttons."),
                button(
                    "data.sort_filter.reapply",
                    "Reapply",
                    "Y",
                    fluent("filter_sync"),
                    act!(ra::ReapplyFilter),
                )
                .with(st::reapply_filter)
                .says("Filter again by the same criteria, after the cells changed."),
                button(
                    "data.sort_filter.advanced",
                    "Advanced...",
                    "Q",
                    fluent("filter_add"),
                    act!(ra::AdvancedFilterDialog),
                )
                .with(st::data_tool)
                .says("Filter by a range of criteria, in place or to another place."),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Stack(2, &[Ico("sort_a_to_z"), Ico("sort_z_to_a")]),
                    Large("sort"),
                    Separator,
                    Large("filter"),
                    Stack(3, &[Lab("clear"), Lab("reapply"), Lab("advanced")]),
                ]),
                Template(&[
                    Stack(2, &[Ico("sort_a_to_z"), Ico("sort_z_to_a")]),
                    Large("sort"),
                    Separator,
                    Large("filter"),
                    Stack(3, &[Ico("clear"), Ico("reapply"), Ico("advanced")]),
                ]),
            ],
        },
        Group {
            id: "data.data_tools",
            label: "Data Tools",
            keytip: "ZD",
            icon: fluent("table_settings"),
            controls: &[
                button(
                    "data.data_tools.text_to_columns",
                    "Text to Columns...",
                    "E",
                    fluent("split_vertical"),
                    act!(ra::TextToColumnsWizard),
                )
                .with(st::data_tool)
                .says("Split the text of a column into several columns."),
                button(
                    "data.data_tools.flash_fill",
                    "Flash Fill",
                    "FF",
                    fluent("flash"),
                    act!(ra::FlashFill),
                )
                .with(st::data_tool)
                .says("Fill the column from an example or two typed at its top."),
                button(
                    "data.data_tools.remove_duplicates",
                    "Remove Duplicates",
                    "M",
                    fluent("table_dismiss"),
                    act!(ra::RemoveDuplicatesDialog),
                )
                .with(st::data_tool)
                .says("Take out the rows that repeat an earlier row."),
                split(
                    "data.data_tools.data_validation",
                    "Data Validation...",
                    "V",
                    zcel("data_validation"),
                    act!(ra::ValidateData),
                    |_| {
                        vec![
                            MenuItem::action("Data Validation\u{2026}", ra::ValidateData),
                            MenuItem::action("Clear Validation", ra::ClearValidation),
                            MenuItem::action("Circle Invalid Data", ra::CircleInvalidData),
                            MenuItem::action(
                                "Clear Validation Circles",
                                ra::ClearValidationCircles,
                            ),
                        ]
                    },
                )
                .says("Limit what can be typed in the selected cells."),
                button(
                    "data.data_tools.consolidate",
                    "Consolidate...",
                    "N",
                    fluent("table_cells_merge"),
                    act!(ra::ConsolidateDialog),
                )
                .with(st::data_tool)
                .says("Work several ranges into one, by position or by labels."),
                dropdown(
                    "data.data_tools.data_model",
                    "Data Model",
                    "DM",
                    fluent("database"),
                    no_menu,
                )
                .missing(),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Large("text_to_columns"),
                    Large("flash_fill"),
                    Large("remove_duplicates"),
                    Large("data_validation"),
                    Large("consolidate"),
                    Large("data_model"),
                ]),
                Template(&[
                    Large("text_to_columns"),
                    Stack(
                        3,
                        &[
                            Lab("flash_fill"),
                            Lab("remove_duplicates"),
                            Lab("data_validation"),
                            Lab("consolidate"),
                            Lab("data_model"),
                        ],
                    ),
                ]),
                Template(&[
                    Large("text_to_columns"),
                    Stack(
                        3,
                        &[
                            Ico("flash_fill"),
                            Ico("remove_duplicates"),
                            Ico("data_validation"),
                            Ico("consolidate"),
                            Ico("data_model"),
                        ],
                    ),
                ]),
            ],
        },
        Group {
            id: "data.forecast",
            label: "Forecast",
            keytip: "ZF",
            icon: zcel("what_if"),
            controls: &[
                dropdown(
                    "data.forecast.what_if_analysis",
                    "What-If Analysis",
                    "W",
                    zcel("what_if"),
                    |_| ra::what_if_menu(),
                )
                .with(st::data_tool)
                .says("Find the input that gives a result, or try many values at once."),
                button(
                    "data.forecast.forecast_sheet",
                    "Forecast Sheet",
                    "FC",
                    fluent("data_trending"),
                    act!(ra::ForecastSheetDialog),
                )
                .with(st::idle)
                .says("Forecast a series on a new sheet, with a table and a chart."),
            ],
            launcher: None,
            templates: &[Template(&[
                Large("what_if_analysis"),
                Large("forecast_sheet"),
            ])],
        },
        Group {
            id: "data.outline",
            label: "Outline",
            keytip: "ZO",
            icon: fluent("group"),
            controls: &[
                split(
                    "data.outline.group",
                    "Group...",
                    "G",
                    fluent("group"),
                    act!(ra::GroupLines),
                    |_| {
                        vec![
                            MenuItem::action("Group\u{2026}", ra::GroupLines),
                            MenuItem::action("Auto Outline", ra::AutoOutline),
                        ]
                    },
                )
                .says("Group the selected rows or columns, so they can be hidden together."),
                split(
                    "data.outline.ungroup",
                    "Ungroup...",
                    "U",
                    fluent("group_dismiss"),
                    act!(ra::UngroupLines),
                    |_| {
                        vec![
                            MenuItem::action("Ungroup\u{2026}", ra::UngroupLines),
                            MenuItem::action("Clear Outline", ra::ClearOutline),
                        ]
                    },
                )
                .says("Take the selected rows or columns out of their group."),
                button(
                    "data.outline.subtotal",
                    "Subtotal",
                    "B",
                    fluent("autosum"),
                    act!(ra::SubtotalDialog),
                )
                .with(st::list_tool)
                .says("Total the rows of a list at each change in a column."),
                button(
                    "data.outline.show_detail",
                    "Show Detail",
                    "J",
                    fluent("add_square"),
                    act!(ra::ShowDetail),
                )
                .says("Show the rows or columns of a group that is hidden."),
                button(
                    "data.outline.hide_detail",
                    "Hide Detail",
                    "H",
                    fluent("subtract_square"),
                    act!(ra::HideDetail),
                )
                .says("Hide the rows or columns of a group."),
            ],
            launcher: Some(
                launcher(
                    "data.outline.launcher",
                    "Group and Outline Settings",
                    "L",
                    act!(ra::OutlineSettings),
                )
                .says("Say which side of their groups summary rows and columns are on."),
            ),
            templates: &[
                Template(&[
                    Large("group"),
                    Large("ungroup"),
                    Large("subtotal"),
                    Stack(3, &[Lab("show_detail"), Lab("hide_detail")]),
                ]),
                Template(&[
                    Large("group"),
                    Large("ungroup"),
                    Large("subtotal"),
                    Stack(3, &[Ico("show_detail"), Ico("hide_detail")]),
                ]),
                Template(&[
                    Stack(3, &[Lab("group"), Lab("ungroup"), Lab("subtotal")]),
                    Stack(3, &[Ico("show_detail"), Ico("hide_detail")]),
                ]),
            ],
        },
        // Excel's group is there once its add-in is on; zcel has the tools
        // built in and shows it always.
        Group {
            id: "data.analyze",
            label: "Analyze",
            keytip: "ZA",
            icon: fluent("data_histogram"),
            controls: &[
            button(
                "data.analyze.data_analysis",
                "Data Analysis",
                "I",
                fluent("data_histogram"),
                act!(ra::DataAnalysis),
            )
            .with(st::idle)
            .says("Describe, compare and model data with the tools of statistics."),
            button(
                "data.analyze.solver",
                "Solver",
                "SV",
                fluent("calculator"),
                act!(ra::OpenSolver),
            )
            .with(st::data_tool)
            .says("Find the values of some cells that make a formula largest, smallest or a given number, within constraints."),
            ],
            launcher: None,
            templates: &[Template(&[Stack(3, &[Lab("data_analysis"), Lab("solver")])])],
        },
    ],
};
