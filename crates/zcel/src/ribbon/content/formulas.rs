//! The Formulas tab. Left out: Function Library (zcel has no Insert
//! Function dialog or function menus yet) and Python (Microsoft's cloud).

use super::*;

pub const FORMULAS: Tab = Tab {
    id: "formulas",
    label: "Formulas",
    keytip: "M",
    context: None,
    steps: steps::FORMULAS,
    groups: &[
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
                    Run::Missing,
                    no_menu,
                )
                .missing(),
                dropdown(
                    "formulas.defined_names.use_in_formula",
                    "Use in Formula",
                    "S",
                    Icon::None,
                    no_menu,
                )
                .missing(),
                button(
                    "formulas.defined_names.create_from_selection",
                    "Create from Selection...",
                    "C",
                    Icon::None,
                    Run::Missing,
                )
                .missing(),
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
                    Icon::None,
                    Run::Missing,
                )
                .missing(),
                button(
                    "formulas.formula_auditing.trace_dependents",
                    "Trace Dependents",
                    "D",
                    Icon::None,
                    Run::Missing,
                )
                .missing(),
                split(
                    "formulas.formula_auditing.remove_arrows",
                    "Remove Arrows",
                    "A",
                    Icon::None,
                    Run::Missing,
                    no_menu,
                )
                .missing(),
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
                    Run::Missing,
                    no_menu,
                )
                .missing(),
                button(
                    "formulas.formula_auditing.evaluate_formula",
                    "Evaluate Formula",
                    "V",
                    fluent("math_formula"),
                    Run::Missing,
                )
                .missing(),
                toggle(
                    "formulas.formula_auditing.watch_window",
                    "Watch Window",
                    "W",
                    fluent("glasses"),
                    Run::Missing,
                )
                .missing(),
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
                    |_| {
                        vec![
                            ra::missing_item("Automatic"),
                            ra::missing_item("Automatic Except for Data Tables"),
                            ra::missing_item("Manual"),
                            MenuItem::separator(),
                            MenuItem::action("Calculation Options\u{2026}", ra::CalculationOptions),
                        ]
                    },
                )
                .says("Choose when formulas are worked out."),
                button(
                    "formulas.calculation.calculate_now",
                    "Calculate Now",
                    "B",
                    fluent("calculator_arrow_clockwise"),
                    act!(ra::CalculateNow),
                )
                .says("Work out every formula that is out of date."),
                button(
                    "formulas.calculation.calculate_sheet",
                    "Calculate Sheet",
                    "J",
                    zcel("calculate_sheet"),
                    act!(ra::CalculateSheet),
                )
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
