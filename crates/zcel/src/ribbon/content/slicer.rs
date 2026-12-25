//! The Slicer tab, shown while a slicer is selected: its caption and
//! dialogs, its style, its place among the drawings, its buttons and its
//! size, whose launcher opens the Format Slicer pane.

use super::*;

/// A spin box, typed in or stepped with its arrows.
const fn spin(
    id: &'static str,
    label: &'static str,
    keytip: &'static str,
    width: f32,
    state: fn(&Facts) -> ControlState,
    run: Run,
) -> Control {
    new(id, label, keytip, Kind::Spin { width }, Icon::None, run).with(state)
}

pub const SLICER: Tab = Tab {
    id: "slicer",
    label: "Slicer",
    keytip: "JO",
    context: Some(Context::Slicer),
    steps: steps::SLICER,
    groups: &[
        Group {
            id: "slicer.slicer",
            label: "Slicer",
            keytip: "ZC",
            icon: zcel("slicer"),
            controls: &[
                new(
                    "slicer.slicer.slicer_caption",
                    "Slicer Caption",
                    "T",
                    Kind::TextField { width: 736. / 7. },
                    Icon::None,
                    act!(ra::TypeInSlicerBox {
                        id: "slicer.slicer.slicer_caption"
                    }),
                )
                .with(st::slicer_caption)
                .says("The words over the slicer's buttons."),
                button(
                    "slicer.slicer.slicer_settings",
                    "Slicer Settings...",
                    "E",
                    zcel("slicer"),
                    act!(ra::SlicerSettingsDialog),
                )
                .with(st::slicer)
                .says("Name the slicer, and choose how its items are sorted and which are shown."),
                button(
                    "slicer.slicer.report_connections",
                    "Report Connections...",
                    "I",
                    fluent("table_settings"),
                    act!(ra::ReportConnections),
                )
                .with(st::slicer_connections)
                .says("Choose the PivotTables the slicer filters."),
            ],
            launcher: None,
            templates: &[Template(&[
                Stack(
                    3,
                    &[
                        Text("Slicer Caption:"),
                        Field("slicer_caption", 0),
                        Lab("slicer_settings"),
                    ],
                ),
                Separator,
                Large("report_connections"),
            ])],
        },
        Group {
            id: "slicer.slicer_styles",
            label: "Slicer Styles",
            keytip: "ZS",
            icon: fluent("paint_brush"),
            controls: &[new(
                "slicer.slicer_styles.quick_styles",
                "Quick Styles",
                "Q",
                Kind::Gallery {
                    columns: &[8, 7, 6, 5, 4, 3],
                    item: 340. / 7.,
                },
                fluent("paint_brush"),
                act!(ra::SlicerStyles),
            )
            .with(st::slicer)
            .says("Choose the slicer's colours.")],
            launcher: None,
            templates: &[
                Template(&[Gallery("quick_styles", 0)]),
                Template(&[Gallery("quick_styles", 1)]),
                Template(&[Gallery("quick_styles", 2)]),
                Template(&[Gallery("quick_styles", 3)]),
                Template(&[Gallery("quick_styles", 4)]),
                Template(&[Gallery("quick_styles", 5)]),
                Template(&[Large("quick_styles")]),
            ],
        },
        arrange!("slicer"),
        Group {
            id: "slicer.buttons",
            label: "Buttons",
            keytip: "ZB",
            icon: fluent("grid"),
            controls: &[
                spin(
                    "slicer.buttons.columns",
                    "Columns",
                    "C",
                    414. / 7.,
                    st::slicer_columns,
                    act!(ra::TypeInSlicerBox {
                        id: "slicer.buttons.columns"
                    }),
                )
                .says("How many buttons are side by side."),
                spin(
                    "slicer.buttons.height",
                    "Height",
                    "G",
                    72.,
                    st::slicer_button_height,
                    act!(ra::TypeInSlicerBox {
                        id: "slicer.buttons.height"
                    }),
                )
                .says("The height of a button, in inches."),
                spin(
                    "slicer.buttons.width",
                    "Width",
                    "D",
                    72.,
                    st::slicer_button_width,
                    act!(ra::TypeInSlicerBox {
                        id: "slicer.buttons.width"
                    }),
                )
                .says("The width of a button, in inches."),
            ],
            launcher: None,
            templates: &[Template(&[Stack(
                3,
                &[Lab("columns"), Lab("height"), Lab("width")],
            )])],
        },
        Group {
            id: "slicer.size",
            label: "Size",
            keytip: "ZZ",
            icon: fluent("resize_image"),
            controls: &[
                spin(
                    "slicer.size.shape_height",
                    "Shape Height",
                    "H",
                    72.,
                    st::slicer_height,
                    act!(ra::TypeInSlicerBox {
                        id: "slicer.size.shape_height"
                    }),
                )
                .drawn("Height")
                .says("The height of the slicer, in inches."),
                spin(
                    "slicer.size.shape_width",
                    "Shape Width",
                    "W",
                    72.,
                    st::slicer_width,
                    act!(ra::TypeInSlicerBox {
                        id: "slicer.size.shape_width"
                    }),
                )
                .drawn("Width")
                .says("The width of the slicer, in inches."),
            ],
            launcher: Some(
                launcher(
                    "slicer.size.launcher",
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
    ],
};
