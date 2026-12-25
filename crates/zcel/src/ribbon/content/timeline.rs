//! The Timeline tab, shown while a timeline is selected: its caption and
//! connections, its style, its place among the drawings, its size and the
//! parts it shows. The launcher of Size opens the Format Timeline pane.

use super::*;

/// A spin box, typed in or stepped with its arrows.
const fn spin(
    id: &'static str,
    label: &'static str,
    keytip: &'static str,
    state: fn(&Facts) -> ControlState,
    run: Run,
) -> Control {
    new(
        id,
        label,
        keytip,
        Kind::Spin { width: 72. },
        Icon::None,
        run,
    )
    .with(state)
}

pub const TIMELINE: Tab = Tab {
    id: "timeline",
    label: "Timeline",
    keytip: "JL",
    context: Some(Context::Timeline),
    steps: steps::TIMELINE,
    groups: &[
        Group {
            id: "timeline.timeline",
            label: "Timeline",
            keytip: "ZC",
            icon: fluent("calendar_clock"),
            controls: &[
                new(
                    "timeline.timeline.timeline_caption",
                    "Timeline Caption",
                    "T",
                    Kind::TextField { width: 628. / 7. },
                    Icon::None,
                    act!(ra::TypeInSlicerBox {
                        id: "timeline.timeline.timeline_caption"
                    }),
                )
                .with(st::timeline_caption)
                .says("The words over the timeline's dates."),
                button(
                    "timeline.timeline.report_connections",
                    "Report Connections...",
                    "I",
                    fluent("table_settings"),
                    act!(ra::ReportConnections),
                )
                .with(st::timeline)
                .says("Choose the PivotTables the timeline filters."),
            ],
            launcher: None,
            templates: &[Template(&[
                Stack(
                    3,
                    &[Text("Timeline Caption:"), Field("timeline_caption", 0)],
                ),
                Separator,
                Large("report_connections"),
            ])],
        },
        Group {
            id: "timeline.timeline_styles",
            label: "Timeline Styles",
            keytip: "ZS",
            icon: fluent("paint_brush"),
            controls: &[new(
                "timeline.timeline_styles.quick_styles",
                "Quick Styles",
                "Q",
                Kind::Gallery {
                    columns: &[6, 5, 4, 3],
                    item: 580. / 7.,
                },
                fluent("paint_brush"),
                act!(ra::TimelineStyles),
            )
            .with(st::timeline)
            .says("Choose the timeline's colours.")],
            launcher: None,
            templates: &[
                Template(&[Gallery("quick_styles", 0)]),
                Template(&[Gallery("quick_styles", 1)]),
                Template(&[Gallery("quick_styles", 2)]),
                Template(&[Gallery("quick_styles", 3)]),
                Template(&[Large("quick_styles")]),
            ],
        },
        arrange!("timeline"),
        Group {
            id: "timeline.size",
            label: "Size",
            keytip: "ZZ",
            icon: fluent("resize_image"),
            controls: &[
                spin(
                    "timeline.size.shape_height",
                    "Shape Height",
                    "H",
                    st::timeline_height,
                    act!(ra::TypeInSlicerBox {
                        id: "timeline.size.shape_height"
                    }),
                )
                .drawn("Height")
                .says("The height of the timeline, in inches."),
                spin(
                    "timeline.size.shape_width",
                    "Shape Width",
                    "W",
                    st::timeline_width,
                    act!(ra::TypeInSlicerBox {
                        id: "timeline.size.shape_width"
                    }),
                )
                .drawn("Width")
                .says("The width of the timeline, in inches."),
            ],
            launcher: Some(
                launcher(
                    "timeline.size.launcher",
                    "Size and Properties...",
                    "SZ",
                    act!(ra::FormatObjectOn {
                        page: ra::FormatPage::Size
                    }),
                )
                .with(st::drawing)
                .says("Set the size, the turn and the place of the object by numbers."),
            ),
            templates: &[Template(&[Stack(
                2,
                &[Lab("shape_height"), Lab("shape_width")],
            )])],
        },
        Group {
            id: "timeline.show",
            label: "Show",
            keytip: "Z2",
            icon: fluent("eye"),
            controls: &[
                check(
                    "timeline.show.header",
                    "Header",
                    "SH",
                    act!(ra::ToggleTimelineHeader),
                )
                .with(st::timeline_header)
                .says("Show the caption with the Clear Filter button."),
                check(
                    "timeline.show.selection_label",
                    "Selection Label",
                    "SS",
                    act!(ra::ToggleTimelineLabel),
                )
                .with(st::timeline_label)
                .says("Show which dates are chosen in words."),
                check(
                    "timeline.show.scrollbar",
                    "Scrollbar",
                    "SB",
                    act!(ra::ToggleTimelineScrollbar),
                )
                .with(st::timeline_scrollbar)
                .says("Show the bar that scrolls through the dates."),
                check(
                    "timeline.show.time_level",
                    "Time Level",
                    "SL",
                    act!(ra::ToggleTimelineLevel),
                )
                .with(st::timeline_level)
                .says("Show whether years, quarters, months or days are listed."),
            ],
            launcher: None,
            templates: &[Template(&[
                Stack(2, &[Lab("header"), Lab("selection_label")]),
                Stack(2, &[Lab("scrollbar"), Lab("time_level")]),
            ])],
        },
    ],
};
