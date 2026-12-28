//! The Home tab.

use super::*;

pub const HOME: Tab = Tab {
    id: "home",
    label: "Home",
    keytip: "H",
    context: None,
    steps: steps::HOME,
    groups: &[
        Group {
            id: "home.clipboard",
            label: "Clipboard",
            keytip: "ZL",
            icon: fluent("clipboard_paste"),
            controls: &[
                split(
                    "home.clipboard.paste",
                    "Paste",
                    "V",
                    fluent("clipboard_paste"),
                    act!(wb::Paste),
                    ra::paste_menu,
                )
                .with(st::always)
                .says("Put what was copied or cut at the selection."),
                button(
                    "home.clipboard.cut",
                    "Cut",
                    "X",
                    fluent("cut"),
                    act!(wb::Cut),
                )
                .with(st::always)
                .says("Take the selection away, to paste it elsewhere."),
                split(
                    "home.clipboard.copy",
                    "Copy",
                    "C",
                    fluent("copy"),
                    act!(wb::Copy),
                    |_| {
                        vec![
                            MenuItem::action("Copy", wb::Copy),
                            MenuItem::action("Copy as Picture\u{2026}", ra::CopyAsPicture),
                        ]
                    },
                )
                .with(st::always)
                .says("Copy the selection, to paste it elsewhere."),
                toggle(
                    "home.clipboard.format_painter",
                    "Format Painter",
                    "FP",
                    fluent("paint_brush"),
                    act!(ra::FormatPainter),
                )
                .with(st::painter)
                .says("Copy the selection's formats to the cells selected next; double-click to keep painting."),
            ],
            launcher: Some(
                launcher(
                    "home.clipboard.launcher",
                    "Office Clipboard...",
                    "FO",
                    act!(ra::OfficeClipboard),
                )
                .with(st::office_clipboard)
                .says("Show the pane of the last things copied, to paste any of them."),
            ),
            templates: &[
                Template(&[
                    Large("paste"),
                    Stack(3, &[Lab("cut"), Lab("copy"), Lab("format_painter")]),
                ]),
                Template(&[
                    Large("paste"),
                    Stack(3, &[Ico("cut"), Ico("copy"), Ico("format_painter")]),
                ]),
            ],
        },
        Group {
            id: "home.font",
            label: "Font",
            keytip: "ZF",
            icon: fluent("text_font"),
            controls: &[
                new(
                    "home.font.font",
                    "Font",
                    "FF",
                    Kind::Combo {
                        menu: ra::font_menu,
                        widths: &[120., 100.],
                    },
                    Icon::None,
                    Run::Menu,
                )
                .with(st::font)
                .says("Choose the font of the text."),
                new(
                    "home.font.font_size",
                    "Font Size",
                    "FS",
                    Kind::Combo {
                        menu: |_| ra::font_size_menu(),
                        widths: &[360. / 7.],
                    },
                    Icon::None,
                    Run::Menu,
                )
                .with(st::font_size)
                .says("Choose the size of the text."),
                button(
                    "home.font.increase_font_size",
                    "Increase Font Size",
                    "FG",
                    fluent("font_increase"),
                    act!(ra::IncreaseFontSize),
                )
                .with(st::fonts)
                .says("Make the text a size larger."),
                button(
                    "home.font.decrease_font_size",
                    "Decrease Font Size",
                    "FK",
                    fluent("font_decrease"),
                    act!(ra::DecreaseFontSize),
                )
                .with(st::fonts)
                .says("Make the text a size smaller."),
                toggle(
                    "home.font.bold",
                    "Bold",
                    "1",
                    fluent("text_bold"),
                    act!(ra::ToggleBold),
                )
                .with(st::bold)
                .says("Make the text bold."),
                toggle(
                    "home.font.italic",
                    "Italic",
                    "2",
                    fluent("text_italic"),
                    act!(ra::ToggleItalic),
                )
                .with(st::italic)
                .says("Slant the text."),
                split(
                    "home.font.underline",
                    "Underline",
                    "3",
                    fluent("text_underline"),
                    act!(ra::ToggleUnderline),
                    |_| {
                        vec![
                            MenuItem::action("Underline", ra::ToggleUnderline),
                            MenuItem::action("Double Underline", ra::ToggleDoubleUnderline),
                        ]
                    },
                )
                .with(st::underline)
                .says("Draw a line under the text."),
                split(
                    "home.font.borders",
                    "Borders",
                    "B",
                    fluent("border_bottom"),
                    act!(ra::BorderBottom),
                    |_| ra::borders_menu(),
                )
                .says("Draw borders around the selected cells."),
                split(
                    "home.font.fill_color",
                    "Fill Color",
                    "H",
                    Icon::Accent {
                        base: "color_fill",
                        accent: "color_fill_accent",
                    },
                    act!(ra::FillYellow),
                    |_| ra::fill_color_menu(),
                )
                .says("Colour the background of the selected cells."),
                split(
                    "home.font.font_color",
                    "Font Color",
                    "FC",
                    Icon::Accent {
                        base: "text_color",
                        accent: "text_color_accent",
                    },
                    act!(ra::FontColorRed),
                    |_| ra::font_color_menu(),
                )
                .with(st::fonts)
                .says("Colour the text."),
            ],
            launcher: Some(
                launcher(
                    "home.font.launcher",
                    "Format Cell Font",
                    "FN",
                    act!(ra::FormatCellsOn {
                        page: ra::FormatCellsPage::Font
                    }),
                )
                .with(st::fonts)
                .says("Open Format Cells on its Font page."),
            ),
            templates: &[
                Template(&[Rows(&[
                    &[
                        Field("font", 0),
                        Field("font_size", 0),
                        Ico("increase_font_size"),
                        Ico("decrease_font_size"),
                    ],
                    &[
                        Ico("bold"),
                        Ico("italic"),
                        Ico("underline"),
                        Gap,
                        Ico("borders"),
                        Gap,
                        Ico("fill_color"),
                        Ico("font_color"),
                    ],
                ])]),
                Template(&[Rows(&[
                    &[Field("font", 1), Field("font_size", 0)],
                    &[
                        Ico("bold"),
                        Ico("italic"),
                        Ico("underline"),
                        Gap,
                        Ico("increase_font_size"),
                        Ico("decrease_font_size"),
                    ],
                    &[Ico("borders"), Gap, Ico("fill_color"), Ico("font_color")],
                ])]),
            ],
        },
        Group {
            id: "home.alignment",
            label: "Alignment",
            keytip: "ZA",
            icon: fluent("text_align_left"),
            controls: &[
                toggle(
                    "home.alignment.top_align",
                    "Top Align",
                    "AT",
                    fluent("align_top"),
                    act!(ra::AlignTop),
                )
                .with(st::align_top)
                .says("Put the contents at the top of the cell."),
                toggle(
                    "home.alignment.middle_align",
                    "Middle Align",
                    "AM",
                    fluent("align_center_vertical"),
                    act!(ra::AlignMiddle),
                )
                .with(st::align_middle)
                .says("Put the contents midway between the top and the bottom of the cell."),
                toggle(
                    "home.alignment.bottom_align",
                    "Bottom Align",
                    "AB",
                    fluent("align_bottom"),
                    act!(ra::AlignBottom),
                )
                .with(st::align_bottom)
                .says("Put the contents at the bottom of the cell."),
                dropdown(
                    "home.alignment.orientation",
                    "Orientation",
                    "FQ",
                    fluent("text_direction_rotate_315_right"),
                    |f| ra::orientation_menu(f.rotation),
                )
                .says("Turn the text to an angle, on its side or letter under letter."),
                toggle(
                    "home.alignment.align_left",
                    "Align Left",
                    "AL",
                    fluent("text_align_left"),
                    act!(ra::AlignLeft),
                )
                .with(st::align_left)
                .says("Put the contents at the left of the cell."),
                toggle(
                    "home.alignment.center",
                    "Center",
                    "AC",
                    fluent("text_align_center"),
                    act!(ra::AlignCenter),
                )
                .with(st::align_center)
                .says("Centre the contents in the cell."),
                toggle(
                    "home.alignment.align_right",
                    "Align Right",
                    "AR",
                    fluent("text_align_right"),
                    act!(ra::AlignRight),
                )
                .with(st::align_right)
                .says("Put the contents at the right of the cell."),
                button(
                    "home.alignment.decrease_indent",
                    "Decrease Indent",
                    "5",
                    fluent("text_indent_decrease"),
                    act!(ra::DecreaseIndent),
                )
                .says("Move the contents closer to the cell's edge."),
                button(
                    "home.alignment.increase_indent",
                    "Increase Indent",
                    "6",
                    fluent("text_indent_increase"),
                    act!(ra::IncreaseIndent),
                )
                .says("Move the contents farther from the cell's edge."),
                toggle(
                    "home.alignment.wrap_text",
                    "Wrap Text",
                    "W",
                    fluent("text_wrap"),
                    act!(ra::ToggleWrap),
                )
                .with(st::wrap)
                .says("Show long text on several lines in the cell."),
                split(
                    "home.alignment.merge_center",
                    "Merge & Center",
                    "M",
                    fluent("table_cells_merge"),
                    act!(ra::MergeAndCenter),
                    |_| ra::merge_menu(),
                )
                .with(st::merged)
                .says("Join the selected cells into one and centre what it holds."),
            ],
            launcher: Some(
                launcher(
                    "home.alignment.launcher",
                    "Format Cell Alignment",
                    "FA",
                    act!(ra::FormatCellsOn {
                        page: ra::FormatCellsPage::Alignment
                    }),
                )
                .says("Open Format Cells on its Alignment page."),
            ),
            templates: &[
                Template(&[
                    Rows(&[
                        &[
                            Ico("top_align"),
                            Ico("middle_align"),
                            Ico("bottom_align"),
                            Gap,
                            Ico("orientation"),
                        ],
                        &[
                            Ico("align_left"),
                            Ico("center"),
                            Ico("align_right"),
                            Gap,
                            Ico("decrease_indent"),
                            Ico("increase_indent"),
                        ],
                    ]),
                    Separator,
                    Stack(2, &[Lab("wrap_text"), Lab("merge_center")]),
                ]),
                Template(&[
                    Rows(&[
                        &[
                            Ico("top_align"),
                            Ico("middle_align"),
                            Ico("bottom_align"),
                            Ico("orientation"),
                        ],
                        &[
                            Ico("align_left"),
                            Ico("center"),
                            Ico("align_right"),
                            Ico("decrease_indent"),
                            Ico("increase_indent"),
                        ],
                    ]),
                    Separator,
                    Stack(2, &[Ico("wrap_text"), Ico("merge_center")]),
                ]),
                Template(&[Rows(&[
                    &[
                        Ico("top_align"),
                        Ico("middle_align"),
                        Ico("bottom_align"),
                        Ico("wrap_text"),
                    ],
                    &[
                        Ico("align_left"),
                        Ico("center"),
                        Ico("align_right"),
                        Ico("merge_center"),
                    ],
                    &[
                        Ico("decrease_indent"),
                        Ico("increase_indent"),
                        Gap,
                        Ico("orientation"),
                    ],
                ])]),
            ],
        },
        Group {
            id: "home.number",
            label: "Number",
            keytip: "ZN",
            icon: fluent("number_symbol"),
            controls: &[
                new(
                    "home.number.number_format",
                    "Number Format",
                    "N",
                    Kind::Combo {
                        menu: |_| ra::number_format_menu(),
                        widths: &[1072. / 7., 668. / 7.],
                    },
                    Icon::None,
                    Run::Menu,
                )
                .with(st::number_format)
                .says("Choose how numbers, dates and times are shown."),
                split(
                    "home.number.accounting",
                    "Accounting Number Format",
                    "AN",
                    fluent("money"),
                    act!(ra::FormatAccounting),
                    |_| {
                        vec![
                            MenuItem::action("$ English (United States)", ra::FormatAccounting),
                            MenuItem::action("More Accounting Formats\u{2026}", ra::FormatCells),
                        ]
                    },
                )
                .says("Show the number as an amount of money, the signs in line down the column."),
                button(
                    "home.number.percent",
                    "Percent Style",
                    "P",
                    fluent("text_percent"),
                    act!(wb::FormatPercent),
                )
                .says("Show the number as a percentage."),
                button(
                    "home.number.comma",
                    "Comma Style",
                    "K",
                    fluent("comma"),
                    act!(ra::FormatComma),
                )
                .says("Show the number with a thousands separator and two decimals."),
                button(
                    "home.number.increase_decimal",
                    "Increase Decimal",
                    "0",
                    fluent("decimal_arrow_right"),
                    act!(wb::IncreaseDecimal),
                )
                .says("Show one more decimal place."),
                button(
                    "home.number.decrease_decimal",
                    "Decrease Decimal",
                    "9",
                    fluent("decimal_arrow_left"),
                    act!(wb::DecreaseDecimal),
                )
                .says("Show one decimal place fewer."),
            ],
            launcher: Some(
                launcher(
                    "home.number.launcher",
                    "Format Cell Number",
                    "FM",
                    act!(ra::FormatCells),
                )
                .says("Open Format Cells on its Number page."),
            ),
            templates: &[
                Template(&[Rows(&[
                    &[Field("number_format", 0)],
                    &[
                        Ico("accounting"),
                        Ico("percent"),
                        Ico("comma"),
                        Gap,
                        Ico("increase_decimal"),
                        Ico("decrease_decimal"),
                    ],
                ])]),
                Template(&[Rows(&[
                    &[Field("number_format", 1)],
                    &[Ico("accounting"), Ico("percent"), Ico("comma")],
                    &[Ico("increase_decimal"), Ico("decrease_decimal")],
                ])]),
            ],
        },
        Group {
            id: "home.styles",
            label: "Styles",
            keytip: "ZS",
            icon: fluent("paint_brush"),
            controls: &[
                dropdown(
                    "home.styles.conditional_formatting",
                    "Conditional Formatting",
                    "L",
                    zcel("conditional_formatting"),
                    |_| ra::conditional_menu(),
                )
                .says("Format cells by what they hold: highlights, colour scales, bars, icons."),
                dropdown(
                    "home.styles.format_as_table",
                    "Format as Table",
                    "T",
                    fluent("table"),
                    |_| vec![MenuItem::action("Table\u{2026}", ra::InsertTable)],
                )
                .says("Make the range a table, with headers, filters and a style."),
                new(
                    "home.styles.cell_styles",
                    "Cell Styles",
                    "J",
                    Kind::Gallery {
                        columns: &[5, 4, 3, 2],
                        item: 740. / 7.,
                    },
                    fluent("color"),
                    act!(ra::CellStyles),
                )
                .says("Choose a look with a name, which its cells follow when it changes."),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Large("conditional_formatting"),
                    Large("format_as_table"),
                    Gallery("cell_styles", 0),
                ]),
                Template(&[
                    Large("conditional_formatting"),
                    Large("format_as_table"),
                    Gallery("cell_styles", 1),
                ]),
                Template(&[
                    Large("conditional_formatting"),
                    Large("format_as_table"),
                    Gallery("cell_styles", 2),
                ]),
                Template(&[
                    Large("conditional_formatting"),
                    Large("format_as_table"),
                    Gallery("cell_styles", 3),
                ]),
                Template(&[
                    Large("conditional_formatting"),
                    Large("format_as_table"),
                    Large("cell_styles"),
                ]),
                Template(&[Stack(
                    3,
                    &[
                        Lab("conditional_formatting"),
                        Lab("format_as_table"),
                        Lab("cell_styles"),
                    ],
                )]),
            ],
        },
        Group {
            id: "home.cells",
            label: "Cells",
            keytip: "ZC",
            icon: fluent("table_cell_add"),
            controls: &[
                split(
                    "home.cells.insert",
                    "Insert",
                    "I",
                    fluent("table_cell_add"),
                    act!(wb::InsertLines),
                    |_| {
                        vec![
                            MenuItem::action("Insert Cells\u{2026}", ra::InsertCells),
                            MenuItem::action("Insert Cells, Shift Right", wb::InsertCellsRight),
                            MenuItem::action("Insert Cells, Shift Down", wb::InsertCellsDown),
                            MenuItem::action("Insert Sheet Rows", wb::InsertRows),
                            MenuItem::action("Insert Sheet Columns", wb::InsertColumns),
                            MenuItem::action("Insert Sheet", wb::InsertSheet),
                        ]
                    },
                )
                .says("Insert cells, rows, columns or a sheet."),
                split(
                    "home.cells.delete",
                    "Delete",
                    "D",
                    fluent("table_cell_cross"),
                    act!(wb::DeleteLines),
                    |_| {
                        vec![
                            MenuItem::action("Delete Cells\u{2026}", ra::DeleteCells),
                            MenuItem::action("Delete Cells, Shift Left", wb::DeleteCellsLeft),
                            MenuItem::action("Delete Cells, Shift Up", wb::DeleteCellsUp),
                            MenuItem::action("Delete Sheet Rows", wb::DeleteRows),
                            MenuItem::action("Delete Sheet Columns", wb::DeleteColumns),
                            MenuItem::action("Delete Sheet", wb::DeleteSheet),
                        ]
                    },
                )
                .says("Delete cells, rows, columns or the sheet."),
                dropdown(
                    "home.cells.format",
                    "Format",
                    "O",
                    fluent("table_settings"),
                    format_menu,
                )
                .with(st::fonts)
                .says("Size and hide rows and columns; rename, colour and protect the sheet."),
            ],
            launcher: None,
            templates: &[
                Template(&[Large("insert"), Large("delete"), Large("format")]),
                Template(&[Stack(3, &[Lab("insert"), Lab("delete"), Lab("format")])]),
            ],
        },
        Group {
            id: "home.editing",
            label: "Editing",
            keytip: "ZE",
            icon: fluent("search"),
            controls: &[
                split(
                    "home.editing.autosum",
                    "AutoSum",
                    "U",
                    fluent("autosum"),
                    act!(ra::AutoSum),
                    |_| ra::autosum_menu(),
                )
                .says("Add up the numbers above or beside the cell; the list has Average, Count, Max and Min."),
                dropdown(
                    "home.editing.fill",
                    "Fill",
                    "FI",
                    fluent("arrow_down"),
                    |f| {
                        vec![
                            MenuItem::action("Down", wb::FillDown),
                            MenuItem::action("Right", wb::FillRight),
                            MenuItem::action("Up", ra::FillUp),
                            MenuItem::action("Left", ra::FillLeft),
                            // For sheets grouped, as in Excel.
                            MenuItem::action("Across Worksheets\u{2026}", ra::FillAcrossWorksheets)
                                .disabled(!f.grouped),
                            MenuItem::action("Series\u{2026}", ra::FillSeries),
                            // Greyed in a group, as in Excel.
                            MenuItem::action("Justify", ra::FillJustify).disabled(f.grouped),
                            MenuItem::action("Flash Fill", ra::FlashFill).disabled(f.grouped),
                        ]
                    },
                )
                .says("Copy the first cell of the selection into the rest."),
                dropdown("home.editing.clear", "Clear", "E", fluent("eraser"), |f| {
                    // Excel leaves Clear All enabled during an entry; zcel's
                    // does nothing then, so it is disabled.
                    let items = vec![
                        MenuItem::action("Clear All", wb::ClearAll),
                        MenuItem::action("Clear Formats", ra::ClearFormatting),
                        MenuItem::action("Clear Contents", wb::ClearContents),
                        MenuItem::action("Clear Comments and Notes", ra::ClearNotes),
                        MenuItem::action("Clear Hyperlinks", ra::RemoveHyperlink),
                    ];
                    during_entry(f, items, &[])
                })
                .with(st::always)
                .says("Take away the contents, the formats or both."),
                dropdown(
                    "home.editing.sort_filter",
                    "Sort & Filter",
                    "S",
                    fluent("arrow_sort"),
                    |f| {
                        vec![
                            MenuItem::action("Sort A to Z", wb::SortAscending),
                            MenuItem::action("Sort Z to A", wb::SortDescending),
                            MenuItem::action("Custom Sort\u{2026}", ra::SortDialog),
                            MenuItem::separator(),
                            MenuItem::action("Filter", wb::ToggleFilter),
                            MenuItem::action("Clear", ra::ClearFilter)
                                .disabled(!f.can_clear_filter),
                            MenuItem::action("Reapply", ra::ReapplyFilter)
                                .disabled(!f.can_reapply_filter),
                        ]
                    },
                )
                .says("Put the rows in order, or show only those that match."),
                dropdown(
                    "home.editing.find_select",
                    "Find & Select",
                    "FD",
                    fluent("search"),
                    |f| {
                        let items = vec![
                            MenuItem::action("Find\u{2026}", wb::Find),
                            MenuItem::action("Replace\u{2026}", wb::Replace),
                            MenuItem::action("Go To\u{2026}", wb::GoTo),
                            MenuItem::action("Go To Special\u{2026}", ra::GoToSpecial),
                            MenuItem::separator(),
                            MenuItem::action(
                                "Formulas",
                                ra::SelectSpecial {
                                    what: zcel_core::SpecialCells::Formulas(zcel_core::SpecialValues::ALL),
                                },
                            ),
                            MenuItem::action(
                                "Notes",
                                ra::SelectSpecial {
                                    what: zcel_core::SpecialCells::Notes,
                                },
                            ),
                            MenuItem::action(
                                "Conditional Formatting",
                                ra::SelectSpecial {
                                    what: zcel_core::SpecialCells::Conditional { same: false },
                                },
                            ),
                            MenuItem::action(
                                "Constants",
                                ra::SelectSpecial {
                                    what: zcel_core::SpecialCells::Constants(zcel_core::SpecialValues::ALL),
                                },
                            ),
                            MenuItem::action(
                                "Data Validation",
                                ra::SelectSpecial {
                                    what: zcel_core::SpecialCells::Validation { same: false },
                                },
                            ),
                            MenuItem::separator(),
                            // Excel greys it in a group of sheets.
                            MenuItem::action("Select Objects", ra::SelectObjects)
                                .checked(f.selects_objects)
                                .disabled(f.grouped || f.on_chart_sheet),
                            MenuItem::action("Selection Pane\u{2026}", ra::ToggleSelectionPane),
                        ];
                        // Find and Replace end the entry, as Ctrl+F does.
                        during_entry(f, items, &["Find\u{2026}", "Replace\u{2026}"])
                    },
                )
                .with(st::always)
                .says("Find text, replace it, or go to a cell."),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Stack(3, &[Lab("autosum"), Lab("fill"), Lab("clear")]),
                    Large("sort_filter"),
                    Large("find_select"),
                ]),
                Template(&[
                    Stack(3, &[Ico("autosum"), Ico("fill"), Ico("clear")]),
                    Large("sort_filter"),
                    Large("find_select"),
                ]),
                Template(&[Stack(
                    3,
                    &[
                        Ico("autosum"),
                        Ico("fill"),
                        Ico("clear"),
                        Ico("sort_filter"),
                        Ico("find_select"),
                    ],
                )]),
            ],
        },
    ],
};

/// Home > Cells > Format.
/// The Format menu. During an entry Excel leaves only Format Cells
/// enabled, which then opens on the Font page, as the Font group's
/// launcher does.
fn format_menu(f: &Facts) -> Vec<MenuItem> {
    if f.editing {
        let items = format_items(f)
            .into_iter()
            .map(|item| match item {
                MenuItem::Action { ref name, .. } if name.as_ref() == "Format Cells\u{2026}" => {
                    MenuItem::action(
                        "Format Cells\u{2026}",
                        ra::FormatCellsOn {
                            page: ra::FormatCellsPage::Font,
                        },
                    )
                }
                other => other,
            })
            .collect();
        return during_entry(f, items, &["Format Cells\u{2026}"]);
    }
    format_items(f)
}

fn format_items(f: &Facts) -> Vec<MenuItem> {
    vec![
        MenuItem::action("Row Height\u{2026}", ra::RowHeightDialog),
        MenuItem::action("AutoFit Row Height", ra::AutoFitRowHeight),
        MenuItem::action("Column Width\u{2026}", ra::ColumnWidthDialog),
        MenuItem::action("AutoFit Column Width", ra::AutoFitColumnWidth),
        MenuItem::action("Default Width\u{2026}", ra::DefaultWidthDialog),
        MenuItem::separator(),
        MenuItem::submenu(gpui::Menu {
            disabled: false,
            name: "Hide & Unhide".into(),
            items: vec![
                MenuItem::action("Hide Rows", wb::HideRows),
                MenuItem::action("Hide Columns", wb::HideColumns),
                MenuItem::action("Hide Sheet", ra::HideSheet),
                MenuItem::separator(),
                MenuItem::action("Unhide Rows", wb::UnhideRows),
                MenuItem::action("Unhide Columns", wb::UnhideColumns),
                MenuItem::action("Unhide Sheet\u{2026}", ra::UnhideSheets),
            ],
        }),
        MenuItem::separator(),
        MenuItem::action("Rename Sheet", wb::RenameSheet),
        MenuItem::action("Move or Copy Sheet\u{2026}", ra::MoveOrCopySheet),
        MenuItem::action("Duplicate Sheet", ra::DuplicateSheet),
        ra::tab_color_item(),
        MenuItem::separator(),
        if f.sheet_protected {
            MenuItem::action("Unprotect Sheet\u{2026}", ra::UnprotectSheet)
        } else {
            MenuItem::action("Protect Sheet\u{2026}", ra::ProtectSheet)
        }
        .disabled(f.grouped),
        MenuItem::action("Lock Cell", ra::ToggleLocked),
        MenuItem::action("Format Cells\u{2026}", ra::FormatCells),
    ]
}
