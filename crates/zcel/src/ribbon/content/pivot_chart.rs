//! The PivotChart Analyze tab, shown with Chart Design and Format while a
//! PivotChart is selected. Left out: Drill Down and Drill Up (Data Model
//! hierarchies) and OLAP Tools.

use super::*;

pub const PIVOT_CHART_ANALYZE: Tab = Tab {
    id: "pivot_chart_analyze",
    label: "PivotChart Analyze",
    keytip: "JT",
    context: Some(Context::PivotChart),
    steps: steps::PIVOT_CHART_ANALYZE,
    groups: &[
        Group {
            id: "pivot_chart_analyze.pivotchart",
            label: "PivotChart",
            keytip: "ZP",
            icon: fluent("data_histogram"),
            controls: &[
                new(
                    "pivot_chart_analyze.pivotchart.chart_name",
                    "Chart Name",
                    "C",
                    Kind::TextField { width: 80. },
                    Icon::None,
                    act!(ra::ToggleSelectionPane),
                )
                .with(st::pivot_chart_name)
                .says("The chart's name, changed in the Selection pane."),
                button(
                    "pivot_chart_analyze.pivotchart.options",
                    "Options",
                    "T",
                    fluent("settings"),
                    act!(ra::PivotOptions),
                )
                .with(st::pivot_chart)
                .says("Name the chart's PivotTable and choose its grand totals."),
            ],
            launcher: None,
            templates: &[Template(&[Stack(
                3,
                &[Text("Chart Name:"), Field("chart_name", 0), Lab("options")],
            )])],
        },
        Group {
            id: "pivot_chart_analyze.active_field",
            label: "Active Field",
            keytip: "ZA",
            icon: fluent("table_settings"),
            controls: &[
                button(
                    "pivot_chart_analyze.active_field.expand_field",
                    "Expand Field",
                    "X",
                    fluent("add_square"),
                    act!(ra::ExpandChartAxis),
                )
                .with(st::pivot_chart_levels)
                .says("Show the next field of the chart's axis."),
                button(
                    "pivot_chart_analyze.active_field.collapse_field",
                    "Collapse Field",
                    "P",
                    fluent("subtract_square"),
                    act!(ra::CollapseChartAxis),
                )
                .with(st::pivot_chart_levels)
                .says("Hide the innermost field of the chart's axis."),
            ],
            launcher: None,
            templates: &[
                Template(&[Stack(2, &[Lab("expand_field"), Lab("collapse_field")])]),
                Template(&[Stack(2, &[Ico("expand_field"), Ico("collapse_field")])]),
            ],
        },
        Group {
            id: "pivot_chart_analyze.filter",
            label: "Filter",
            keytip: "ZF",
            icon: fluent("filter"),
            controls: &[
                button(
                    "pivot_chart_analyze.filter.insert_slicer",
                    "Insert Slicer...",
                    "SF",
                    zcel("slicer"),
                    act!(ra::InsertSlicer),
                )
                .with(st::pivot_chart)
                .says("Put buttons on the sheet that filter the chart by a field."),
                button(
                    "pivot_chart_analyze.filter.insert_timeline",
                    "Insert Timeline...",
                    "ST",
                    fluent("calendar_clock"),
                    act!(ra::InsertTimeline),
                )
                .with(st::pivot_chart)
                .says("Filter the PivotChart's PivotTable by dates."),
                button(
                    "pivot_chart_analyze.filter.filter_connections",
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
            id: "pivot_chart_analyze.data",
            label: "Data",
            keytip: "ZD",
            icon: fluent("arrow_sync"),
            controls: &[
                split(
                    "pivot_chart_analyze.data.refresh",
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
                .with(st::pivot_chart)
                .says("Read the chart's data again."),
                split(
                    "pivot_chart_analyze.data.change_data_source",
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
                .with(st::pivot_chart)
                .says("Have the chart's PivotTable read another range or table."),
            ],
            launcher: None,
            templates: &[Template(&[Large("refresh"), Large("change_data_source")])],
        },
        Group {
            id: "pivot_chart_analyze.actions",
            label: "Actions",
            keytip: "ZC",
            icon: fluent("arrow_move"),
            controls: &[
                dropdown(
                    "pivot_chart_analyze.actions.clear",
                    "Clear",
                    "E",
                    fluent("eraser"),
                    |_| ra::pivot_clear_items(),
                )
                .with(st::pivot_chart)
                .says("Take the fields or the filters of the chart's PivotTable off."),
                button(
                    "pivot_chart_analyze.actions.move_chart",
                    "Move Chart...",
                    "V",
                    fluent("arrow_move"),
                    act!(ra::MoveChart),
                )
                .with(st::pivot_chart)
                .says("Move the chart to another sheet or to one of its own."),
            ],
            launcher: None,
            templates: &[
                Template(&[Large("clear"), Large("move_chart")]),
                Template(&[Stack(3, &[Lab("clear"), Lab("move_chart")])]),
            ],
        },
        Group {
            id: "pivot_chart_analyze.calculations",
            label: "Calculations",
            keytip: "ZX",
            icon: fluent("calculator"),
            controls: &[
                dropdown(
                    "pivot_chart_analyze.calculations.fields_items_sets",
                    "Fields, Items, & Sets",
                    "J",
                    fluent("calculator"),
                    |_| {
                        vec![
                            MenuItem::action("Calculated Field\u{2026}", ra::PivotCalculatedField),
                            ra::missing_item("Calculated Item\u{2026}"),
                        ]
                    },
                )
                .with(st::pivot_chart)
                .says("Add a field worked out by a formula."),
                button(
                    "pivot_chart_analyze.calculations.relationships",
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
            id: "pivot_chart_analyze.show_hide",
            label: "Show/Hide",
            keytip: "ZW",
            icon: fluent("eye"),
            controls: &[
                toggle(
                    "pivot_chart_analyze.show_hide.field_list",
                    "Field List",
                    "L",
                    fluent("panel_right"),
                    act!(ra::PivotFields),
                )
                .with(st::pivot_chart_field_list)
                .says("Show the pane that arranges the chart's fields."),
                split(
                    "pivot_chart_analyze.show_hide.field_buttons",
                    "Field Buttons",
                    "D",
                    fluent("filter"),
                    act!(ra::ToggleAllFieldButtons),
                    |f| {
                        let on = f.chart.as_ref().and_then(|c| c.field_buttons);
                        ra::field_buttons_menu(on)
                    },
                )
                .with(st::pivot_chart)
                .says("Show or hide the chart's buttons for its fields."),
            ],
            launcher: None,
            templates: &[
                Template(&[Large("field_list"), Large("field_buttons")]),
                Template(&[Stack(3, &[Lab("field_list"), Lab("field_buttons")])]),
            ],
        },
    ],
};
