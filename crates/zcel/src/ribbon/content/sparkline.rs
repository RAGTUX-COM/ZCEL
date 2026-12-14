//! The Sparkline tab, shown while the selection holds a sparkline.

use zcel_core::SparklineKind;

use super::*;
use crate::state::SparklinePoint;

/// The one item of a dropdown whose choices are in the Sparkline
/// Options dialog.
fn options(_: &Facts) -> Vec<MenuItem> {
    vec![MenuItem::action(
        "Sparkline Options\u{2026}",
        ra::SparklineOptions,
    )]
}

pub const SPARKLINE: Tab = Tab {
    id: "sparkline",
    label: "Sparkline",
    keytip: "JD",
    context: Some(Context::Sparkline),
    steps: steps::SPARKLINE,
    groups: &[
        Group {
            id: "sparkline.sparkline",
            label: "Sparkline",
            keytip: "ZS",
            icon: zcel("sparkline_edit_data"),
            controls: &[split(
                "sparkline.sparkline.edit_data",
                "Edit Data",
                "D",
                zcel("sparkline_edit_data"),
                act!(ra::EditSparklineData),
                |_| {
                    vec![
                        MenuItem::action(
                            "Edit Group Location & Data\u{2026}",
                            ra::EditSparklineData,
                        ),
                        MenuItem::action(
                            "Edit Single Sparkline's Data\u{2026}",
                            ra::EditSingleSparklineData,
                        ),
                        MenuItem::separator(),
                        MenuItem::action("Hidden & Empty Cells\u{2026}", ra::SparklineOptions),
                    ]
                },
            )
            .with(st::sparkline)
            .says("Change the cells the sparklines draw and where they stand.")],
            launcher: None,
            templates: &[Template(&[Large("edit_data")])],
        },
        Group {
            id: "sparkline.type",
            label: "Type",
            keytip: "ZT",
            icon: zcel("sparkline_line"),
            controls: &[
                toggle(
                    "sparkline.type.line",
                    "Line",
                    "L",
                    zcel("sparkline_line"),
                    act!(ra::SetSparklineKind {
                        kind: SparklineKind::Line
                    }),
                )
                .with(st::sparkline_line)
                .says("Draw the group's sparklines as lines."),
                toggle(
                    "sparkline.type.column",
                    "Column",
                    "O",
                    zcel("sparkline_column"),
                    act!(ra::SetSparklineKind {
                        kind: SparklineKind::Column
                    }),
                )
                .with(st::sparkline_column)
                .says("Draw the group's sparklines as columns."),
                toggle(
                    "sparkline.type.win_loss",
                    "Win/Loss",
                    "W",
                    zcel("sparkline_win_loss"),
                    act!(ra::SetSparklineKind {
                        kind: SparklineKind::WinLoss
                    }),
                )
                .with(st::sparkline_win_loss)
                .says("Draw a bar up for each gain and down for each loss."),
            ],
            launcher: None,
            templates: &[
                Template(&[Large("line"), Large("column"), Large("win_loss")]),
                Template(&[Stack(3, &[Lab("line"), Lab("column"), Lab("win_loss")])]),
            ],
        },
        Group {
            id: "sparkline.show",
            label: "Show",
            keytip: "ZH",
            icon: fluent("eye"),
            controls: &[
                check(
                    "sparkline.show.high_point",
                    "High Point",
                    "H",
                    act!(ra::ToggleSparklinePoint {
                        point: SparklinePoint::High
                    }),
                )
                .with(st::high_point)
                .says("Pick out the highest point."),
                check(
                    "sparkline.show.low_point",
                    "Low Point",
                    "P",
                    act!(ra::ToggleSparklinePoint {
                        point: SparklinePoint::Low
                    }),
                )
                .with(st::low_point)
                .says("Pick out the lowest point."),
                check(
                    "sparkline.show.negative_points",
                    "Negative Points",
                    "N",
                    act!(ra::ToggleSparklinePoint {
                        point: SparklinePoint::Negative
                    }),
                )
                .with(st::negative_points)
                .says("Pick out the points below zero."),
                check(
                    "sparkline.show.first_point",
                    "First Point",
                    "F",
                    act!(ra::ToggleSparklinePoint {
                        point: SparklinePoint::First
                    }),
                )
                .with(st::first_point)
                .says("Pick out the first point."),
                check(
                    "sparkline.show.last_point",
                    "Last Point",
                    "S",
                    act!(ra::ToggleSparklinePoint {
                        point: SparklinePoint::Last
                    }),
                )
                .with(st::last_point)
                .says("Pick out the last point."),
                check(
                    "sparkline.show.markers",
                    "Markers",
                    "M",
                    act!(ra::ToggleSparklinePoint {
                        point: SparklinePoint::Markers
                    }),
                )
                .with(st::markers)
                .says("Mark every point of a line."),
            ],
            launcher: None,
            templates: &[Template(&[Stack(
                3,
                &[
                    Lab("high_point"),
                    Lab("low_point"),
                    Lab("negative_points"),
                    Lab("first_point"),
                    Lab("last_point"),
                    Lab("markers"),
                ],
            )])],
        },
        Group {
            id: "sparkline.style",
            label: "Style",
            keytip: "ZY",
            icon: fluent("color_line"),
            controls: &[
                new(
                    "sparkline.style.sparkline_style",
                    "Sparkline Style",
                    "E",
                    Kind::Gallery {
                        items: no_items,
                        columns: &[6, 5, 4, 3, 2, 1],
                        item: 312. / 7.,
                    },
                    Icon::None,
                    act!(ra::SparklineStyles),
                )
                .with(st::sparkline)
                .says("Choose the colours of the group's sparklines."),
                split(
                    "sparkline.style.sparkline_color",
                    "Sparkline Color",
                    "R",
                    Icon::Accent {
                        base: "color_line",
                        accent: "color_line_accent",
                    },
                    act!(ra::SparklineOptions),
                    options,
                )
                .with(st::sparkline)
                .says("Choose the colour and the weight of the lines."),
                dropdown(
                    "sparkline.style.marker_color",
                    "Marker Color",
                    "T",
                    Icon::Accent {
                        base: "color_fill",
                        accent: "color_fill_accent",
                    },
                    options,
                )
                .with(st::sparkline)
                .says("Choose the colours of the points picked out."),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Gallery("sparkline_style", 0),
                    Stack(3, &[Lab("sparkline_color"), Lab("marker_color")]),
                ]),
                Template(&[
                    Gallery("sparkline_style", 1),
                    Stack(3, &[Lab("sparkline_color"), Lab("marker_color")]),
                ]),
                Template(&[
                    Gallery("sparkline_style", 2),
                    Stack(3, &[Lab("sparkline_color"), Lab("marker_color")]),
                ]),
                Template(&[
                    Gallery("sparkline_style", 2),
                    Stack(3, &[Ico("sparkline_color"), Ico("marker_color")]),
                ]),
                Template(&[
                    Gallery("sparkline_style", 3),
                    Stack(3, &[Ico("sparkline_color"), Ico("marker_color")]),
                ]),
                Template(&[
                    Gallery("sparkline_style", 4),
                    Stack(3, &[Ico("sparkline_color"), Ico("marker_color")]),
                ]),
                Template(&[
                    Gallery("sparkline_style", 5),
                    Stack(3, &[Ico("sparkline_color"), Ico("marker_color")]),
                ]),
            ],
        },
        Group {
            id: "sparkline.group",
            label: "Group",
            keytip: "ZG",
            icon: fluent("group"),
            controls: &[
                dropdown(
                    "sparkline.group.axis",
                    "Axis",
                    "A",
                    zcel("sparkline_axis"),
                    options,
                )
                .with(st::sparkline)
                .says("Set the scale and the axis the sparklines share."),
                button(
                    "sparkline.group.group",
                    "Group",
                    "G",
                    fluent("group"),
                    act!(ra::GroupSparklines),
                )
                .with(st::sparkline)
                .says("Make the selected sparklines one group, with one look."),
                button(
                    "sparkline.group.ungroup",
                    "Ungroup",
                    "U",
                    fluent("group_dismiss"),
                    act!(ra::UngroupSparklines),
                )
                .with(st::sparkline)
                .says("Give each selected sparkline a group of its own."),
                split(
                    "sparkline.group.clear",
                    "Clear",
                    "C",
                    fluent("eraser"),
                    act!(ra::ClearSparklines),
                    |_| {
                        vec![
                            MenuItem::action("Clear Selected Sparklines", ra::ClearSparklines),
                            MenuItem::action(
                                "Clear Selected Sparkline Groups",
                                ra::ClearSparklineGroups,
                            ),
                        ]
                    },
                )
                .with(st::sparkline)
                .says("Take the selected sparklines away."),
            ],
            launcher: None,
            templates: &[Template(&[
                Large("axis"),
                Stack(3, &[Lab("group"), Lab("ungroup"), Lab("clear")]),
            ])],
        },
    ],
};
