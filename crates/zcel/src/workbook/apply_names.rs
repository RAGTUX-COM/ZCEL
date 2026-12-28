//! Formulas > Define Name > Apply Names: the dialog that says which
//! names take the place of the references they stand for, and how. The
//! rewriting is the engine's (`zcel_core::formula::NameChoices`), the
//! cells it goes over the grid's (`state/apply_names.rs`).

use gpui::{Context, Div, Stateful, Window, actions, prelude::*};
use zcel_core::formula::NameChoices;

use super::dialog_field::column;
use super::document::Notice;
use super::forms::Form;
use super::{Cancel, Confirm, Workbook, controls, dialog};

actions!(zcel, [ApplyNames]);

const DIALOG_W: f32 = 320.;
/// How high the list of names grows before it scrolls.
const LIST_H: f32 = 168.;

/// What Excel says when no reference stands for a name.
const NOTHING_TO_REPLACE: &str = "zcel cannot find any references to replace.";

pub(super) struct ApplyNamesDialog {
    /// The names, by name, and whether each is to be applied.
    names: Vec<(String, bool)>,
    choices: NameChoices,
    /// The part under Options is shown.
    options: bool,
}

impl Workbook {
    pub(super) fn on_apply_names_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ApplyNames, window, cx| {
            this.open_apply_names(window, cx);
        }))
    }

    fn open_apply_names(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || self.naming_refused(cx) || !self.state.commit() {
            cx.notify();
            return;
        }
        let last = self.state.last_name();
        let names = self.state.names_to_use().into_iter();
        let names: Vec<(String, bool)> = names
            .map(|name| {
                let on = last.as_ref() == Some(&name);
                (name, on)
            })
            .collect();
        if names.is_empty() {
            self.notice = Some(Notice::info("No names are defined.".to_owned()));
            cx.notify();
            return;
        }
        let form = Form::ApplyNames(ApplyNamesDialog {
            names,
            choices: NameChoices::default(),
            options: false,
        });
        self.open_form(form, window, cx);
    }

    fn apply_apply_names(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::ApplyNames(d)) = &self.forms.dialog else {
            return;
        };
        let names = d.names.iter().filter(|(_, on)| *on);
        let names: Vec<String> = names.map(|(name, _)| name.clone()).collect();
        let choices = d.choices;
        self.close_form(window, cx);
        let mut found = true;
        self.apply(cx, |s| found = s.apply_names(&names, choices));
        if !found {
            self.notice = Some(Notice::info(NOTHING_TO_REPLACE.to_owned()));
        }
        cx.notify();
    }

    fn edit_apply_names(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut ApplyNamesDialog)) {
        if let Some(Form::ApplyNames(d)) = &mut self.forms.dialog {
            f(d);
            cx.notify();
        }
    }

    pub(super) fn apply_names_panel(
        &self,
        d: &ApplyNamesDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let choices = d.choices;
        let check = |label: &'static str,
                     field: fn(&mut NameChoices) -> &mut bool,
                     cx: &mut Context<Self>| {
            let mut now = choices;
            let on = *field(&mut now);
            dialog::checkbox(label, on, cx, move |this, _, cx| {
                this.edit_apply_names(cx, |d| *field(&mut d.choices) ^= true);
            })
        };
        let names = dialog::scrolled(&self.forms.lines.handle, || {
            let rows = d.names.iter().enumerate().map(|(i, (name, on))| {
                dialog::plain_checkbox(name.clone(), *on, cx, move |this, _, cx| {
                    this.edit_apply_names(cx, |d| d.names[i].1 ^= true);
                })
            });
            rows.collect::<Vec<_>>()
        });
        let list = controls::list_box(dialog::scrolling(
            "names to apply",
            &self.forms.lines.handle,
            LIST_H,
        ))
        .p_1()
        .children(names);
        let ignore = check("&Ignore Relative/Absolute", |c| &mut c.ignore_dollars, cx);
        let crossing = check("&Use row and column names", |c| &mut c.row_and_column, cx);
        let more = d.options.then(|| {
            let omits = if choices.row_and_column {
                [
                    check(
                        "Omit &column name if same column",
                        |c| &mut c.omit_column,
                        cx,
                    ),
                    check("Omit &row name if same row", |c| &mut c.omit_row, cx),
                ]
            } else {
                [
                    dialog::disabled_checkbox(
                        "Omit &column name if same column",
                        choices.omit_column,
                    ),
                    dialog::disabled_checkbox("Omit &row name if same row", choices.omit_row),
                ]
            };
            let order = |label: &'static str, first: bool, cx: &mut Context<Self>| {
                dialog::choice(
                    label,
                    choices.column_first == first,
                    cx,
                    move |this, _, cx| {
                        this.edit_apply_names(cx, |d| d.choices.column_first = first);
                    },
                )
            };
            let orders = [
                order("Ro&w Column", false, cx),
                order("Co&lumn Row", true, cx),
            ];
            column()
                .items_start()
                .mt_1()
                .children(omits)
                .child(dialog::section("Name Order"))
                .child(dialog::group("Name Order", orders))
        });
        let options = (!d.options).then(|| {
            dialog::button("&Options >>", cx, |this, _, cx| {
                this.edit_apply_names(cx, |d| d.options = true);
            })
        });
        self.form_panel("Apply Names", DIALOG_W, window, cx)
            .child(dialog::section("Apply names:"))
            .child(list.mt_1())
            .child(
                column()
                    .items_start()
                    .mt_2()
                    .child(ignore)
                    .child(crossing)
                    .children(more),
            )
            .child(dialog::buttons(options.into_iter().chain([
                dialog::default_button("OK", cx, Self::apply_apply_names),
                dialog::button("Cancel", cx, Self::close_form),
            ])))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.apply_apply_names(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use gpui::accesskit::{Role, Toggled};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    #[gpui::test]
    fn the_dialog_applies_the_names_ticked(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, "F3".parse().unwrap(), "=C3").unwrap();
        for (name, cells) in [("South", "$B$3:$D$3"), ("Feb", "$C$2:$C$5")] {
            book.define_name(name, None, &format!("Sheet1!{cells}"))
                .unwrap();
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(ApplyNames);
        vcx.run_until_parked();
        let ticked = |name: &str| {
            let frame = seen::last_frame();
            let found = frame
                .iter()
                .find(|n| n.role == Role::CheckBox && n.label == name);
            found.map(|n| n.toggled == Some(Toggled::True))
        };
        assert_eq!(ticked("Feb"), Some(true), "the name defined last");
        assert_eq!(ticked("South"), Some(false));
        assert_eq!(ticked("Ignore Relative/Absolute"), Some(true));
        assert_eq!(ticked("Omit row name if same row"), None);
        // One name alone stands for nothing in the formula.
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let shown = |vcx: &mut gpui::VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let formula = wb.state.input("F3".parse().unwrap()).unwrap();
                let notice = wb.notice.as_ref().map(|n| n.text.clone());
                (formula.into_owned(), notice)
            })
        };
        assert_eq!(
            shown(vcx),
            ("=C3".to_owned(), Some(NOTHING_TO_REPLACE.to_owned()))
        );
        // Both, with the row's name kept.
        vcx.dispatch_action(ApplyNames);
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| {
            wb.edit_apply_names(cx, |d| d.names[1].1 = true);
        });
        vcx.simulate_keystrokes("alt-o");
        vcx.run_until_parked();
        assert_eq!(ticked("Omit row name if same row"), Some(true));
        vcx.simulate_keystrokes("alt-r");
        vcx.run_until_parked();
        assert_eq!(ticked("Omit row name if same row"), Some(false));
        vcx.simulate_keystrokes("alt-l enter");
        vcx.run_until_parked();
        assert_eq!(shown(vcx).0, "=Feb South");
        vcx.simulate_keystrokes(crate::workbook::primary("z"));
        vcx.run_until_parked();
        assert_eq!(shown(vcx).0, "=C3");
    }
}
