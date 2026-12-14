//! Calculation: the Formulas menu (Calculate Now, Calculate Sheet,
//! Calculate All), the Calculation Options dialog (automatic or manual,
//! iterative calculation with its limits) and the status bar's words on
//! circular references and formulas waiting to be calculated.

use gpui::{
    Context, Div, FocusHandle, Menu, MenuItem, SharedString, Stateful, Window, actions, div,
    prelude::*,
};
use zcel_core::CalcSettings;

use super::{Cancel, Confirm, Workbook, colors, dialog};

actions!(
    zcel,
    [
        CalculateNow,
        CalculateSheet,
        CalculateAll,
        CalculationOptions
    ]
);

const DIALOG_W: f32 = 440.;
const DIALOG_CONTEXT: &str = "CalculationDialog";
const ITERATION_CHOICES: [u32; 5] = [1, 10, 100, 1000, 10_000];
const CHANGE_CHOICES: [f64; 5] = [0.1, 0.01, 0.001, 0.0001, 0.00001];

pub(super) struct CalcUi {
    pub(super) dialog: Option<CalcSettings>,
    pub(super) focus: FocusHandle,
}

impl CalcUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
        }
    }
}

pub(super) fn menu() -> Menu {
    Menu {
        disabled: false,
        name: "Formulas".into(),
        items: vec![
            MenuItem::action("Calculate Now", CalculateNow),
            MenuItem::action("Calculate Sheet", CalculateSheet),
            MenuItem::action("Calculate All", CalculateAll),
            MenuItem::separator(),
            MenuItem::action("Calculation Options…", CalculationOptions),
            MenuItem::separator(),
            super::settings::formula_language_menu(),
        ],
    }
}

impl Workbook {
    /// The status bar's word on circular references: the first on the
    /// sheet shown, or that there are some elsewhere.
    pub(super) fn circular_hint(&self) -> Option<String> {
        let cycles = self.state.circular_references();
        let first = cycles.first()?;
        let sheet = self.state.sheet();
        Some(match cycles.iter().find(|(s, _)| *s == sheet) {
            Some((_, at)) => format!("Circular References: {at}"),
            None => format!(
                "Circular References on {}",
                self.state.book.sheet_name(first.0)
            ),
        })
    }

    /// The status bar's word on formulas waiting while calculation is
    /// manual, as Excel's "Calculate".
    pub(super) fn calculate_hint(&self) -> Option<&'static str> {
        self.state.has_pending_calculation().then_some("Calculate")
    }

    pub(super) fn open_calc_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.commit() {
            cx.notify();
            return;
        }
        self.calc_ui.dialog = Some(self.state.calc_settings());
        window.focus(&self.calc_ui.focus, cx);
        cx.notify();
    }

    fn close_calc_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.calc_ui.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn edit_calc_dialog(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut CalcSettings)) {
        if let Some(d) = &mut self.calc_ui.dialog {
            f(d);
            cx.notify();
        }
    }

    fn apply_calc_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(settings) = self.calc_ui.dialog else {
            return;
        };
        self.apply(cx, |s| s.set_calc_settings(settings));
        self.close_calc_dialog(window, cx);
    }

    pub(super) fn render_calc_dialog(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let d = self.calc_ui.dialog?;
        let mode = dialog::group(
            "Workbook calculation",
            [
                dialog::choice("Automatic", d.automatic, cx, |this, _, cx| {
                    this.edit_calc_dialog(cx, |d| d.automatic = true);
                }),
                dialog::choice("Manual", !d.automatic, cx, |this, _, cx| {
                    this.edit_calc_dialog(cx, |d| d.automatic = false);
                }),
            ],
        );
        let iterative = dialog::checkbox(
            "Enable iterative calculation",
            d.iterative,
            cx,
            |this, _, cx| this.edit_calc_dialog(cx, |d| d.iterative ^= true),
        );
        let mut iterations: Vec<u32> = ITERATION_CHOICES.to_vec();
        if !iterations.contains(&d.max_iterations) {
            iterations.push(d.max_iterations);
            iterations.sort_unstable();
        }
        let iteration_choices: Vec<Stateful<Div>> = iterations
            .into_iter()
            .map(|n| {
                dialog::choice(
                    n.to_string(),
                    n == d.max_iterations,
                    cx,
                    move |this, _, cx| {
                        this.edit_calc_dialog(cx, |d| d.max_iterations = n);
                    },
                )
            })
            .collect();
        let mut changes: Vec<f64> = CHANGE_CHOICES.to_vec();
        if !changes.contains(&d.max_change) {
            changes.push(d.max_change);
            changes.sort_by(|a, b| b.total_cmp(a));
        }
        let change_choices: Vec<Stateful<Div>> = changes
            .into_iter()
            .map(|c| {
                let label = zcel_core::format_general(c);
                dialog::choice(label, c == d.max_change, cx, move |this, _, cx| {
                    this.edit_calc_dialog(cx, |d| d.max_change = c);
                })
            })
            .collect();
        let limits = div()
            .mt_1()
            .flex()
            .flex_col()
            .gap_1()
            .text_color(if d.iterative {
                colors::text()
            } else {
                colors::muted()
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child("Maximum iterations")
                    .child(dialog::group("Maximum iterations", iteration_choices)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child("Maximum change")
                    .child(dialog::group("Maximum change", change_choices)),
            );
        let buttons = div().mt_3().flex().justify_end().gap_2().children([
            dialog::button("Cancel", cx, Self::close_calc_dialog),
            dialog::button("OK", cx, Self::apply_calc_dialog),
        ]);
        let panel = dialog::panel("Calculation Options", DIALOG_W, self.bar_height() + 24., window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.calc_ui.focus)
            .child(dialog::title("Calculation Options"))
            .child(dialog::section("Workbook calculation"))
            .child(mode)
            .child(
                div()
                    .mt_1()
                    .text_color(colors::muted())
                    .child(SharedString::from(
                        "Manual: formulas wait for Calculate Now (F9); the cell just entered is computed on its own.",
                    )),
            )
            .child(dialog::section("Circular references"))
            .child(iterative)
            .child(limits)
            .child(buttons)
            .on_action(
                cx.listener(|this, _: &Confirm, window, cx| this.apply_calc_dialog(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &Cancel, window, cx| this.close_calc_dialog(window, cx)),
            );
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::backdrop(cx, Self::close_calc_dialog))
                .child(panel),
        )
    }
}
