//! The View tab. Left out: Sheet View (co-authoring), Macros (zcel has
//! none of its commands), Data Type Icons.

use super::*;

pub const VIEW: Tab = Tab {
    id: "view",
    label: "View",
    keytip: "W",
    context: None,
    steps: steps::VIEW,
    groups: &[
        Group {
            id: "view.workbook_views",
            label: "Workbook Views",
            keytip: "ZV",
            icon: fluent("table"),
            controls: &[
                toggle(
                    "view.workbook_views.normal",
                    "Normal",
                    "L",
                    fluent("table"),
                    act!(ra::ViewNormal),
                )
                .with(st::normal_view)
                .says("See the sheet in the normal view."),
                toggle(
                    "view.workbook_views.page_break_preview",
                    "Page Break Preview",
                    "I",
                    fluent("document_page_break"),
                    act!(ra::ViewPageBreakPreview),
                )
                .with(st::break_preview)
                .says("See where the pages will break when the sheet is printed, and drag the breaks."),
                toggle(
                    "view.workbook_views.page_layout",
                    "Page Layout",
                    "P",
                    fluent("document_one_page"),
                    act!(ra::ViewPageLayout),
                )
                .with(st::page_layout_view)
                .says("See the sheet as the pages it prints on, with their margins, headers and footers."),
                button(
                    "view.workbook_views.custom_views",
                    "Custom Views...",
                    "C",
                    zcel("custom_views"),
                    act!(ra::OpenCustomViews),
                )
                .with(st::custom_views)
                .says("Keep how the workbook is looked at under a name, and go back to it."),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Large("normal"),
                    Large("page_break_preview"),
                    Large("page_layout"),
                    Large("custom_views"),
                ]),
                Template(&[
                    Large("normal"),
                    Large("page_break_preview"),
                    Stack(2, &[Lab("page_layout"), Lab("custom_views")]),
                ]),
                Template(&[
                    Large("normal"),
                    Large("page_break_preview"),
                    Stack(2, &[Ico("page_layout"), Ico("custom_views")]),
                ]),
            ],
        },
        Group {
            id: "view.show",
            label: "Show",
            keytip: "ZS",
            icon: fluent("eye"),
            controls: &[
                toggle(
                    "view.show.navigation",
                    "Navigation",
                    "K",
                    fluent("panel_left"),
                    act!(ra::ToggleNavigation),
                )
                .with(st::navigation)
                .says("List the sheets and what is on them, to go to."),
                check("view.show.ruler", "Ruler", "R", act!(ra::ToggleRuler))
                    .with(st::ruler)
                    .says("Show the rulers of Page Layout view."),
                check(
                    "view.show.gridlines",
                    "Gridlines",
                    "VG",
                    act!(wb::ToggleGridlines),
                )
                .with(st::gridlines)
                .says("Show the lines between the cells."),
                check(
                    "view.show.formula_bar",
                    "Formula Bar",
                    "VF",
                    act!(ra::ToggleFormulaBar),
                )
                .with(st::formula_bar)
                .says("Show the formula bar, to see and edit what a cell holds."),
                check(
                    "view.show.headings",
                    "Headings",
                    "VH",
                    act!(ra::ToggleHeadings),
                )
                .with(st::headings)
                .says("Show the row numbers and column letters."),
                split(
                    "view.show.focus_cell",
                    "Focus Cell",
                    "E",
                    zcel("focus_cell"),
                    act!(ra::ToggleFocusCell),
                    |f| ra::focus_cell_menu(f.focus_cell),
                )
                .with(st::focus_cell)
                .says("Shade the row and column of the active cell."),
            ],
            launcher: None,
            templates: &[Template(&[
                Large("navigation"),
                Stack(
                    3,
                    &[
                        Lab("ruler"),
                        Lab("gridlines"),
                        Lab("formula_bar"),
                        Lab("headings"),
                        Lab("focus_cell"),
                    ],
                ),
            ])],
        },
        Group {
            id: "view.zoom",
            label: "Zoom",
            keytip: "ZZ",
            icon: fluent("zoom_in"),
            controls: &[
                button(
                    "view.zoom.zoom",
                    "Zoom...",
                    "Q",
                    fluent("zoom_in"),
                    act!(ra::OpenZoom),
                )
                .says("Choose how large the sheet is shown."),
                button(
                    "view.zoom.zoom_100",
                    "100%",
                    "J",
                    zcel("zoom_100"),
                    act!(ra::ZoomActual),
                )
                .says("Show the sheet at its actual size."),
                toggle(
                    "view.zoom.zoom_to_selection",
                    "Zoom to Selection",
                    "G",
                    fluent("zoom_fit"),
                    act!(ra::ZoomToSelection),
                )
                .says("Zoom so that the selected cells fill the window."),
            ],
            launcher: None,
            templates: &[Template(&[
                Large("zoom"),
                Large("zoom_100"),
                Large("zoom_to_selection"),
            ])],
        },
        Group {
            id: "view.window",
            label: "Window",
            keytip: "ZW",
            icon: fluent("window_multiple"),
            controls: &[
                button(
                    "view.window.new_window",
                    "New Window",
                    "N",
                    fluent("window_new"),
                    act!(ra::NewWindowOnBook),
                )
                .says("Open another window on this workbook."),
                button(
                    "view.window.arrange_all",
                    "Arrange All",
                    "A",
                    fluent("window_multiple"),
                    act!(ra::ArrangeAll),
                )
                .with(st::place_windows)
                .says("Place the open windows next to each other or in a cascade."),
                dropdown(
                    "view.window.freeze_panes",
                    "Freeze Panes",
                    "F",
                    fluent("table_freeze_column_and_row"),
                    |f| {
                        vec![
                            if f.frozen {
                                MenuItem::action("Unfreeze Panes", wb::UnfreezePanes)
                            } else {
                                MenuItem::action("Freeze Panes", wb::FreezePanes)
                            },
                            MenuItem::action("Freeze Top Row", wb::FreezeTopRow),
                            MenuItem::action("Freeze First Column", wb::FreezeFirstColumn),
                        ]
                    },
                )
                .with(st::panes)
                .says("Keep rows and columns in view while the rest scrolls."),
                toggle(
                    "view.window.split",
                    "Split",
                    "S",
                    fluent("split_horizontal"),
                    Run::Action(|f| {
                        if f.split {
                            Box::new(ra::RemoveSplit)
                        } else {
                            Box::new(ra::SplitPanes)
                        }
                    }),
                )
                .with(st::split)
                .says("Split the window into panes that scroll apart."),
                button(
                    "view.window.hide",
                    "Hide",
                    "H",
                    fluent("eye_off"),
                    act!(ra::HideWindow),
                )
                .with(st::place_windows)
                .says("Take this window off the screen, still open."),
                button(
                    "view.window.unhide",
                    "Unhide...",
                    "U",
                    fluent("eye"),
                    act!(ra::UnhideWindow),
                )
                .with(st::unhide_window)
                .says("Show a window that was hidden."),
                toggle(
                    "view.window.view_side_by_side",
                    "View Side by Side",
                    "B",
                    fluent("layout_column_two"),
                    act!(ra::ViewSideBySide),
                )
                .with(st::side_by_side)
                .says("Compare two windows, one above the other."),
                toggle(
                    "view.window.synchronous_scrolling",
                    "Synchronous Scrolling",
                    "VS",
                    fluent("arrow_sync"),
                    act!(ra::SynchronousScrolling),
                )
                .with(st::scroll_together)
                .says("Scroll the two windows side by side together."),
                button(
                    "view.window.reset_window_position",
                    "Reset Window Position",
                    "T",
                    fluent("arrow_reset"),
                    act!(ra::ResetWindowPosition),
                )
                .with(st::reset_position)
                .says("Give the two windows side by side the same room again."),
                dropdown(
                    "view.window.switch_windows",
                    "Switch Windows",
                    "W",
                    fluent("window_multiple"),
                    |f| ra::switch_menu(&f.windows),
                )
                .with(st::always)
                .says("Go to another window."),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Large("new_window"),
                    Large("arrange_all"),
                    Large("freeze_panes"),
                    Stack(3, &[Lab("split"), Lab("hide"), Lab("unhide")]),
                    Separator,
                    Stack(
                        3,
                        &[
                            Lab("view_side_by_side"),
                            Lab("synchronous_scrolling"),
                            Lab("reset_window_position"),
                        ],
                    ),
                    Separator,
                    Large("switch_windows"),
                ]),
                Template(&[
                    Stack(
                        3,
                        &[
                            Lab("new_window"),
                            Lab("arrange_all"),
                            Lab("freeze_panes"),
                            Lab("split"),
                            Lab("hide"),
                            Lab("unhide"),
                        ],
                    ),
                    Separator,
                    Stack(
                        3,
                        &[
                            Ico("view_side_by_side"),
                            Ico("synchronous_scrolling"),
                            Ico("reset_window_position"),
                        ],
                    ),
                    Separator,
                    Large("switch_windows"),
                ]),
                Template(&[
                    Stack(
                        3,
                        &[
                            Lab("new_window"),
                            Lab("arrange_all"),
                            Lab("freeze_panes"),
                            Ico("split"),
                            Ico("hide"),
                            Ico("unhide"),
                        ],
                    ),
                    Separator,
                    Stack(
                        3,
                        &[
                            Ico("view_side_by_side"),
                            Ico("synchronous_scrolling"),
                            Ico("reset_window_position"),
                        ],
                    ),
                    Separator,
                    Large("switch_windows"),
                ]),
            ],
        },
    ],
};
