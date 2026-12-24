//! The AutoCorrect dialog (Options > Proofing > AutoCorrect Options):
//! which corrections are made while typing, the words that are replaced,
//! and what is formatted as it is typed. Excel puts the last on a tab of
//! its own; here all is on one page. What is changed is kept in the
//! settings on OK, for every window.

use gpui::{Context, Div, SharedString, Stateful, Window, prelude::*, px};
use zcel_core::TextBuffer;
use zcel_core::autocorrect::AutoCorrect;

use super::dialog_field::{column, error_line, row};
use super::forms::Form;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, controls, dialog, settings, widgets};

const DIALOG_W: f32 = 440.;
const REPLACE_W: f32 = 120.;
const LIST_H: f32 = 150.;
/// The rows' ids start here, apart from those of the dialog under this
/// one.
const ROW_IDS: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Replace,
    With,
}

pub(super) struct AutoCorrectDialog {
    options: AutoCorrect,
    replace: TextBuffer,
    with: TextBuffer,
    /// The field typing goes to; none while the list has the keyboard.
    field: Option<Field>,
    error: Option<String>,
}

impl AutoCorrectDialog {
    fn new(mut options: AutoCorrect) -> Self {
        options.entries.sort();
        Self {
            options,
            replace: TextBuffer::default(),
            with: TextBuffer::default(),
            field: Some(Field::Replace),
            error: None,
        }
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        match self.field? {
            Field::Replace => Some(&mut self.replace),
            Field::With => Some(&mut self.with),
        }
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        match self.field? {
            Field::Replace => Some(&self.replace),
            Field::With => Some(&self.with),
        }
    }

    /// The entry of the list that Replace names.
    fn current(&self) -> Option<usize> {
        let from = self.replace.text().trim();
        self.options.entries.iter().position(|(f, _)| f == from)
    }

    fn pick(&mut self, at: usize) {
        if let Some((from, to)) = self.options.entries.get(at) {
            self.replace = TextBuffer::new(from.clone());
            self.with = TextBuffer::new(to.clone());
            self.field = None;
        }
    }

    /// Add, or Replace for a word that is in the list.
    fn add(&mut self) {
        let from = self.replace.text().trim().to_owned();
        let to = self.with.text().trim().to_owned();
        if from.is_empty() || to.is_empty() {
            self.field = Some(if from.is_empty() {
                Field::Replace
            } else {
                Field::With
            });
            self.error = Some("Type what to replace and what to put in its place.".to_owned());
            return;
        }
        match self.current() {
            Some(i) => self.options.entries[i].1 = to,
            None => self.options.entries.push((from, to)),
        }
        self.options.entries.sort();
        self.clear();
    }

    fn delete(&mut self) {
        if let Some(i) = self.current() {
            self.options.entries.remove(i);
            self.clear();
        }
    }

    fn clear(&mut self) {
        self.replace = TextBuffer::default();
        self.with = TextBuffer::default();
        self.field = Some(Field::Replace);
    }
}

impl Workbook {
    /// Opens the dialog over Options.
    pub(super) fn open_autocorrect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = AutoCorrectDialog::new(self.state.autocorrect().clone());
        self.open_form_over(Form::AutoCorrect(Box::new(dialog)), window, cx);
    }

    fn edit_autocorrect(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut AutoCorrectDialog)) {
        if let Some(Form::AutoCorrect(d)) = &mut self.forms.dialog {
            d.error = None;
            f(d);
            cx.notify();
        }
    }

    fn apply_autocorrect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::AutoCorrect(d)) = &mut self.forms.dialog else {
            return;
        };
        // An entry typed and not yet added is added.
        if !d.replace.text().trim().is_empty() && !d.with.text().trim().is_empty() {
            d.add();
        }
        let options = d.options.clone();
        self.close_form(window, cx);
        self.put_autocorrect(options, cx);
    }

    /// Has every window correct as `options` say, and keeps them.
    pub(super) fn put_autocorrect(&mut self, options: AutoCorrect, cx: &mut Context<Self>) {
        settings::set_autocorrect(&options);
        self.state.set_autocorrect(options.clone());
        let this = cx.entity();
        cx.defer(move |cx| {
            for handle in cx.windows() {
                if let Some(handle) = handle.downcast::<Workbook>() {
                    let options = options.clone();
                    let _ = handle.update(cx, |wb, _, cx| {
                        if cx.entity() != this {
                            wb.state.set_autocorrect(options);
                        }
                    });
                }
            }
        });
    }

    pub(super) fn autocorrect_panel(
        &self,
        d: &AutoCorrectDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let check = |label: &'static str,
                     on: bool,
                     cx: &mut Context<Self>,
                     flag: fn(&mut AutoCorrect) -> &mut bool| {
            dialog::checkbox(label, on, cx, move |this, _, cx| {
                this.edit_autocorrect(cx, |d| *flag(&mut d.options) ^= true);
            })
        };
        let o = &d.options;
        let enter = |field: Field| {
            move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                this.edit_autocorrect(cx, |d| d.field = Some(field));
            }
        };
        let current = d.current();
        let capitals = check("Correct TWo INitial CA&pitals", o.two_capitals, cx, |o| {
            &mut o.two_capitals
        });
        let sentences = check(
            "Capitalize first letter of &sentences",
            o.sentences,
            cx,
            |o| &mut o.sentences,
        );
        let days = check("Capitalize &names of days", o.days, cx, |o| &mut o.days);
        let replace = check("Replace &text as you type", o.replace, cx, |o| {
            &mut o.replace
        });
        let from_label = dialog::label("&Replace:");
        let from = self.dialog_field(
            TextTarget::Form,
            "Replace",
            d.replace.text(),
            d.field == Some(Field::Replace),
            false,
            window,
            cx,
            enter(Field::Replace),
        );
        let to_label = dialog::label("&With:");
        let to = self.dialog_field(
            TextTarget::Form,
            "With",
            d.with.text(),
            d.field == Some(Field::With),
            false,
            window,
            cx,
            enter(Field::With),
        );
        let rows: Vec<_> = o
            .entries
            .iter()
            .enumerate()
            .map(|(i, (from, to))| {
                let picked = current == Some(i);
                widgets::row(
                    ROW_IDS + i,
                    SharedString::from(format!("{from}  \u{2192}  {to}")),
                    picked,
                    picked && d.field.is_none(),
                    cx,
                    move |this, _, cx| this.edit_autocorrect(cx, |d| d.pick(i)),
                )
                .truncate()
            })
            .collect();
        let list = widgets::list_box("Replacements", LIST_H).children(rows);
        let button_w = px(controls::BUTTON_W);
        let add = dialog::button(
            if current.is_some() {
                "Repl&ace"
            } else {
                "&Add"
            },
            cx,
            |this, _, cx| {
                this.dialog_keys.enter_field();
                this.edit_autocorrect(cx, AutoCorrectDialog::add);
            },
        );
        let delete = if current.is_some() {
            dialog::button("&Delete", cx, |this, _, cx| {
                this.dialog_keys.enter_field();
                this.edit_autocorrect(cx, AutoCorrectDialog::delete);
            })
        } else {
            dialog::disabled_button("&Delete")
        };
        let links = check(
            "&Internet and network paths with hyperlinks",
            o.links,
            cx,
            |o| &mut o.links,
        );
        let grow = check(
            "Include new rows and &columns in table",
            o.grow_tables,
            cx,
            |o| &mut o.grow_tables,
        );
        let fill = check(
            "&Fill formulas in tables to create calculated columns",
            o.fill_columns,
            cx,
            |o| &mut o.fill_columns,
        );
        self.form_panel("AutoCorrect", DIALOG_W, window, cx)
            .child(
                column()
                    .gap_1()
                    .child(capitals)
                    .child(sentences)
                    .child(days)
                    .child(replace),
            )
            .child(
                row()
                    .mt_2()
                    .items_start()
                    .gap_2()
                    .child(
                        column()
                            .w(px(REPLACE_W))
                            .flex_none()
                            .gap_1()
                            .child(from_label)
                            .child(from),
                    )
                    .child(column().flex_1().gap_1().child(to_label).child(to)),
            )
            .child(list.mt_1())
            .child(
                row()
                    .mt_1()
                    .justify_end()
                    .gap_2()
                    .child(add.min_w(button_w))
                    .child(delete.min_w(button_w)),
            )
            .child(dialog::section("AutoFormat As You Type"))
            .child(column().gap_1().child(links).child(grow).child(fill))
            .children(error_line(d.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_autocorrect),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(
                cx.listener(|this, _: &Confirm, window, cx| this.apply_autocorrect(window, cx)),
            )
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use gpui::accesskit::Role;
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    #[gpui::test]
    fn a_word_added_in_the_dialog_is_replaced_from_then_on(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        wb.update_in(vcx, |wb, window, cx| {
            wb.open_options_on("Proofing", window, cx);
        });
        vcx.run_until_parked();
        vcx.simulate_keystrokes("alt-a");
        vcx.run_until_parked();
        let frame = seen::last_frame();
        let of = |role: Role, name: &str| {
            frame
                .iter()
                .find(|a| a.role == role && a.label == name)
                .unwrap_or_else(|| panic!("no {name}"))
        };
        of(Role::Dialog, "AutoCorrect");
        of(Role::CheckBox, "Replace text as you type");
        assert!(of(Role::Button, "Delete").disabled);
        // The keyboard starts in Replace.
        vcx.simulate_input("zc");
        vcx.simulate_keystrokes("alt-w");
        vcx.simulate_input("zcel");
        vcx.simulate_keystrokes("alt-a alt-n");
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, cx| {
            wb.edit_autocorrect(cx, |d| {
                assert!(d.options.entries.contains(&("zc".into(), "zcel".into())));
                assert!(d.replace.text().is_empty());
                assert!(!d.options.days);
                // A word of the list can go.
                d.replace = TextBuffer::new("teh");
                d.delete();
            });
            wb.apply_autocorrect(window, cx);
            assert!(wb.options.focus.is_focused(window));
            wb.close_options(window, cx);
        });
        vcx.simulate_input("zc teh monday ");
        vcx.simulate_keystrokes("enter");
        wb.read_with(vcx, |wb, _| {
            let input = wb.state.input(CellRef::new(0, 0));
            assert_eq!(input.as_deref(), Some("zcel teh monday "));
        });
    }
}
