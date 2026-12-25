//! The Chart Design and Format tabs, shown while a chart is selected.
//! zcel's chart dialog (`EditChart`) holds what several of Excel's
//! controls do, so they open it. Format acts on the part of the chart
//! that is selected (`workbook/chart_parts.rs`): Shape Fill and Shape
//! Outline are the shapes' commands, which a chart takes for its part.
//! Left out of it: Insert Shapes, the galleries of styles, the effects
//! and WordArt Styles (the colour of a part's text is Home's Font Color).

use super::*;

/// The one item of a dropdown whose choices are in the chart dialog.
fn edit_chart(_: &Facts) -> Vec<MenuItem> {
    vec![MenuItem::action("Edit Chart\u{2026}", ra::EditChart)]
}

pub const CHART_DESIGN: Tab = Tab {
    id: "chart_design",
    label: "Chart Design",
    keytip: "JC",
    context: Some(Context::Chart),
    steps: steps::CHART_DESIGN,
    groups: &[
        Group {
            id: "chart_design.chart_layouts",
            label: "Chart Layouts",
            keytip: "ZL",
            icon: fluent("data_bar_vertical"),
            controls: &[
                dropdown(
                    "chart_design.chart_layouts.add_chart_element",
                    "Add Chart Element",
                    "A",
                    zcel("chart_element_add"),
                    |f| ra::element_menu(f.chart.as_ref()),
                )
                .with(st::chart)
                .says(
                    "Show or hide the chart's titles, legend, axes, labels, gridlines and lines.",
                ),
                dropdown(
                    "chart_design.chart_layouts.quick_layout",
                    "Quick Layout",
                    "L",
                    fluent("layout_row_two"),
                    |f| ra::layout_menu(f.chart.as_ref()),
                )
                .with(st::chart_with_layouts)
                .says("Arrange the chart's titles, legend, labels and axes at once."),
            ],
            launcher: None,
            templates: &[Template(&[
                Large("add_chart_element"),
                Large("quick_layout"),
            ])],
        },
        Group {
            id: "chart_design.chart_styles",
            label: "Chart Styles",
            keytip: "ZS",
            icon: fluent("color"),
            controls: &[
                dropdown(
                    "chart_design.chart_styles.change_colors",
                    "Change Colors",
                    "H",
                    fluent("color"),
                    edit_chart,
                )
                .with(st::chart)
                .says("Choose the colours of the chart's series."),
                new(
                    "chart_design.chart_styles.quick_styles",
                    "Quick Styles",
                    "S",
                    Kind::Gallery {
                        columns: &[8, 7, 6, 5, 4, 3, 2],
                        item: 88.,
                    },
                    fluent("paint_brush"),
                    act!(ra::ChartStylesGallery),
                )
                .with(st::chart_with_styles)
                .says("Choose how the chart is drawn, from the styles of its kind."),
            ],
            launcher: None,
            templates: &[
                Template(&[Large("change_colors"), Gallery("quick_styles", 0)]),
                Template(&[Large("change_colors"), Gallery("quick_styles", 1)]),
                Template(&[Large("change_colors"), Gallery("quick_styles", 2)]),
                Template(&[Large("change_colors"), Gallery("quick_styles", 3)]),
                Template(&[Large("change_colors"), Gallery("quick_styles", 4)]),
                Template(&[Large("change_colors"), Gallery("quick_styles", 5)]),
                Template(&[Large("change_colors"), Gallery("quick_styles", 6)]),
                Template(&[Large("change_colors"), Large("quick_styles")]),
            ],
        },
        Group {
            id: "chart_design.data",
            label: "Data",
            keytip: "ZD",
            icon: fluent("table"),
            controls: &[
                button(
                    "chart_design.data.switch_row_column",
                    "Switch Row/Column",
                    "W",
                    fluent("arrow_swap"),
                    act!(ra::SwitchRowColumn),
                )
                .with(st::chart_of_before_2016)
                .says("Make the chart's categories its series, and the other way round."),
                button(
                    "chart_design.data.select_data",
                    "Select Data...",
                    "E",
                    zcel("select_data"),
                    act!(ra::EditChart),
                )
                .with(st::chart)
                .says("Change the series and the ranges the chart draws."),
            ],
            launcher: None,
            templates: &[Template(&[
                Large("switch_row_column"),
                Large("select_data"),
            ])],
        },
        Group {
            id: "chart_design.type",
            label: "Type",
            keytip: "ZT",
            icon: fluent("data_pie"),
            controls: &[button(
                "chart_design.type.change_chart_type",
                "Change Chart Type...",
                "C",
                zcel("change_chart_type"),
                act!(ra::InsertChartDialog),
            )
            .with(st::chart)
            .says("Draw the chart as another kind.")],
            launcher: None,
            templates: &[Template(&[Large("change_chart_type")])],
        },
        Group {
            id: "chart_design.location",
            label: "Location",
            keytip: "ZM",
            icon: fluent("arrow_move"),
            controls: &[button(
                "chart_design.location.move_chart",
                "Move Chart...",
                "V",
                fluent("arrow_move"),
                act!(ra::MoveChart),
            )
            .with(st::chart)
            .says("Put the chart on another sheet or on one of its own.")],
            launcher: None,
            templates: &[Template(&[Large("move_chart")])],
        },
    ],
};

pub const CHART_FORMAT: Tab = Tab {
    id: "chart_format",
    label: "Format",
    keytip: "JA",
    context: Some(Context::Chart),
    steps: steps::CHART_FORMAT,
    groups: &[
        Group {
            id: "chart_format.current_selection",
            label: "Current Selection",
            keytip: "ZE",
            icon: fluent("paint_brush"),
            controls: &[
                new(
                    "chart_format.current_selection.chart_elements",
                    "Chart Elements",
                    "E",
                    Kind::Combo {
                        menu: |f| ra::chart_part_menu(f.chart.as_ref()),
                        widths: &[150.],
                    },
                    Icon::None,
                    Run::Menu,
                )
                .with(st::chart_part)
                .says("Select a part of the chart: its title, an axis, the legend, a series."),
                button(
                    "chart_format.current_selection.format_selection",
                    "Format Selection",
                    "M",
                    fluent("paint_brush"),
                    act!(ra::FormatObjectOn {
                        page: ra::FormatPage::Options
                    }),
                )
                .with(st::chart)
                .says("Set everything about the selected part of the chart by numbers."),
                button(
                    "chart_format.current_selection.reset_to_match_style",
                    "Reset to Match Style",
                    "V",
                    fluent("arrow_reset"),
                    act!(ra::ResetChartPart),
                )
                .with(st::chart_reset)
                .says("Put the selected part back as the chart's style has it."),
            ],
            launcher: None,
            templates: &[Template(&[Stack(
                3,
                &[
                    Field("chart_elements", 0),
                    Lab("format_selection"),
                    Lab("reset_to_match_style"),
                ],
            )])],
        },
        Group {
            id: "chart_format.shape_styles",
            label: "Shape Styles",
            keytip: "ZY",
            icon: fluent("color_fill"),
            controls: &[
                split(
                    "chart_format.shape_styles.shape_fill",
                    "Shape Fill",
                    "SF",
                    Icon::Accent {
                        base: "color_fill",
                        accent: "color_fill_accent",
                    },
                    act!(ra::ApplyShapeFill),
                    |_| {
                        vec![MenuItem::action(
                            "Fill Colors\u{2026}",
                            ra::ShapeFillGallery,
                        )]
                    },
                )
                .with(st::chart_fill)
                .says("Fill the selected part of the chart with a colour, or with nothing."),
                split(
                    "chart_format.shape_styles.shape_outline",
                    "Shape Outline",
                    "SO",
                    Icon::Accent {
                        base: "color_line",
                        accent: "color_line_accent",
                    },
                    act!(ra::ApplyShapeOutline),
                    |_| ra::border_menu(),
                )
                .with(st::chart_line)
                .says("Choose the colour, the weight and the dashes of the part's line."),
            ],
            launcher: Some(
                launcher(
                    "chart_format.shape_styles.launcher",
                    "Format Object...",
                    "O",
                    act!(ra::FormatObjectOn {
                        page: ra::FormatPage::FillLine
                    }),
                )
                .with(st::chart)
                .says("Set everything about how the selected part looks by numbers."),
            ),
            templates: &[
                Template(&[Stack(3, &[Lab("shape_fill"), Lab("shape_outline")])]),
                Template(&[Stack(3, &[Lab("shape_fill"), Lab("shape_outline")])]),
                Template(&[Stack(3, &[Ico("shape_fill"), Ico("shape_outline")])]),
            ],
        },
        alt_text!("chart_format"),
        arrange!("chart_format"),
        size!("chart_format"),
    ],
};
