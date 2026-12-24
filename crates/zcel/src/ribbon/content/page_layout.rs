//! The Page Layout tab.

use super::*;

pub const PAGE_LAYOUT: Tab = Tab {
    id: "page_layout",
    label: "Page Layout",
    keytip: "P",
    context: None,
    steps: steps::PAGE_LAYOUT,
    groups: &[
        Group {
            id: "page_layout.themes",
            label: "Themes",
            keytip: "ZT",
            icon: fluent("paint_brush"),
            controls: &[
                dropdown(
                    "page_layout.themes.themes",
                    "Themes",
                    "TH",
                    fluent("paint_brush"),
                    ra::themes_menu,
                )
                .says("Give the workbook another theme: its colors and its fonts."),
                dropdown(
                    "page_layout.themes.colors",
                    "Colors",
                    "TC",
                    fluent("color"),
                    ra::colors_menu,
                )
                .says("Change the colors of the workbook's theme."),
                dropdown(
                    "page_layout.themes.fonts",
                    "Fonts",
                    "TF",
                    fluent("text_font"),
                    ra::fonts_menu,
                )
                .says("Change the fonts of the workbook's theme."),
                dropdown(
                    "page_layout.themes.effects",
                    "Effects",
                    "TE",
                    fluent("shapes"),
                    no_menu,
                )
                .missing(),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Large("themes"),
                    Stack(3, &[Lab("colors"), Lab("fonts"), Lab("effects")]),
                ]),
                Template(&[
                    Large("themes"),
                    Stack(3, &[Ico("colors"), Ico("fonts"), Ico("effects")]),
                ]),
            ],
        },
        Group {
            id: "page_layout.page_setup",
            label: "Page Setup",
            keytip: "ZS",
            icon: fluent("document_margins"),
            controls: &[
                dropdown(
                    "page_layout.page_setup.margins",
                    "Margins",
                    "M",
                    fluent("document_margins"),
                    |_| {
                        vec![
                            ra::missing_item("Normal"),
                            ra::missing_item("Wide"),
                            ra::missing_item("Narrow"),
                            MenuItem::separator(),
                            MenuItem::action(
                                "Custom Margins\u{2026}",
                                ra::PageSetupOn {
                                    page: ra::PageSetupPage::Margins,
                                },
                            ),
                        ]
                    },
                )
                .says("Set the blank space around the printed page."),
                dropdown(
                    "page_layout.page_setup.orientation",
                    "Orientation",
                    "O",
                    fluent("orientation"),
                    |_| {
                        vec![
                            ra::missing_item("Portrait"),
                            ra::missing_item("Landscape"),
                            MenuItem::separator(),
                            MenuItem::action(
                                "Page Setup\u{2026}",
                                ra::PageSetupOn {
                                    page: ra::PageSetupPage::Page,
                                },
                            ),
                        ]
                    },
                )
                .says("Print the page upright or on its side."),
                dropdown(
                    "page_layout.page_setup.size",
                    "Size",
                    "SZ",
                    fluent("document_one_page"),
                    |_| {
                        vec![MenuItem::action(
                            "More Paper Sizes\u{2026}",
                            ra::PageSetupOn {
                                page: ra::PageSetupPage::Page,
                            },
                        )]
                    },
                )
                .says("Choose the paper to print on."),
                dropdown(
                    "page_layout.page_setup.print_area",
                    "Print Area",
                    "R",
                    zcel("print_area"),
                    |_| ra::print_area_menu(),
                )
                .says("Print only part of the sheet."),
                dropdown(
                    "page_layout.page_setup.breaks",
                    "Breaks",
                    "B",
                    fluent("document_page_break"),
                    |_| ra::page_breaks_menu(),
                )
                .says("Start a new printed page at the active cell."),
                button(
                    "page_layout.page_setup.background",
                    "Background...",
                    "G",
                    fluent("image"),
                    Run::Missing,
                )
                .missing(),
                button(
                    "page_layout.page_setup.print_titles",
                    "Print Titles",
                    "I",
                    zcel("print_titles"),
                    act!(ra::PageSetupOn {
                        page: ra::PageSetupPage::Sheet
                    }),
                )
                .says("Repeat rows or columns on every printed page."),
            ],
            launcher: Some(
                launcher(
                    "page_layout.page_setup.launcher",
                    "Page Setup",
                    "SP",
                    act!(ra::OpenPageSetup),
                )
                .says("Open Page Setup."),
            ),
            templates: &[
                Template(&[
                    Large("margins"),
                    Large("orientation"),
                    Large("size"),
                    Large("print_area"),
                    Large("breaks"),
                    Large("background"),
                    Large("print_titles"),
                ]),
                Template(&[
                    Large("margins"),
                    Stack(
                        3,
                        &[
                            Lab("orientation"),
                            Lab("size"),
                            Lab("print_area"),
                            Lab("breaks"),
                            Lab("background"),
                            Lab("print_titles"),
                        ],
                    ),
                ]),
            ],
        },
        Group {
            id: "page_layout.scale_to_fit",
            label: "Scale to Fit",
            keytip: "ZC",
            icon: fluent("page_fit"),
            controls: &[
                new(
                    "page_layout.scale_to_fit.width",
                    "Width",
                    "W",
                    Kind::Combo {
                        menu: no_menu,
                        widths: &[80.],
                    },
                    Icon::None,
                    Run::Missing,
                )
                .missing(),
                new(
                    "page_layout.scale_to_fit.height",
                    "Height",
                    "H",
                    Kind::Combo {
                        menu: no_menu,
                        widths: &[80.],
                    },
                    Icon::None,
                    Run::Missing,
                )
                .missing(),
                new(
                    "page_layout.scale_to_fit.scale",
                    "Scale",
                    "X",
                    Kind::Spin { width: 416. / 7. },
                    Icon::None,
                    Run::Missing,
                )
                .missing(),
            ],
            launcher: Some(
                launcher(
                    "page_layout.scale_to_fit.launcher",
                    "Page Setup",
                    "SP",
                    act!(ra::PageSetupOn {
                        page: ra::PageSetupPage::Page
                    }),
                )
                .says("Open Page Setup on its Page page, where the scale is."),
            ),
            templates: &[Template(&[Stack(
                3,
                &[Lab("width"), Lab("height"), Lab("scale")],
            )])],
        },
        Group {
            id: "page_layout.sheet_options",
            label: "Sheet Options",
            keytip: "ZO",
            icon: fluent("grid"),
            controls: &[
                check(
                    "page_layout.sheet_options.gridlines_view",
                    "Gridlines View",
                    "VG",
                    act!(wb::ToggleGridlines),
                )
                .drawn("View")
                .with(st::gridlines)
                .says("Show the lines between the cells."),
                check(
                    "page_layout.sheet_options.gridlines_print",
                    "Gridlines Print",
                    "PG",
                    Run::Missing,
                )
                .drawn("Print")
                .missing(),
                check(
                    "page_layout.sheet_options.headings_view",
                    "Headings View",
                    "VH",
                    act!(ra::ToggleHeadings),
                )
                .drawn("View")
                .with(st::headings)
                .says("Show the row numbers and column letters."),
                check(
                    "page_layout.sheet_options.headings_print",
                    "Headings Print",
                    "PH",
                    Run::Missing,
                )
                .drawn("Print")
                .missing(),
            ],
            launcher: Some(
                launcher(
                    "page_layout.sheet_options.launcher",
                    "Sheet Options",
                    "SO",
                    act!(ra::PageSetupOn {
                        page: ra::PageSetupPage::Sheet
                    }),
                )
                .says("Open Page Setup on its Sheet page."),
            ),
            templates: &[Template(&[
                Stack(
                    3,
                    &[
                        Text("Gridlines"),
                        Lab("gridlines_view"),
                        Lab("gridlines_print"),
                    ],
                ),
                Separator,
                Stack(
                    3,
                    &[
                        Text("Headings"),
                        Lab("headings_view"),
                        Lab("headings_print"),
                    ],
                ),
            ])],
        },
        arrange!("page_layout"),
    ],
};
