//! Calculation: the Formulas menu (Calculate Now, Calculate Sheet,
//! Calculate All), the Calculation Options dialog (automatic or manual,
//! iterative calculation with its limits) and the status bar's words on
//! circular references and formulas waiting to be calculated.

use gpui::{
    Context, Div, FocusHandle, Menu, MenuItem, SharedString, Window, actions, div, prelude::*, px,
};
use zcel_core::{CalcSettings, TextBuffer};

use super::dialog_field::{column, disabled_choice, error_line, heading, row};
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, dialog};

actions!(
    zcel,
    [
        CalculateNow,
        CalculateSheet,
        CalculateAll,
        CalculationOptions
    ]
);

/// The two columns of Excel's Calculation options, and the fields of the
/// second, 63 wide after labels 130 wide.
const DIALOG_W: f32 = 620.;
const COLUMN_W: f32 = 290.;
const LIMIT_LABEL_W: f32 = 130.;
const LIMIT_W: f32 = 63.;
const DIALOG_CONTEXT: &str = "CalculationDialog";
/// The most iterations Excel takes.
const MAX_ITERATIONS: u32 = 32_767;

/// The two fields of the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    Iterations,
    Change,
}

/// Calculation Options, open: the settings as chosen, and the two limits
/// as typed.
pub(super) struct CalcDialog {
    pub(super) settings: CalcSettings,
    iterations: TextBuffer,
    change: TextBuffer,
    /// The field typing goes to, once one has been entered.
    field: Option<Field>,
    error: Option<String>,
}

impl CalcDialog {
    fn new(settings: CalcSettings) -> Self {
        Self {
            settings,
            iterations: TextBuffer::new(settings.max_iterations.to_string()),
            change: TextBuffer::new(zcel_core::format_general(settings.max_change)),
            field: None,
            error: None,
        }
    }

    /// The settings with the limits typed, or what is wrong with one.
    fn result(&self) -> Result<CalcSettings, (Field, String)> {
        let iterations = self
            .iterations
            .text()
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|n| (1..=MAX_ITERATIONS).contains(n))
            .ok_or_else(|| {
                (
                    Field::Iterations,
                    format!("Maximum iterations is a whole number from 1 to {MAX_ITERATIONS}"),
                )
            })?;
        let change = self
            .change
            .text()
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|c| c.is_finite() && *c >= 0.)
            .ok_or_else(|| {
                (
                    Field::Change,
                    "Maximum change is a number, zero or more".to_owned(),
                )
            })?;
        Ok(CalcSettings {
            max_iterations: iterations,
            max_change: change,
            ..self.settings
        })
    }
}

pub(super) struct CalcUi {
    pub(super) dialog: Option<CalcDialog>,
    pub(super) focus: FocusHandle,
}

impl CalcUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
        }
    }

    /// The field typing goes to. The limits are typed in whether or not
    /// iterative calculation is on, as in Excel.
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        let d = self.dialog.as_mut()?;
        match d.field? {
            Field::Iterations => Some(&mut d.iterations),
            Field::Change => Some(&mut d.change),
        }
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        let d = self.dialog.as_ref()?;
        match d.field? {
            Field::Iterations => Some(&d.iterations),
            Field::Change => Some(&d.change),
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
    /// manual, as Excel's "Calculate", or on those that calculating did not
    /// finish, whose cells show an earlier value.
    pub(super) fn calculate_hint(&self) -> Option<SharedString> {
        match self.state.book.unfinished_formulas() {
            0 => self
                .state
                .has_pending_calculation()
                .then(|| "Calculate".into()),
            1 => Some("Calculate: 1 formula not finished (F9)".into()),
            n => Some(format!("Calculate: {n} formulas not finished (F9)").into()),
        }
    }

    pub(super) fn open_calc_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.commit() {
            cx.notify();
            return;
        }
        self.calc_ui.dialog = Some(CalcDialog::new(self.state.calc_settings()));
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
            f(&mut d.settings);
            d.error = None;
            cx.notify();
        }
    }

    fn apply_calc_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.calc_ui.dialog else {
            return;
        };
        match d.result() {
            Ok(settings) => {
                self.apply(cx, |s| s.set_calc_settings(settings));
                self.close_calc_dialog(window, cx);
            }
            Err((field, error)) => {
                d.field = Some(field);
                d.error = Some(error);
                match field {
                    Field::Iterations => d.iterations.select_all(),
                    Field::Change => d.change.select_all(),
                }
                cx.notify();
            }
        }
    }

    /// One of the two limits. Excel keeps both enabled while iterative
    /// calculation is off (read from its Options, Formulas page), and so
    /// does zcel: what is typed is kept for when it is turned on.
    #[track_caller]
    fn calc_limit(
        &self,
        field: Field,
        d: &CalcDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let (name, buffer) = match field {
            Field::Iterations => ("Maximum Iterations", &d.iterations),
            Field::Change => ("Maximum Change", &d.change),
        };
        self.dialog_field(
            TextTarget::Calc,
            name,
            buffer.text(),
            d.field == Some(field),
            false,
            window,
            cx,
            move |this, _, cx| {
                if let Some(d) = &mut this.calc_ui.dialog {
                    d.field = Some(field);
                    match field {
                        Field::Iterations => d.iterations.select_all(),
                        Field::Change => d.change.select_all(),
                    }
                    cx.notify();
                }
            },
        )
        .w(px(LIMIT_W))
    }

    /// Excel's Calculation options, as the Formulas page of its Options
    /// has them: how the workbook calculates at the left, iterative
    /// calculation and its two limits at the right.
    pub(super) fn render_calc_dialog(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let d = self.calc_ui.dialog.as_ref()?;
        let settings = d.settings;
        // zcel has no data tables to leave out, and does not calculate
        // before it saves: Excel's two other choices are shown disabled.
        let mode = dialog::group(
            "Workbook Calculation",
            [
                dialog::choice("&Automatic", settings.automatic, cx, |this, _, cx| {
                    this.edit_calc_dialog(cx, |d| d.automatic = true);
                }),
                disabled_choice("&Partial", false),
                dialog::choice("&Manual", !settings.automatic, cx, |this, _, cx| {
                    this.edit_calc_dialog(cx, |d| d.automatic = false);
                }),
            ],
        )
        .flex_col()
        .items_start()
        .gap_0p5();
        let before_saving = div().pl_5().child(dialog::disabled_checkbox(
            "Recalculate &workbook before saving",
            false,
        ));
        let iterative = dialog::checkbox(
            "Enable &iterative calculation",
            settings.iterative,
            cx,
            |this, _, cx| this.edit_calc_dialog(cx, |d| d.iterative ^= true),
        );
        let limit_label = |text: &'static str| dialog::label(text).w(px(LIMIT_LABEL_W));
        let iterations_label = limit_label("Ma&ximum Iterations");
        let iterations = self.calc_limit(Field::Iterations, d, window, cx);
        let change_label = limit_label("Maximum &Change");
        let change = self.calc_limit(Field::Change, d, window, cx);
        let left = column()
            .w(px(COLUMN_W))
            .gap_0p5()
            .child("Workbook Calculation")
            .child(div().pl_2().child(mode))
            .child(div().pl_2().child(before_saving));
        let right = column().gap_1().child(iterative).child(
            column()
                .pl_5()
                .gap_1()
                .child(row().child(iterations_label).child(iterations))
                .child(row().child(change_label).child(change)),
        );
        let buttons = dialog::buttons([
            dialog::default_button("OK", cx, Self::apply_calc_dialog),
            dialog::button("Cancel", cx, Self::close_calc_dialog),
        ]);
        let panel = dialog::panel(
            "Calculation Options",
            DIALOG_W,
            self.bar_height() + 24.,
            window,
            cx,
        )
        .key_context(DIALOG_CONTEXT)
        .track_focus(&self.calc_ui.focus)
        .child(heading("Calculation options"))
        .child(div().mt_1().flex().items_start().child(left).child(right))
        .children(error_line(d.error.as_deref()))
        .child(buttons)
        .on_action(cx.listener(|this, _: &Confirm, window, cx| this.apply_calc_dialog(window, cx)))
        .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_calc_dialog(window, cx)));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::modal_backdrop(cx))
                .child(self.text_keys(panel, TextTarget::Calc, cx)),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use gpui::accesskit::Role;
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::{Access, seen};
    use crate::workbook::key_bindings;

    fn of(role: Role, name: &str) -> Access {
        seen::last_frame()
            .into_iter()
            .find(|a| a.role == role && a.label == name)
            .unwrap_or_else(|| panic!("no {name}"))
    }

    #[gpui::test]
    fn the_options_are_excels_and_the_limits_are_typed(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(CalculationOptions);
        vcx.run_until_parked();
        assert_eq!(
            of(Role::RadioButton, "Automatic").shortcut.as_deref(),
            Some("Alt+A")
        );
        assert_eq!(
            of(Role::RadioButton, "Manual").shortcut.as_deref(),
            Some("Alt+M")
        );
        assert!(of(Role::RadioButton, "Partial").disabled);
        assert!(of(Role::CheckBox, "Recalculate workbook before saving").disabled);
        // The limits do not wait for iterative calculation: Excel keeps
        // them enabled while it is off.
        assert!(!of(Role::TextInput, "Maximum Iterations").disabled);
        assert!(!of(Role::TextInput, "Maximum Change").disabled);
        vcx.simulate_keystrokes("alt-m alt-i");
        vcx.run_until_parked();
        let iterations = of(Role::TextInput, "Maximum Iterations");
        assert!(!iterations.disabled);
        assert_eq!(iterations.value.as_deref(), Some("100"));
        assert_eq!(iterations.shortcut.as_deref(), Some("Alt+X"));
        assert_eq!(
            of(Role::TextInput, "Maximum Change").shortcut.as_deref(),
            Some("Alt+C")
        );
        // A limit that is no number is refused, and the dialog stays.
        vcx.simulate_keystrokes("alt-c");
        vcx.simulate_input("few");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| {
            wb.calc_ui
                .dialog
                .as_ref()
                .is_some_and(|d| d.error.is_some())
        }));
        vcx.simulate_input("0.5");
        vcx.simulate_keystrokes("alt-x");
        vcx.simulate_input("7");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let applied = wb.read_with(vcx, |wb, _| {
            assert!(wb.calc_ui.dialog.is_none());
            wb.state.calc_settings()
        });
        assert!(!applied.automatic && applied.iterative);
        assert_eq!(applied.max_iterations, 7);
        assert_eq!(applied.max_change, 0.5);
    }
}
