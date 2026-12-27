//! Create Names from Selection (the dialog of four sides, ticked as
//! Excel ticks them for the selection) and Use in Formula, whose list
//! puts a name into the formula being typed. The names themselves are
//! the engine's (`zcel_core::book::create_names`) and the grid's
//! (`state/create_names.rs`).

use gpui::{Action, Context, Div, MenuItem, SharedString, Stateful, Window, actions, prelude::*};
use zcel_core::LabelSides;

use super::dialog_field::column;
use super::document::Notice;
use super::forms::Form;
use super::{Cancel, Confirm, Workbook, dialog};

actions!(zcel, [CreateFromSelection]);

/// Puts the name into the entry, as picking it under Use in Formula does.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct UseName {
    pub name: SharedString,
}

/// Excel's dialog is 208 wide.
const DIALOG_W: f32 = 232.;

pub(super) struct CreateNamesDialog {
    sides: LabelSides,
}

/// Use in Formula's list: the names, by name.
pub fn use_in_formula_menu(names: &[SharedString]) -> Vec<MenuItem> {
    if names.is_empty() {
        return vec![super::ribbon_actions::missing_item("No names are defined")];
    }
    names
        .iter()
        .map(|name| MenuItem::action(name.clone(), UseName { name: name.clone() }))
        .collect()
}

impl Workbook {
    pub(super) fn on_create_names_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &CreateFromSelection, window, cx| {
            this.open_create_names(window, cx);
        }))
        .on_action(cx.listener(|this, use_name: &UseName, _, cx| {
            if !this.is_modal() {
                let name = use_name.name.clone();
                this.update(cx, |s| s.use_in_formula(&name));
            }
        }))
    }

    pub(super) fn open_create_names(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || self.naming_refused(cx) || !self.state.commit() {
            cx.notify();
            return;
        }
        let sides = self.state.guessed_label_sides();
        self.open_form(Form::CreateNames(CreateNamesDialog { sides }), window, cx);
    }

    fn apply_create_names(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::CreateNames(d)) = &self.forms.dialog else {
            return;
        };
        let sides = d.sides;
        self.close_form(window, cx);
        let mut made = Ok(crate::state::NamesMade::default());
        self.apply(cx, |s| made = s.create_names(sides));
        match made {
            Ok(made) if made.left_out > 0 => {
                self.notice = Some(Notice::info(format!(
                    "{} of the labels make names zcel cannot hold; the other {} were made.",
                    made.left_out, made.made
                )));
            }
            Ok(_) => {}
            Err(e) => self.notice = Some(Notice::error(e)),
        }
        cx.notify();
    }

    fn edit_create_names(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut LabelSides)) {
        if let Some(Form::CreateNames(d)) = &mut self.forms.dialog {
            f(&mut d.sides);
            cx.notify();
        }
    }

    pub(super) fn create_names_panel(
        &self,
        d: &CreateNamesDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let side = |label: &'static str,
                    field: fn(&mut LabelSides) -> &mut bool,
                    cx: &mut Context<Self>| {
            let mut sides = d.sides;
            let on = *field(&mut sides);
            dialog::checkbox(label, on, cx, move |this, _, cx| {
                this.edit_create_names(cx, |sides| *field(sides) ^= true);
            })
        };
        let sides = column()
            .items_start()
            .mt_2()
            .child(side("&Top row", |s| &mut s.top, cx))
            .child(side("&Left column", |s| &mut s.left, cx))
            .child(side("&Bottom row", |s| &mut s.bottom, cx))
            .child(side("&Right column", |s| &mut s.right, cx));
        self.form_panel("Create Names from Selection", DIALOG_W, window, cx)
            .child(dialog::section("Create names from values in the:"))
            .child(sides)
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_create_names),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.apply_create_names(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use gpui::accesskit::{Role, Toggled};
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;
    use crate::workbook::names::DefineName;

    fn open<'a>(
        cells: &[(&str, &str)],
        cx: &'a mut TestAppContext,
    ) -> (Entity<Workbook>, &'a mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, input) in cells {
            book.set_input(sheet, cell.parse().unwrap(), input).unwrap();
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn names(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Vec<(String, String)> {
        wb.read_with(vcx, |wb, _| {
            let names = wb.state.name_list().into_iter();
            names.map(|n| (n.name, n.formula)).collect()
        })
    }

    const SALES: &[(&str, &str)] = &[
        ("A1", "Region"),
        ("B1", "Q1"),
        ("A2", "North"),
        ("B2", "5"),
        ("A3", "South"),
        ("B3", "7"),
    ];

    #[gpui::test]
    fn the_dialog_opens_with_excels_ticks_and_makes_the_names(cx: &mut TestAppContext) {
        let (wb, vcx) = open(SALES, cx);
        vcx.simulate_keystrokes("shift-down shift-down shift-right");
        vcx.simulate_keystrokes("ctrl-shift-f3");
        vcx.run_until_parked();
        let ticked = |name: &str| {
            let frame = seen::last_frame();
            let found = frame
                .iter()
                .find(|n| n.role == Role::CheckBox && n.label == name);
            found.map(|n| n.toggled == Some(Toggled::True))
        };
        assert_eq!(ticked("Top row"), Some(true));
        assert_eq!(ticked("Left column"), Some(true));
        assert_eq!(ticked("Bottom row"), Some(false));
        assert_eq!(ticked("Right column"), Some(false));
        // Alt+L unticks the left column; Enter makes the top row's names.
        vcx.simulate_keystrokes("alt-l");
        vcx.run_until_parked();
        assert_eq!(ticked("Left column"), Some(false));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.forms.dialog.is_none()));
        assert_eq!(
            names(&wb, vcx),
            [
                ("Q1_".to_owned(), "Sheet1!$B$2:$B$3".to_owned()),
                ("Region".to_owned(), "Sheet1!$A$2:$A$3".to_owned()),
            ]
        );
        // One step.
        vcx.simulate_keystrokes(crate::workbook::primary("z"));
        vcx.run_until_parked();
        assert!(names(&wb, vcx).is_empty());
        // Labels with no cells beside them: said, and nothing made.
        vcx.simulate_keystrokes(crate::workbook::primary("home"));
        vcx.simulate_keystrokes("shift-right ctrl-shift-f3");
        vcx.run_until_parked();
        assert_eq!(ticked("Left column"), Some(true));
        vcx.simulate_keystrokes("alt-t enter");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            let notice = wb.notice.as_ref().map_or("", |n| n.text.as_str());
            assert!(notice.starts_with("There are no cells between the labels"));
        });
        assert!(names(&wb, vcx).is_empty());
    }

    #[gpui::test]
    fn define_name_is_new_name_by_itself_with_the_label_proposed(cx: &mut TestAppContext) {
        let (wb, vcx) = open(SALES, cx);
        vcx.simulate_keystrokes("down right");
        vcx.dispatch_action(DefineName);
        vcx.run_until_parked();
        let field = |name: &str| {
            let frame = seen::last_frame();
            let found = frame
                .iter()
                .find(|n| n.role == Role::TextInput && n.label == name);
            found.and_then(|n| n.value.clone())
        };
        assert_eq!(field("Name").as_deref(), Some("North"));
        assert_eq!(field("Refers to").as_deref(), Some("=Sheet1!$B$2"));
        // Typing replaces the proposed name; Enter defines it and the
        // dialog is gone, with no Name Manager left behind it.
        vcx.simulate_keystrokes("u p enter");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.names.dialog.is_none()));
        assert_eq!(
            names(&wb, vcx),
            [("up".to_owned(), "Sheet1!$B$2".to_owned())]
        );
        // Escape closes it too.
        vcx.dispatch_action(DefineName);
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.names.dialog.is_some()));
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.names.dialog.is_none()));
    }

    #[gpui::test]
    fn use_in_formula_lists_the_names_and_types_the_one_picked(cx: &mut TestAppContext) {
        let (wb, vcx) = open(SALES, cx);
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.define_name("Rate", None, "0.5").unwrap();
                s.define_name("First", None, "Sheet1!$B$2").unwrap();
            });
        });
        let listed = wb.read_with(vcx, |wb, _| wb.ribbon_facts_for_tests().names);
        assert_eq!(listed, ["First", "Rate"]);
        let menu = use_in_formula_menu(&listed);
        assert_eq!(menu.len(), 2);
        vcx.simulate_keystrokes(crate::workbook::primary("home"));
        vcx.simulate_keystrokes("right right");
        vcx.dispatch_action(UseName {
            name: "Rate".into(),
        });
        vcx.simulate_keystrokes("*");
        // While the formula is typed, the next name goes in at the caret.
        vcx.dispatch_action(UseName {
            name: "First".into(),
        });
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            let c1 = "C1".parse().unwrap();
            assert_eq!(wb.state.input(c1).as_deref(), Some("=Rate*First"));
            assert_eq!(wb.state.display(c1).as_deref(), Some("2.5"));
        });
    }
}
