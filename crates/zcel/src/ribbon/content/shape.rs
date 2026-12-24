//! The Shape Format tab, shown while a shape is selected. Left out:
//! WordArt Styles (the letters of a shape take the colours of the Font
//! group), and the launchers of the Format Shape pane, which zcel has not.

use super::*;

pub const SHAPE_FORMAT: Tab = Tab {
    id: "shape_format",
    label: "Shape Format",
    keytip: "JD",
    context: Some(Context::Shape),
    steps: steps::SHAPE_FORMAT,
    groups: &[
        Group {
            id: "shape_format.insert_shapes",
            label: "Insert Shapes",
            keytip: "ZH",
            icon: fluent("shapes"),
            controls: &[
                new(
                    "shape_format.insert_shapes.shapes",
                    "Shapes",
                    "SH",
                    Kind::Gallery {
                        columns: &[7],
                        item: 24.,
                    },
                    fluent("shapes"),
                    act!(ra::ShapesGallery),
                )
                .says("Draw a line, a rectangle, an arrow or another shape."),
                dropdown(
                    "shape_format.insert_shapes.edit_shape",
                    "Edit Shape",
                    "E",
                    fluent("image_edit"),
                    |_| {
                        vec![
                            MenuItem::action("Change Shape\u{2026}", ra::ChangeShapeGallery),
                            ra::missing_item("Edit Points"),
                            ra::missing_item("Reroute Connectors"),
                        ]
                    },
                )
                .with(st::shape)
                .says("Make the shape another, its text and its look kept."),
                button(
                    "shape_format.insert_shapes.text_box",
                    "Text Box",
                    "X",
                    fluent("textbox"),
                    act!(ra::DrawTextBox),
                )
                .says("Draw a box to type in, anywhere on the sheet."),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Gallery("shapes", 0),
                    Stack(3, &[Lab("edit_shape"), Lab("text_box")]),
                ]),
                Template(&[
                    Gallery("shapes", 0),
                    Stack(3, &[Ico("edit_shape"), Ico("text_box")]),
                ]),
                Template(&[
                    Large("shapes"),
                    Stack(3, &[Ico("edit_shape"), Ico("text_box")]),
                ]),
            ],
        },
        Group {
            id: "shape_format.shape_styles",
            label: "Shape Styles",
            keytip: "ZY",
            icon: fluent("color_fill"),
            controls: &[
                new(
                    "shape_format.shape_styles.quick_styles",
                    "Quick Styles",
                    "SS",
                    Kind::Gallery {
                        columns: &[7, 3],
                        item: 56.,
                    },
                    Icon::None,
                    act!(ra::ShapeStylesGallery),
                )
                .with(st::shape)
                .says("Give the shape one of the theme's looks: fill, outline and text."),
                split(
                    "shape_format.shape_styles.shape_fill",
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
                .with(st::shape)
                .says("Fill the shape with a colour, or with nothing."),
                split(
                    "shape_format.shape_styles.shape_outline",
                    "Shape Outline",
                    "SO",
                    Icon::Accent {
                        base: "color_line",
                        accent: "color_line_accent",
                    },
                    act!(ra::ApplyShapeOutline),
                    |_| ra::outline_menu(),
                )
                .with(st::shape)
                .says("Choose the colour, the weight, the dashes and the arrows of the line."),
                dropdown(
                    "shape_format.shape_styles.shape_effects",
                    "Shape Effects",
                    "SE",
                    Icon::None,
                    no_menu,
                )
                .missing(),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Gallery("quick_styles", 0),
                    Stack(
                        3,
                        &[
                            Lab("shape_fill"),
                            Lab("shape_outline"),
                            Lab("shape_effects"),
                        ],
                    ),
                ]),
                Template(&[
                    Gallery("quick_styles", 1),
                    Stack(
                        3,
                        &[
                            Lab("shape_fill"),
                            Lab("shape_outline"),
                            Lab("shape_effects"),
                        ],
                    ),
                ]),
                Template(&[
                    Gallery("quick_styles", 1),
                    Stack(
                        3,
                        &[
                            Ico("shape_fill"),
                            Ico("shape_outline"),
                            Ico("shape_effects"),
                        ],
                    ),
                ]),
            ],
        },
        alt_text!("shape_format"),
        arrange!("shape_format"),
        size!("shape_format"),
    ],
};
