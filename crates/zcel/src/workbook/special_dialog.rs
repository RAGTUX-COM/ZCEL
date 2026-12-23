//! The Go To Special dialog, opened from Go To's Special button and from
//! Find & Select. The engine finds the cells (`special_cells`); the grid
//! selects them (`state/names.rs`).

use gpui::{Action, Context, Div, Stateful, Window, actions, div, prelude::*, px};
use zcel_core::{SpecialCells, SpecialValues};

use super::dialog_field::{column, disabled_choice, row};
use super::document::Notice;
use super::forms::Form;
use super::{Cancel, Confirm, Workbook, dialog};

actions!(zcel, [GoToSpecial]);

/// Selects the cells of one kind at once, as the commands under Go To
/// Special in Find & Select do.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct SelectSpecial {
    pub what: SpecialCells,
}

/// Excel's dialog is 294 wide, its right column starting at the middle.
const DIALOG_W: f32 = 320.;
const COLUMN_W: f32 = 146.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Notes,
    Constants,
    Formulas,
    Blanks,
    Region,
    Array,
    Rows,
    Columns,
    Last,
    Visible,
    Conditional,
    Validation,
}

pub(super) struct SpecialDialog {
    kind: Kind,
    values: SpecialValues,
    /// Same, not All, under Data validation.
    same: bool,
}

impl SpecialDialog {
    fn what(&self) -> SpecialCells {
        match self.kind {
            Kind::Notes => SpecialCells::Notes,
            Kind::Constants => SpecialCells::Constants(self.values),
            Kind::Formulas => SpecialCells::Formulas(self.values),
            Kind::Blanks => SpecialCells::Blanks,
            Kind::Region => SpecialCells::CurrentRegion,
            Kind::Array => SpecialCells::CurrentArray,
            Kind::Rows => SpecialCells::RowDifferences,
            Kind::Columns => SpecialCells::ColumnDifferences,
            Kind::Last => SpecialCells::LastCell,
            Kind::Visible => SpecialCells::VisibleOnly,
            Kind::Conditional => SpecialCells::Conditional { same: self.same },
            Kind::Validation => SpecialCells::Validation { same: self.same },
        }
    }
}

impl Workbook {
    pub(super) fn on_special_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &GoToSpecial, window, cx| {
            this.open_special(window, cx);
        }))
        .on_action(cx.listener(|this, select: &SelectSpecial, _, cx| {
            if !this.is_modal() {
                this.select_special(select.what, cx);
            }
        }))
    }

    pub(super) fn open_special(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let form = Form::Special(SpecialDialog {
            kind: Kind::Notes,
            values: SpecialValues::ALL,
            same: false,
        });
        self.open_form(form, window, cx);
    }

    fn select_special(&mut self, what: SpecialCells, cx: &mut Context<Self>) {
        let mut found = Ok(None);
        self.apply(cx, |s| found = s.select_special(what));
        match found {
            Ok(Some(more)) => self.notice = Some(Notice::info(more)),
            Ok(None) => self.notice = None,
            Err(e) => self.notice = Some(Notice::error(e)),
        }
        cx.notify();
    }

    fn apply_special(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Form::Special(d)) = &self.forms.dialog {
            let what = d.what();
            self.close_form(window, cx);
            self.select_special(what, cx);
        }
    }

    fn edit_special(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut SpecialDialog)) {
        if let Some(Form::Special(d)) = &mut self.forms.dialog {
            f(d);
            cx.notify();
        }
    }

    pub(super) fn special_panel(
        &self,
        d: &SpecialDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let kind = |label: &'static str, kind: Kind, cx: &mut Context<Self>| {
            dialog::choice(label, d.kind == kind, cx, move |this, _, cx| {
                this.edit_special(cx, |d| d.kind = kind);
            })
        };
        // The kinds of values count for constants and formulas only.
        let valued = matches!(d.kind, Kind::Constants | Kind::Formulas);
        let value = |label: &'static str,
                     field: fn(&mut SpecialValues) -> &mut bool,
                     cx: &mut Context<Self>| {
            let mut values = d.values;
            let on = *field(&mut values);
            let check = if valued {
                dialog::checkbox(label, on, cx, move |this, _, cx| {
                    this.edit_special(cx, |d| *field(&mut d.values) ^= true);
                })
            } else {
                dialog::disabled_checkbox(label, on)
            };
            div().pl_5().child(check)
        };
        let mut notes = kind("&Notes", Kind::Notes, cx);
        let mut constants = kind("C&onstants", Kind::Constants, cx);
        let mut formulas = kind("&Formulas", Kind::Formulas, cx);
        let values = [
            value("N&umbers", |v| &mut v.numbers, cx),
            value("Te&xt", |v| &mut v.text, cx),
            value("Lo&gicals", |v| &mut v.logicals, cx),
            value("&Errors", |v| &mut v.errors, cx),
        ];
        let mut blanks = kind("Blan&ks", Kind::Blanks, cx);
        let mut region = kind("Current &region", Kind::Region, cx);
        let mut array = kind("Current &array", Kind::Array, cx);
        let objects = disabled_choice("O&bjects", false);
        let mut rows = kind("Ro&w differences", Kind::Rows, cx);
        let mut columns = kind("Colu&mn differences", Kind::Columns, cx);
        // They wait for the engine's search for precedents and
        // dependents; their levels go with them.
        let precedents = disabled_choice("&Precedents", false);
        let dependents = disabled_choice("&Dependents", false);
        let levels = [
            disabled_choice("D&irect only", true),
            disabled_choice("Al&l levels", false),
        ];
        let mut last = kind("La&st cell", Kind::Last, cx);
        let mut visible = kind("Visible cells onl&y", Kind::Visible, cx);
        let mut conditional = kind("Condi&tional formats", Kind::Conditional, cx);
        let mut validation = kind("Data &validation", Kind::Validation, cx);
        let which = if matches!(d.kind, Kind::Conditional | Kind::Validation) {
            let of = |label: &'static str, same: bool, cx: &mut Context<Self>| {
                dialog::choice(label, d.same == same, cx, move |this, _, cx| {
                    this.edit_special(cx, |d| d.same = same);
                })
            };
            let mut all = of("A&ll", false, cx);
            let mut same = of("Sam&e", true, cx);
            dialog::join([&mut all, &mut same]);
            [all, same]
        } else {
            [
                disabled_choice("A&ll", !d.same),
                disabled_choice("Sam&e", d.same),
            ]
        };
        dialog::join([
            &mut notes,
            &mut constants,
            &mut formulas,
            &mut blanks,
            &mut region,
            &mut array,
            &mut rows,
            &mut columns,
            &mut last,
            &mut visible,
            &mut conditional,
            &mut validation,
        ]);
        let left = column()
            .items_start()
            .w(px(COLUMN_W))
            .child(notes)
            .child(constants)
            .child(formulas)
            .children(values)
            .child(blanks)
            .child(region)
            .child(array)
            .child(objects);
        let right = column()
            .items_start()
            .w(px(COLUMN_W))
            .child(rows)
            .child(columns)
            .child(precedents)
            .child(dependents)
            .children(levels.map(|l| div().pl_5().child(l)))
            .child(last)
            .child(visible)
            .child(conditional)
            .child(validation)
            .children(which.map(|w| div().pl_5().child(w)));
        self.form_panel("Go To Special", DIALOG_W, window, cx)
            .child(dialog::section("Select"))
            .child(row().mt_2().items_start().child(left).child(right))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_special),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.apply_special(window, cx)))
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

    #[gpui::test]
    fn special_opens_from_go_to_and_selects_what_it_finds(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, input) in [("B2", "a"), ("B3", "=1+1"), ("B4", "=\"x\""), ("D6", "2")] {
            book.set_input(sheet, cell.parse().unwrap(), input).unwrap();
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        let selected = |vcx: &mut gpui::VisualTestContext| {
            vcx.update(|_, cx| {
                let wb = wb.read(cx);
                (
                    wb.state.selection().to_string(),
                    wb.notice.as_ref().map(|n| n.text.clone()),
                )
            })
        };
        // Alt+S on Go To, then Alt+F for Formulas.
        vcx.simulate_keystrokes("f5 alt-s");
        vcx.run_until_parked();
        let enabled = |name: &str| {
            seen::last_frame()
                .iter()
                .any(|n| n.role == Role::RadioButton && n.label == name && !n.disabled)
        };
        assert!(enabled("Blanks") && !enabled("Precedents"));
        vcx.simulate_keystrokes("alt-f enter");
        vcx.run_until_parked();
        assert_eq!(selected(vcx), ("B3:B4".into(), None));
        // Several areas found are all selected.
        vcx.dispatch_action(SelectSpecial {
            what: SpecialCells::Constants(SpecialValues::ALL),
        });
        vcx.run_until_parked();
        let (at, notice) = selected(vcx);
        assert_eq!(
            at, "B3:B4",
            "two cells selected are searched, not the sheet"
        );
        assert_eq!(notice.as_deref(), Some("No cells were found."));
        wb.update(vcx, |wb, _| wb.state.select("A1".parse().unwrap(), false));
        vcx.dispatch_action(SelectSpecial {
            what: SpecialCells::Constants(SpecialValues::ALL),
        });
        vcx.run_until_parked();
        let (at, notice) = selected(vcx);
        assert_eq!(at, "B2");
        assert_eq!(notice, None, "what was said of the search before is gone");
        let areas = wb.read_with(vcx, |wb, _| wb.state.areas());
        assert_eq!(areas.len(), 2, "both areas found are selected");
    }
}
