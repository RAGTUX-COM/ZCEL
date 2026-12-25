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
                .with(st::data_tool)
                .says("Give the workbook another theme: its colors, its fonts and its effects."),
                dropdown(
                    "page_layout.themes.colors",
                    "Colors",
                    "TC",
                    fluent("color"),
                    ra::colors_menu,
                )
                .with(st::data_tool)
                .says("Change the colors of the workbook's theme."),
                dropdown(
                    "page_layout.themes.fonts",
                    "Fonts",
                    "TF",
                    fluent("text_font"),
                    ra::fonts_menu,
                )
                .with(st::data_tool)
                .says("Change the fonts of the workbook's theme."),
                dropdown(
                    "page_layout.themes.effects",
                    "Effects",
                    "TE",
                    fluent("shapes"),
                    ra::effects_menu,
                )
                .with(st::data_tool)
                .says("Change the fills and lines that shapes in a theme style have."),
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
                    |f| ra::margins_menu(&f.page),
                )
                .says("Set the blank space around the printed page."),
                dropdown(
                    "page_layout.page_setup.orientation",
                    "Orientation",
                    "O",
                    fluent("orientation"),
                    |f| ra::page_orientation_menu(&f.page),
                )
                .says("Print the page upright or on its side."),
                dropdown(
                    "page_layout.page_setup.size",
                    "Size",
                    "SZ",
                    fluent("document_one_page"),
                    |f| ra::paper_menu(&f.page),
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
                    |f| ra::page_breaks_menu(f.grouped),
                )
                .says("Start a new printed page at the active cell."),
                button(
                    "page_layout.page_setup.background",
                    "Background...",
                    "G",
                    fluent("image"),
                    act!(ra::SheetBackground),
                )
                .with(st::background)
                .says("Repeat a picture behind the cells of the sheet. It is not printed."),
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
                        menu: |f| ra::fit_menu(&f.page, false),
                        widths: &[80.],
                    },
                    Icon::None,
                    Run::Menu,
                )
                .with(st::fit_wide)
                .says("Shrink the printout to so many pages across."),
                new(
                    "page_layout.scale_to_fit.height",
                    "Height",
                    "H",
                    Kind::Combo {
                        menu: |f| ra::fit_menu(&f.page, true),
                        widths: &[80.],
                    },
                    Icon::None,
                    Run::Menu,
                )
                .with(st::fit_tall)
                .says("Shrink the printout to so many pages down."),
                new(
                    "page_layout.scale_to_fit.scale",
                    "Scale",
                    "X",
                    Kind::Spin { width: 416. / 7. },
                    Icon::None,
                    // Pressed, the box is typed in (`ribbon_view.rs`);
                    // the command search opens the dialog's page for it.
                    act!(ra::PageSetupOn {
                        page: ra::PageSetupPage::Page
                    }),
                )
                .with(st::print_scale)
                .says("Print larger or smaller: type a percentage, 10 to 400."),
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
                toggle(
                    "page_layout.sheet_options.right_to_left",
                    "Sheet Right-to-Left",
                    "SR",
                    fluent("arrow_swap"),
                    act!(ra::ToggleRightToLeft),
                )
                .with(st::right_to_left)
                .says("Switch the sheet direction so that the first column is on the right side."),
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
                    act!(ra::TogglePrintGridlines),
                )
                .drawn("Print")
                .with(st::print_gridlines)
                .says("Print the lines between the cells."),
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
                    act!(ra::TogglePrintHeadings),
                )
                .drawn("Print")
                .with(st::print_headings)
                .says("Print the row numbers and column letters."),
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
                Large("right_to_left"),
                Separator,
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
