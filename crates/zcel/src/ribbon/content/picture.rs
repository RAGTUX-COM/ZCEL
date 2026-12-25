//! The Picture Format tab, shown while a picture is selected. Its commands
//! are in `workbook/picture_tools.rs`; its launchers open the Format Picture
//! pane (`workbook/format_pane.rs`).

use super::*;

pub const PICTURE_FORMAT: Tab = Tab {
    id: "picture_format",
    label: "Picture Format",
    keytip: "JP",
    context: Some(Context::Picture),
    steps: steps::PICTURE_FORMAT,
    groups: &[
        Group {
            id: "picture_format.adjust",
            label: "Adjust",
            keytip: "ZD",
            icon: zcel("picture_corrections"),
            controls: &[
                button(
                    "picture_format.adjust.place_in_cell",
                    "Place in Cell",
                    "P",
                    zcel("picture_in_cell"),
                    act!(ra::PlaceInCell),
                )
                .with(st::picture)
                .says("Put the picture in the cell under its top left corner."),
                toggle(
                    "picture_format.adjust.remove_background",
                    "Remove Background",
                    "E1",
                    fluent("image_edit"),
                    Run::Missing,
                )
                .missing(),
                dropdown(
                    "picture_format.adjust.corrections",
                    "Corrections",
                    "R",
                    zcel("picture_corrections"),
                    |_| vec![MenuItem::action("Corrections\u{2026}", ra::PictureCorrections)],
                )
                .with(st::picture)
                .says("Make the picture sharper or softer, lighter or darker, with more or less contrast."),
                dropdown(
                    "picture_format.adjust.color",
                    "Color",
                    "I",
                    fluent("color"),
                    |_| vec![MenuItem::action("Color\u{2026}", ra::PictureColors)],
                )
                .with(st::picture)
                .says("Make the colours of the picture stronger, weaker, warmer or cooler, show it in grey, sepia or a colour of the theme, or make one of its colours clear."),
                dropdown(
                    "picture_format.adjust.artistic_effects",
                    "Artistic Effects",
                    "X",
                    fluent("image_sparkle"),
                    |_| vec![MenuItem::action("Artistic Effects\u{2026}", ra::PictureArtisticEffects)],
                )
                .with(st::picture)
                .says("Blur the picture."),
                dropdown(
                    "picture_format.adjust.transparency",
                    "Transparency",
                    "T",
                    zcel("picture_transparency"),
                    |_| vec![MenuItem::action("Transparency\u{2026}", ra::PictureTransparency)],
                )
                .with(st::picture)
                .says("Let what is behind the picture show through it."),
                button(
                    "picture_format.adjust.compress_pictures",
                    "Compress Pictures...",
                    "M",
                    fluent("resize_image"),
                    act!(ra::CompressPictures),
                )
                .drawn("Compress Pictures")
                .with(st::picture)
                .says("Make the file smaller: take out what is cropped off, or pixels nobody sees."),
                dropdown(
                    "picture_format.adjust.change_picture",
                    "Change Picture",
                    "E2",
                    fluent("image_arrow_forward"),
                    |_| ra::change_menu(),
                )
                .with(st::picture)
                .says("Show another image, the look of this one kept."),
                split(
                    "picture_format.adjust.reset_picture",
                    "Reset Picture",
                    "Q",
                    fluent("image_arrow_counterclockwise"),
                    act!(ra::ResetPicture),
                    |_| ra::reset_menu(),
                )
                .with(st::picture)
                .says("Take off the picture what was done to it."),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Large("place_in_cell"),
                    Large("remove_background"),
                    Large("corrections"),
                    Large("color"),
                    Large("artistic_effects"),
                    Large("transparency"),
                    Stack(
                        3,
                        &[
                            Lab("compress_pictures"),
                            Lab("change_picture"),
                            Lab("reset_picture"),
                        ],
                    ),
                ]),
                Template(&[
                    Large("place_in_cell"),
                    Large("remove_background"),
                    Stack(
                        3,
                        &[Lab("corrections"), Lab("color"), Lab("artistic_effects")],
                    ),
                    Large("transparency"),
                    Stack(
                        3,
                        &[
                            Lab("compress_pictures"),
                            Lab("change_picture"),
                            Lab("reset_picture"),
                        ],
                    ),
                ]),
                Template(&[
                    Large("place_in_cell"),
                    Large("remove_background"),
                    Stack(
                        3,
                        &[Lab("corrections"), Lab("color"), Lab("artistic_effects")],
                    ),
                    Large("transparency"),
                    Stack(
                        3,
                        &[
                            Ico("compress_pictures"),
                            Ico("change_picture"),
                            Ico("reset_picture"),
                        ],
                    ),
                ]),
            ],
        },
        Group {
            id: "picture_format.picture_styles",
            label: "Picture Styles",
            keytip: "ZS",
            icon: fluent("image_border"),
            controls: &[
                new(
                    "picture_format.picture_styles.quick_styles",
                    "Quick Styles",
                    "K",
                    Kind::Gallery {
                        columns: &[14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3],
                        item: 56.,
                    },
                    Icon::None,
                    act!(ra::PictureStylesGallery),
                )
                .with(st::picture)
                .says("Give the picture a frame, a shape and a shadow at once."),
                split(
                    "picture_format.picture_styles.picture_border",
                    "Picture Border",
                    "SO",
                    fluent("image_border"),
                    act!(ra::ApplyShapeOutline),
                    |_| ra::border_menu(),
                )
                .with(st::picture)
                .says("Choose the colour, the weight and the dashes of the line around it."),
                dropdown(
                    "picture_format.picture_styles.picture_effects",
                    "Picture Effects",
                    "F",
                    fluent("image_shadow"),
                    |_| ra::picture_effects_menu(),
                )
                .with(st::picture)
                .says("Give the picture a shadow, a reflection, a glow or soft edges."),
                dropdown(
                    "picture_format.picture_styles.picture_layout",
                    "Picture Layout",
                    "C",
                    Icon::None,
                    no_menu,
                )
                .missing(),
            ],
            launcher: Some(
                launcher(
                    "picture_format.picture_styles.launcher",
                    "Picture...",
                    "O",
                    act!(ra::FormatObjectOn { page: ra::FormatPage::FillLine }),
                )
                .with(st::picture)
                .says("Set everything about how the picture looks by numbers."),
            ),
            templates: &[
                Template(&[
                    Gallery("quick_styles", 0),
                    Stack(
                        3,
                        &[
                            Lab("picture_border"),
                            Lab("picture_effects"),
                            Lab("picture_layout"),
                        ],
                    ),
                ]),
                Template(&[
                    Gallery("quick_styles", 1),
                    Stack(
                        3,
                        &[
                            Lab("picture_border"),
                            Lab("picture_effects"),
                            Lab("picture_layout"),
                        ],
                    ),
                ]),
                Template(&[
                    Gallery("quick_styles", 2),
                    Stack(
                        3,
                        &[
                            Lab("picture_border"),
                            Lab("picture_effects"),
                            Lab("picture_layout"),
                        ],
                    ),
                ]),
                Template(&[
                    Gallery("quick_styles", 3),
                    Stack(
                        3,
                        &[
                            Lab("picture_border"),
                            Lab("picture_effects"),
                            Lab("picture_layout"),
                        ],
                    ),
                ]),
                Template(&[
                    Gallery("quick_styles", 4),
                    Stack(
                        3,
                        &[
                            Lab("picture_border"),
                            Lab("picture_effects"),
                            Lab("picture_layout"),
                        ],
                    ),
                ]),
                Template(&[
                    Gallery("quick_styles", 5),
                    Stack(
                        3,
                        &[
                            Lab("picture_border"),
                            Lab("picture_effects"),
                            Lab("picture_layout"),
                        ],
                    ),
                ]),
                Template(&[
                    Gallery("quick_styles", 6),
                    Stack(
                        3,
                        &[
                            Lab("picture_border"),
                            Lab("picture_effects"),
                            Lab("picture_layout"),
                        ],
                    ),
                ]),
                Template(&[
                    Gallery("quick_styles", 7),
                    Stack(
                        3,
                        &[
                            Lab("picture_border"),
                            Lab("picture_effects"),
                            Lab("picture_layout"),
                        ],
                    ),
                ]),
                Template(&[
                    Gallery("quick_styles", 8),
                    Stack(
                        3,
                        &[
                            Lab("picture_border"),
                            Lab("picture_effects"),
                            Lab("picture_layout"),
                        ],
                    ),
                ]),
                Template(&[
                    Gallery("quick_styles", 9),
                    Stack(
                        3,
                        &[
                            Lab("picture_border"),
                            Lab("picture_effects"),
                            Lab("picture_layout"),
                        ],
                    ),
                ]),
                Template(&[
                    Gallery("quick_styles", 10),
                    Stack(
                        3,
                        &[
                            Lab("picture_border"),
                            Lab("picture_effects"),
                            Lab("picture_layout"),
                        ],
                    ),
                ]),
                Template(&[
                    Gallery("quick_styles", 11),
                    Stack(
                        3,
                        &[
                            Lab("picture_border"),
                            Lab("picture_effects"),
                            Lab("picture_layout"),
                        ],
                    ),
                ]),
                Template(&[
                    Large("quick_styles"),
                    Stack(
                        3,
                        &[
                            Ico("picture_border"),
                            Ico("picture_effects"),
                            Ico("picture_layout"),
                        ],
                    ),
                ]),
            ],
        },
        alt_text!("picture_format"),
        arrange!("picture_format"),
        Group {
            id: "picture_format.size",
            label: "Size",
            keytip: "ZZ",
            icon: fluent("resize_image"),
            controls: &[
                split(
                    "picture_format.size.crop",
                    "Crop",
                    "V",
                    fluent("crop"),
                    act!(ra::CropPicture),
                    |_| ra::crop_menu(),
                )
                .with(st::crop)
                .says("Cut off what the picture does not need, by hand, to a shape or to a proportion."),
                size_box!("picture_format", "shape_height", "Shape Height", "H", "Height", ra::TypeShapeHeight, st::object_height, "Make the object as high as you type: in inches, or with cm or pt."),
                size_box!("picture_format", "shape_width", "Shape Width", "W", "Width", ra::TypeShapeWidth, st::object_width, "Make the object as wide as you type: in inches, or with cm or pt."),
            ],
            launcher: Some(
                launcher(
                    "picture_format.size.launcher",
                    "Size and Properties...",
                    "SZ",
                    act!(ra::FormatObjectOn { page: ra::FormatPage::Size }),
                )
                .with(st::drawing)
                .says("Set the size, the turn and the place of the object by numbers."),
            ),
            templates: &[
                Template(&[
                    Large("crop"),
                    Stack(2, &[Lab("shape_height"), Lab("shape_width")]),
                ]),
                Template(&[
                    Large("crop"),
                    Stack(2, &[Field("shape_height", 0), Field("shape_width", 0)]),
                ]),
            ],
        },
    ],
};
