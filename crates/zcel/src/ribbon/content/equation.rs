//! The Equation tab, shown while the caret is in an equation of a shape's
//! text. Its galleries hold what Excel's hold, by Excel's names
//! (`zcel_core::math::gallery`), drawn by zcel. Lacking: Ink Equation,
//! the two LaTeX conversions and Equation Options.

use super::super::model::{FOLDED, Step};
use super::*;
use ra::EquationWhich as Which;

/// How the tab folds, read off the table of Excel's Equation tab that
/// the sweep of the ribbon made ("Equation (folding)" in
/// `docs/design-ribbon.md`): the Symbols gallery loses a column at a
/// time, between which the other groups give way.
static STEPS: &[Step] = &[
    Step(&[("equation.symbols", 1)]),
    Step(&[("equation.symbols", 2)]),
    Step(&[("equation.symbols", 3)]),
    Step(&[("equation.symbols", 4)]),
    Step(&[("equation.symbols", 5)]),
    Step(&[("equation.symbols", 6)]),
    Step(&[("equation.symbols", 7)]),
    Step(&[("equation.symbols", 8)]),
    Step(&[("equation.symbols", 9)]),
    Step(&[("equation.symbols", 10)]),
    Step(&[("equation.structures", 1)]),
    Step(&[("equation.symbols", 11)]),
    Step(&[("equation.symbols", 12)]),
    Step(&[("equation.symbols", 13)]),
    Step(&[("equation.symbols", 14)]),
    Step(&[("equation.conversions", 1)]),
    Step(&[("equation.structures", 2)]),
    Step(&[("equation.structures", FOLDED)]),
    Step(&[("equation.conversions", FOLDED)]),
    Step(&[("equation.tools", FOLDED)]),
];

/// A gallery of structures: a button that opens it.
macro_rules! structures {
    ($id:literal, $label:literal, $tip:literal, $at:literal, $says:literal) => {
        dropdown(
            concat!("equation.structures.", $id),
            $label,
            $tip,
            zcel(concat!("equation_", $id)),
            |_| {
                vec![MenuItem::action(
                    concat!($label, "\u{2026}"),
                    ra::EquationGallery {
                        which: Which::Structures($at),
                    },
                )]
            },
        )
        .with(st::equation)
        .says($says)
    };
}

pub const EQUATION: Tab = Tab {
    id: "equation",
    label: "Equation",
    keytip: "JE",
    context: Some(Context::Equation),
    steps: STEPS,
    groups: &[
        Group {
            id: "equation.tools",
            label: "Tools",
            keytip: "ZT",
            icon: fluent("math_formula"),
            controls: &[
                dropdown(
                    "equation.tools.equation",
                    "Equation",
                    "E",
                    fluent("math_formula"),
                    |_| {
                        vec![MenuItem::action(
                            "Built-In Equations\u{2026}",
                            ra::EquationGallery {
                                which: Which::BuiltIn,
                            },
                        )]
                    },
                )
                .with(st::equation)
                .says("Put in one of the ready-made equations."),
                button(
                    "equation.tools.ink_equation",
                    "Ink Equation",
                    "K",
                    fluent("math_symbols"),
                    Run::Missing,
                )
                .missing(),
            ],
            launcher: None,
            templates: &[Template(&[Large("equation"), Large("ink_equation")])],
        },
        Group {
            id: "equation.conversions",
            label: "Conversions",
            keytip: "ZC",
            icon: zcel("equation_professional"),
            controls: &[
                button(
                    "equation.conversions.latex_to_math",
                    "LaTeX to Math",
                    "J",
                    fluent("arrow_swap"),
                    Run::Missing,
                )
                .missing(),
                button(
                    "equation.conversions.math_to_latex",
                    "Math to LaTeX",
                    "H",
                    fluent("arrow_swap"),
                    Run::Missing,
                )
                .missing(),
                button(
                    "equation.conversions.professional",
                    "Professional",
                    "P",
                    zcel("equation_professional"),
                    act!(ra::EquationProfessional),
                )
                .with(st::equation)
                .says("Build the equation up: fractions stacked, powers raised."),
                button(
                    "equation.conversions.linear",
                    "Linear",
                    "L",
                    zcel("equation_linear"),
                    act!(ra::EquationLinear),
                )
                .with(st::equation)
                .says("Write the equation on one line, as it is typed."),
                toggle(
                    "equation.conversions.normal_text",
                    "Normal Text",
                    "N",
                    zcel("equation_normal_text"),
                    act!(ra::EquationNormalText),
                )
                .with(st::equation_normal)
                .says("Set the selected letters as ordinary text, upright and unspaced."),
            ],
            launcher: Some(
                launcher(
                    "equation.conversions.options",
                    "Equation Options...",
                    "T",
                    Run::Missing,
                )
                .missing(),
            ),
            templates: &[
                Template(&[Stack(
                    3,
                    &[
                        Lab("latex_to_math"),
                        Lab("math_to_latex"),
                        Lab("professional"),
                        Lab("linear"),
                        Lab("normal_text"),
                    ],
                )]),
                Template(&[Stack(
                    3,
                    &[
                        Lab("latex_to_math"),
                        Lab("math_to_latex"),
                        Ico("professional"),
                        Ico("linear"),
                        Ico("normal_text"),
                    ],
                )]),
            ],
        },
        Group {
            id: "equation.symbols",
            label: "Symbols",
            // Excel never folds it.
            keytip: "",
            icon: fluent("math_symbols"),
            controls: &[new(
                "equation.symbols.symbols",
                "Equation Symbols",
                "Q",
                Kind::Gallery {
                    columns: &[21, 20, 19, 18, 17, 16, 15, 14, 13, 12, 11, 10, 9, 8, 7],
                    item: 29.7,
                },
                fluent("math_symbols"),
                act!(ra::EquationGallery {
                    which: Which::Symbols
                }),
            )
            .with(st::equation)
            .says("Put in a sign: of arithmetic, a Greek letter, an arrow and many more.")],
            launcher: None,
            templates: &[
                Template(&[Gallery("symbols", 0)]),
                Template(&[Gallery("symbols", 1)]),
                Template(&[Gallery("symbols", 2)]),
                Template(&[Gallery("symbols", 3)]),
                Template(&[Gallery("symbols", 4)]),
                Template(&[Gallery("symbols", 5)]),
                Template(&[Gallery("symbols", 6)]),
                Template(&[Gallery("symbols", 7)]),
                Template(&[Gallery("symbols", 8)]),
                Template(&[Gallery("symbols", 9)]),
                Template(&[Gallery("symbols", 10)]),
                Template(&[Gallery("symbols", 11)]),
                Template(&[Gallery("symbols", 12)]),
                Template(&[Gallery("symbols", 13)]),
                Template(&[Gallery("symbols", 14)]),
            ],
        },
        Group {
            id: "equation.structures",
            label: "Structures",
            keytip: "ZS",
            icon: zcel("equation_fraction"),
            controls: &[
                structures!(
                    "fraction",
                    "Fraction",
                    "F",
                    0,
                    "Put in a fraction: stacked, skewed, linear or small."
                ),
                structures!(
                    "script",
                    "Script",
                    "S",
                    1,
                    "Put in a subscript, a superscript or both."
                ),
                structures!(
                    "radical",
                    "Radical",
                    "R",
                    2,
                    "Put in a root, with a degree or without."
                ),
                structures!(
                    "integral",
                    "Integral",
                    "I",
                    3,
                    "Put in an integral, with limits or without."
                ),
                structures!(
                    "large_operator",
                    "Large Operator",
                    "G",
                    4,
                    "Put in a sum, a product, a union or an intersection."
                ),
                structures!(
                    "bracket",
                    "Bracket",
                    "B",
                    5,
                    "Put in brackets that grow with what they hold."
                ),
                structures!(
                    "function",
                    "Function",
                    "U",
                    6,
                    "Put in a function: a sine, a cosine and the like."
                ),
                structures!(
                    "accent",
                    "Accent",
                    "A",
                    7,
                    "Put in an accent, a bar or a box over or about letters."
                ),
                structures!(
                    "limit",
                    "Limit and Log",
                    "M",
                    8,
                    "Put in a limit or a logarithm."
                ),
                structures!(
                    "operator",
                    "Operator",
                    "O",
                    9,
                    "Put in an operator with something over or under it."
                ),
                structures!(
                    "matrix",
                    "Matrix",
                    "X",
                    10,
                    "Put in a matrix or the dots of one."
                ),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Large("fraction"),
                    Large("script"),
                    Large("radical"),
                    Large("integral"),
                    Large("large_operator"),
                    Large("bracket"),
                    Large("function"),
                    Large("accent"),
                    Large("limit"),
                    Large("operator"),
                    Large("matrix"),
                ]),
                Template(&[
                    Large("fraction"),
                    Large("script"),
                    Large("radical"),
                    Large("integral"),
                    Large("large_operator"),
                    Stack(
                        3,
                        &[
                            Lab("bracket"),
                            Lab("function"),
                            Lab("accent"),
                            Lab("limit"),
                            Lab("operator"),
                            Lab("matrix"),
                        ],
                    ),
                ]),
                Template(&[
                    Large("fraction"),
                    Large("script"),
                    Stack(
                        3,
                        &[
                            Lab("radical"),
                            Lab("integral"),
                            Lab("large_operator"),
                            Lab("bracket"),
                            Lab("function"),
                            Lab("accent"),
                            Lab("limit"),
                            Lab("operator"),
                            Lab("matrix"),
                        ],
                    ),
                ]),
            ],
        },
    ],
};
