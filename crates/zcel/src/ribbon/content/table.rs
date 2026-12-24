//! The Table Design tab, shown while the active cell is in a table.
//! Left out: External Table Data (zcel's tables have no outside source).

use super::*;

pub const TABLE_DESIGN: Tab = Tab {
    id: "table_design",
    label: "Table Design",
    keytip: "JT",
    context: Some(Context::Table),
    steps: steps::TABLE_DESIGN,
    groups: &[
        Group {
            id: "table_design.properties",
            label: "Properties",
            keytip: "ZP",
            icon: fluent("table_edit"),
            controls: &[
                new(
                    "table_design.properties.table_name",
                    "Table Name",
                    "A",
                    Kind::TextField { width: 668. / 7. },
                    Icon::None,
                    act!(ra::RenameTable),
                )
                .with(st::table_name)
                .says("The name formulas call the table by."),
                button(
                    "table_design.properties.resize_table",
                    "Resize Table",
                    "I",
                    fluent("table_resize_column"),
                    act!(ra::ResizeTable),
                )
                .with(st::table)
                .says("Change the range the table covers."),
            ],
            launcher: None,
            templates: &[Template(&[Stack(
                3,
                &[
                    Text("Table Name:"),
                    Field("table_name", 0),
                    Lab("resize_table"),
                ],
            )])],
        },
        Group {
            id: "table_design.tools",
            label: "Tools",
            keytip: "ZT",
            icon: fluent("table_settings"),
            controls: &[
                button(
                    "table_design.tools.summarize_with_pivottable",
                    "Summarize with PivotTable",
                    "V",
                    zcel("pivot_table"),
                    act!(ra::InsertPivotTable),
                )
                .with(st::table)
                .says("Summarise the table in a PivotTable."),
                button(
                    "table_design.tools.remove_duplicates",
                    "Remove Duplicates",
                    "M",
                    fluent("table_dismiss"),
                    act!(ra::RemoveDuplicatesDialog),
                )
                .with(st::data_tool)
                .says("Take out the rows that repeat an earlier row."),
                button(
                    "table_design.tools.convert_to_range",
                    "Convert to Range",
                    "G",
                    fluent("table_dismiss"),
                    act!(ra::ConvertToRange),
                )
                .with(st::table)
                .says("Make the table plain cells again, keeping what they hold."),
                button(
                    "table_design.tools.insert_slicer",
                    "Insert Slicer...",
                    "E",
                    zcel("slicer"),
                    act!(ra::InsertSlicer),
                )
                .with(st::table)
                .says("Put buttons on the sheet that filter the table by a column."),
            ],
            launcher: None,
            templates: &[Template(&[
                Stack(
                    3,
                    &[
                        Lab("summarize_with_pivottable"),
                        Lab("remove_duplicates"),
                        Lab("convert_to_range"),
                    ],
                ),
                Large("insert_slicer"),
            ])],
        },
        Group {
            id: "table_design.table_style_options",
            label: "Table Style Options",
            keytip: "ZL",
            icon: fluent("checkbox_checked"),
            controls: &[
                check(
                    "table_design.table_style_options.header_row",
                    "Header Row",
                    "O",
                    act!(ra::ToggleHeaderRow),
                )
                .with(st::header_row)
                .says("Show the row of column names."),
                check(
                    "table_design.table_style_options.total_row",
                    "Total Row",
                    "T",
                    act!(ra::ToggleTotalRow),
                )
                .with(st::total_row)
                .says("Show a row of totals under the table."),
                check(
                    "table_design.table_style_options.banded_rows",
                    "Banded Rows",
                    "R",
                    act!(ra::ToggleBandedRows),
                )
                .with(st::banded_rows)
                .says("Shade every other row."),
                check(
                    "table_design.table_style_options.first_column",
                    "First Column",
                    "C",
                    act!(ra::ToggleFirstColumn),
                )
                .with(st::first_column)
                .says("Set the first column apart."),
                check(
                    "table_design.table_style_options.last_column",
                    "Last Column",
                    "N",
                    act!(ra::ToggleLastColumn),
                )
                .with(st::last_column)
                .says("Set the last column apart."),
                check(
                    "table_design.table_style_options.banded_columns",
                    "Banded Columns",
                    "U",
                    act!(ra::ToggleBandedColumns),
                )
                .with(st::banded_columns)
                .says("Shade every other column."),
                check(
                    "table_design.table_style_options.filter_button",
                    "Filter Button",
                    "B",
                    act!(ra::ToggleFilterButtons),
                )
                .with(st::filter_buttons)
                .says("Show the filter buttons on the column names."),
            ],
            launcher: None,
            templates: &[Template(&[Stack(
                3,
                &[
                    Lab("header_row"),
                    Lab("total_row"),
                    Lab("banded_rows"),
                    Lab("first_column"),
                    Lab("last_column"),
                    Lab("banded_columns"),
                    Lab("filter_button"),
                ],
            )])],
        },
        Group {
            id: "table_design.table_styles",
            label: "Table Styles",
            keytip: "ZS",
            icon: fluent("paint_brush"),
            controls: &[new(
                "table_design.table_styles.quick_styles",
                "Quick Styles",
                "S",
                Kind::Gallery {
                    columns: &[7, 6, 5, 4, 3],
                    item: 480. / 7.,
                },
                fluent("table"),
                act!(ra::TableStyles),
            )
            .with(st::table)
            .says("Choose the table's colours and stripes.")],
            launcher: None,
            templates: &[
                Template(&[Gallery("quick_styles", 0)]),
                Template(&[Gallery("quick_styles", 1)]),
                Template(&[Gallery("quick_styles", 2)]),
                Template(&[Gallery("quick_styles", 3)]),
                Template(&[Gallery("quick_styles", 4)]),
                Template(&[Large("quick_styles")]),
            ],
        },
    ],
};
