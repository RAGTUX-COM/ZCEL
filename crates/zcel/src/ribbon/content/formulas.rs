//! The Formulas tab. Left out: Python (Microsoft's cloud).

use zcel_core::formula::Category;

use super::*;

/// The More Functions menu: the categories without a button of their own.
fn more_functions(_: &Facts) -> Vec<MenuItem> {
    let mut items: Vec<MenuItem> = [
        Category::Statistical,
        Category::Engineering,
        Category::Information,
        Category::Compatibility,
        Category::Web,
    ]
    .into_iter()
    .map(|c| {
        MenuItem::submenu(gpui::Menu {
            name: c.label().into(),
            items: ra::function_menu(c),
            disabled: false,
        })
    })
    .collect();
    items.push(MenuItem::separator());
    items.push(MenuItem::action(
        "Insert Function\u{2026}",
        ra::InsertFunction,
    ));
    items
}

pub const FORMULAS: Tab = Tab {
    id: "formulas",
    label: "Formulas",
    keytip: "M",
    context: None,
    steps: steps::FORMULAS,
    groups: &[
        Group {
            id: "formulas.function_library",
            label: "Function Library",
            keytip: "ZL",
            icon: zcel("fx"),
            controls: &[
                button(
                    "formulas.function_library.insert_function",
                    "Insert Function...",
                    "F",
                    zcel("fx"),
                    act!(ra::InsertFunction),
                )
                .with(st::always)
                .says("Find a function and fill in its arguments."),
                split(
                    "formulas.function_library.autosum",
                    "AutoSum",
                    "U",
                    fluent("autosum"),
                    act!(ra::AutoSum),
                    |_| ra::autosum_menu(),
                )
                .says("Add up the numbers above or beside the cell; the list has Average, Count, Max and Min."),
                dropdown(
                    "formulas.function_library.recently_used",
                    "Recently Used",
                    "R",
                    fluent("book"),
                    |_| ra::recent_functions_menu(),
                )
                .with(st::always)
                .says("Choose from the functions used last."),
                dropdown(
                    "formulas.function_library.financial",
                    "Financial",
                    "I1",
                    fluent("money"),
                    |_| ra::function_menu(Category::Financial),
                )
                .with(st::always)
                .says("Put in a function for loans, investments or depreciation."),
                dropdown(
                    "formulas.function_library.logical",
                    "Logical",
                    "L",
                    fluent("book"),
                    |_| ra::function_menu(Category::Logical),
                )
                .with(st::always)
                .says("Put in a function that decides between values."),
                dropdown(
                    "formulas.function_library.text",
                    "Text",
                    "T",
                    fluent("book"),
                    |_| ra::function_menu(Category::Text),
                )
                .with(st::always)
                .says("Put in a function that works on text."),
                dropdown(
                    "formulas.function_library.date_time",
                    "Date & Time",
                    "E",
                    fluent("calendar_clock"),
                    |_| ra::function_menu(Category::DateTime),
                )
                .with(st::always)
                .says("Put in a function that works on dates or times."),
                dropdown(
                    "formulas.function_library.lookup_reference",
                    "Lookup & Reference",
                    "O",
                    fluent("book_search"),
                    |_| ra::function_menu(Category::LookupReference),
                )
                .with(st::always)
                .says("Put in a function that looks values up or works on references."),
                dropdown(
                    "formulas.function_library.math_trig",
                    "Math & Trig",
                    "G",
                    fluent("math_symbols"),
                    |_| ra::function_menu(Category::MathTrig),
                )
                .with(st::always)
                .says("Put in a function of arithmetic or trigonometry."),
                dropdown(
                    "formulas.function_library.more_functions",
                    "More Functions",
                    "Q",
                    fluent("book_open"),
                    more_functions,
                )
                .with(st::always)
                .says("Statistical, engineering, information, compatibility and web functions."),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Large("insert_function"),
                    Separator,
                    Large("autosum"),
                    Large("recently_used"),
                    Large("financial"),
                    Large("logical"),
                    Large("text"),
                    Large("date_time"),
                    Large("lookup_reference"),
                    Large("math_trig"),
                    Large("more_functions"),
                ]),
                // Excel keeps AutoSum large and sets the last two apart
                // on two rows.
                Template(&[
                    Large("insert_function"),
                    Separator,
                    Large("autosum"),
                    Stack(
                        3,
                        &[
                            Lab("recently_used"),
                            Lab("financial"),
                            Lab("logical"),
                            Lab("text"),
                            Lab("date_time"),
                            Lab("lookup_reference"),
                        ],
                    ),
                    Stack(2, &[Lab("math_trig"), Lab("more_functions")]),
                ]),
            ],
        },
        Group {
            id: "formulas.defined_names",
            label: "Defined Names",
            keytip: "ZN",
            icon: fluent("tag_multiple"),
            controls: &[
                button(
                    "formulas.defined_names.name_manager",
                    "Name Manager",
                    "N",
                    fluent("tag_multiple"),
                    act!(ra::NameManager),
                )
                .says("See, add, change and delete the names of the workbook."),
                split(
                    "formulas.defined_names.define_name",
                    "Define Name",
                    "M",
                    fluent("tag_add"),
                    act!(ra::DefineName),
                    |f| {
                        // Excel greys Apply Names while there are none,
                        // with an object selected and in a group.
                        let off = f.names.is_empty() || f.drawing || f.grouped || f.is_final;
                        vec![
                            MenuItem::action("Define Name\u{2026}", ra::DefineName),
                            MenuItem::action("Apply Names\u{2026}", ra::ApplyNames).disabled(off),
                        ]
                    },
                )
                .with(st::data_tool)
                .says("Give the selected cells a name to use in formulas."),
                dropdown(
                    "formulas.defined_names.use_in_formula",
                    "Use in Formula",
                    "S",
                    fluent("math_formula"),
                    |f| ra::use_in_formula_menu(&f.names),
                )
                .with(st::always)
                .says("Put a name of the workbook into the formula being typed."),
                button(
                    "formulas.defined_names.create_from_selection",
                    "Create from Selection...",
                    "C",
                    fluent("table_lightning"),
                    act!(ra::CreateFromSelection),
                )
                .with(st::data_tool)
                .says("Make names from the labels in the top row, the left column, the bottom row or the right column of the selection."),
            ],
            launcher: None,
            templates: &[Template(&[
                Large("name_manager"),
                Stack(
                    3,
                    &[
                        Lab("define_name"),
                        Lab("use_in_formula"),
                        Lab("create_from_selection"),
                    ],
                ),
            ])],
        },
        Group {
            id: "formulas.formula_auditing",
            label: "Formula Auditing",
            keytip: "ZF",
            icon: fluent("math_formula"),
            controls: &[
                button(
                    "formulas.formula_auditing.trace_precedents",
                    "Trace Precedents",
                    "P",
                    zcel("trace_precedents"),
                    act!(ra::TracePrecedents),
                )
                .says("Draw arrows from the cells this formula reads."),
                button(
                    "formulas.formula_auditing.trace_dependents",
                    "Trace Dependents",
                    "D",
                    zcel("trace_dependents"),
                    act!(ra::TraceDependents),
                )
                .says("Draw arrows to the formulas that read this cell."),
                split(
                    "formulas.formula_auditing.remove_arrows",
                    "Remove Arrows",
                    "A",
                    zcel("remove_arrows"),
                    act!(ra::RemoveArrows),
                    |_| ra::remove_arrows_menu(),
                )
                .says("Take the arrows off the sheet."),
                toggle(
                    "formulas.formula_auditing.show_formulas",
                    "Show Formulas",
                    "H",
                    zcel("fx"),
                    act!(wb::ToggleFormulas),
                )
                .with(st::formulas)
                .says("Show each formula in its cell in place of its result."),
                split(
                    "formulas.formula_auditing.error_checking",
                    "Error Checking...",
                    "K",
                    fluent("error_circle"),
                    act!(ra::ErrorChecking),
                    ra::error_checking_menu,
                )
                .says("Go through the cells that may hold an error."),
                button(
                    "formulas.formula_auditing.evaluate_formula",
                    "Evaluate Formula",
                    "V",
                    fluent("math_formula"),
                    act!(ra::EvaluateFormula),
                )
                .says("Work out the cell's formula one part at a time."),
                toggle(
                    "formulas.formula_auditing.watch_window",
                    "Watch Window",
                    "W",
                    fluent("glasses"),
                    act!(ra::WatchWindow),
                )
                .with(st::watch_window)
                .says("Show the window that lists the watched cells and their values."),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Stack(
                        3,
                        &[
                            Lab("trace_precedents"),
                            Lab("trace_dependents"),
                            Lab("remove_arrows"),
                            Lab("show_formulas"),
                            Lab("error_checking"),
                            Lab("evaluate_formula"),
                        ],
                    ),
                    Separator,
                    Large("watch_window"),
                ]),
                Template(&[
                    Stack(
                        3,
                        &[
                            Lab("trace_precedents"),
                            Lab("trace_dependents"),
                            Lab("remove_arrows"),
                            Ico("show_formulas"),
                            Ico("error_checking"),
                            Ico("evaluate_formula"),
                        ],
                    ),
                    Separator,
                    Large("watch_window"),
                ]),
            ],
        },
        Group {
            id: "formulas.calculation",
            label: "Calculation",
            keytip: "ZC",
            icon: fluent("calculator"),
            controls: &[
                dropdown(
                    "formulas.calculation.calculation_options",
                    "Calculation Options",
                    "X",
                    fluent("calculator"),
                    |f| ra::calculation_menu(f.calculation),
                )
                .says("Choose when formulas are worked out."),
                button(
                    "formulas.calculation.calculate_now",
                    "Calculate Now",
                    "B",
                    fluent("calculator_arrow_clockwise"),
                    act!(ra::CalculateNow),
                )
                .with(st::calculates)
                .says("Work out every formula that is out of date."),
                button(
                    "formulas.calculation.calculate_sheet",
                    "Calculate Sheet",
                    "J",
                    zcel("calculate_sheet"),
                    act!(ra::CalculateSheet),
                )
                .with(st::calculates)
                .says("Work out the formulas of this sheet."),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Large("calculation_options"),
                    Stack(2, &[Lab("calculate_now"), Lab("calculate_sheet")]),
                ]),
                Template(&[
                    Large("calculation_options"),
                    Stack(2, &[Ico("calculate_now"), Ico("calculate_sheet")]),
                ]),
            ],
        },
    ],
};
