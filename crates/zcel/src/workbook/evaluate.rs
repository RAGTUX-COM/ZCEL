//! Formulas > Evaluate Formula: the active cell's formula worked out one
//! part at a time, the part to be worked out next underlined. The engine
//! does the steps (`zcel_core/src/book/evaluate.rs`); a cell stepped into
//! has a box of its own under the formula's.

use gpui::{
    Context, Div, HighlightStyle, SharedString, Stateful, StyledText, UnderlineStyle, Window,
    actions, div, prelude::*, px,
};
use zcel_core::{FormulaSteps, StepPlace};

use super::a11y_shell::Access;
use super::document::Notice;
use super::forms::Form;
use super::{Cancel, Confirm, Workbook, controls, dialog, dialog_field};

actions!(zcel, [EvaluateFormula]);

const DIALOG_W: f32 = 460.;
const REFERENCE_W: f32 = 130.;
const BOX_H: f32 = 62.;

/// What zcel says where the active cell has nothing to evaluate.
const NO_FORMULA: &str = "Select a cell with a formula to evaluate.";

impl Workbook {
    pub(super) fn on_evaluate_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &EvaluateFormula, window, cx| {
            this.evaluate_formula(window, cx);
        }))
    }

    pub(super) fn evaluate_formula(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let (sheet, at) = (self.state.sheet(), self.state.active());
        // A protected sheet keeps a hidden formula out of sight.
        let steps = (!self.state.formula_hidden(at))
            .then(|| self.state.book.formula_steps(sheet, at))
            .flatten();
        match steps {
            Some(steps) => self.open_form(Form::Evaluate(Box::new(steps)), window, cx),
            None => {
                self.notice = Some(Notice::info(NO_FORMULA.to_owned()));
                cx.notify();
            }
        }
    }

    fn step(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut FormulaSteps, &zcel_core::Book),
    ) {
        if let Some(Form::Evaluate(steps)) = &mut self.forms.dialog {
            f(steps, &self.state.book);
            // The button pressed may be greyed now: Enter is Evaluate's.
            self.dialog_keys.enter_field();
            cx.notify();
        }
    }

    /// Evaluate, or Restart once the formula has its result.
    fn step_on(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.step(cx, |steps, book| {
            if steps.can_evaluate() {
                steps.evaluate(book);
            } else if !steps.can_step_out() {
                steps.restart(book);
            }
        });
    }

    fn step_reference(&self, place: &StepPlace) -> String {
        match place {
            StepPlace::Cell(sheet, at) => format!(
                "{}!${}${}",
                zcel_core::formula::quote_sheet_name(self.state.book.sheet_name(*sheet)),
                zcel_core::column_name(at.col),
                at.row + 1
            ),
            StepPlace::Name(name) => name.clone(),
        }
    }

    pub(super) fn evaluate_panel(
        &self,
        steps: &FormulaSteps,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let boxes = steps.boxes();
        let last = boxes.len().saturating_sub(1);
        let next = steps.underlined(&self.state.book);
        let rows = boxes.into_iter().enumerate().map(|(i, (place, text))| {
            let reference = self.step_reference(&place);
            let shown = StyledText::new(SharedString::from(text.clone()));
            let shown = match next.clone().filter(|_| i == last) {
                Some(part) => shown.with_highlights([(
                    part,
                    HighlightStyle {
                        underline: Some(UnderlineStyle {
                            thickness: px(1.),
                            ..UnderlineStyle::default()
                        }),
                        ..HighlightStyle::default()
                    },
                )]),
                None => shown,
            };
            let field = Access::new(
                gpui::accesskit::Role::TextInput,
                format!("Evaluation of {reference}"),
            )
            .value(text)
            .apply(div().id(("evaluation", i)));
            div()
                .flex()
                .gap_2()
                .child(
                    div()
                        .w(px(REFERENCE_W))
                        .flex_none()
                        .overflow_hidden()
                        .child(SharedString::from(reference)),
                )
                .child(
                    controls::list_box(field)
                        .flex_1()
                        .min_w_0()
                        .min_h(px(BOX_H))
                        .max_h(px(BOX_H * 2.))
                        .overflow_y_scroll()
                        .p_1()
                        .child(div().child(shown)),
                )
        });
        let rows: Vec<Div> = rows.collect();
        let on = if steps.can_evaluate() {
            dialog::default_button("&Evaluate", cx, Self::step_on)
        } else if steps.can_step_out() {
            dialog::disabled_button("&Evaluate")
        } else {
            dialog::default_button("R&estart", cx, Self::step_on)
        };
        let step_in = if steps.can_step_in(&self.state.book).is_some() {
            dialog::button("Step &In", cx, |this, _, cx| {
                this.step(cx, |steps, book| {
                    steps.step_in(book);
                });
            })
        } else {
            dialog::disabled_button("Step &In")
        };
        let step_out = if steps.can_step_out() {
            dialog::button("Step &Out", cx, |this, _, cx| {
                this.step(cx, |steps, book| {
                    steps.step_out(book);
                });
            })
        } else {
            dialog::disabled_button("Step &Out")
        };
        self.form_panel("Evaluate Formula", DIALOG_W, window, cx)
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().w(px(REFERENCE_W)).flex_none().child("Reference:"))
                    .child("Evaluation:"),
            )
            .child(div().mt_1().flex().flex_col().gap_1().children(rows))
            .child(
                dialog_field::column()
                    .mt_2()
                    .child("To show the result of the underlined expression, click Evaluate."),
            )
            .child(dialog::buttons([
                on,
                step_in,
                step_out,
                dialog::button("&Close", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.step_on(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use gpui::accesskit::Role;
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    /// What each box shows, by the reference at its left.
    fn boxes() -> Vec<(String, String)> {
        seen::last_frame()
            .iter()
            .filter_map(|n| {
                let of = n.label.strip_prefix("Evaluation of ")?;
                Some((
                    of.to_owned(),
                    n.value.clone().unwrap_or_default().to_string(),
                ))
            })
            .collect()
    }

    fn can_press(name: &str) -> bool {
        seen::last_frame()
            .iter()
            .any(|n| n.role == Role::Button && n.label == name && !n.disabled)
    }

    #[gpui::test]
    fn a_formula_is_worked_out_step_by_step(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, input) in [("A1", "2"), ("A2", "=A1+1"), ("A3", "=A2*10")] {
            book.set_input(sheet, cell.parse().unwrap(), input).unwrap();
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        // A cell with no formula has nothing to work out.
        vcx.dispatch_action(EvaluateFormula);
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| {
            assert!(wb.forms.dialog.is_none());
            assert_eq!(wb.notice.take().unwrap().text, NO_FORMULA);
            wb.update(cx, |s| s.select("A3".parse().unwrap(), false));
        });
        let one = |text: &str| vec![("Sheet1!$A$3".to_owned(), text.to_owned())];
        vcx.dispatch_action(EvaluateFormula);
        vcx.run_until_parked();
        assert_eq!(boxes(), one("A2*10"));
        assert!(can_press("Step In") && !can_press("Step Out"));
        // Into A2 and out again: its value is in the formula.
        vcx.simulate_keystrokes("alt-i");
        vcx.run_until_parked();
        assert_eq!(boxes().len(), 2);
        assert_eq!(boxes()[1], ("Sheet1!$A$2".into(), "A1+1".into()));
        vcx.simulate_keystrokes("alt-o");
        vcx.run_until_parked();
        assert_eq!(boxes(), one("3*10"));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(boxes(), one("30"));
        assert!(can_press("Restart") && !can_press("Step In"));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(boxes(), one("A2*10"));
        vcx.simulate_keystrokes("escape");
        assert!(wb.read_with(vcx, |wb, _| wb.forms.dialog.is_none()));
    }
}
