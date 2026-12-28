//! Insert > Signature Line: the Signature Setup dialog, which asks who is
//! to sign and what they are told, for a new line and for one there is.
//! The work is done by `state/signature_lines.rs`. Signing itself, which
//! takes a certificate, is not here (ROADMAP.md, 0.4-K).

use gpui::{Context, Div, MenuItem, Stateful, Window, actions, div, prelude::*};
use zcel_core::signature::SignatureSetup;
use zcel_core::{DrawingId, TextBuffer};

use super::dialog_field::column;
use super::forms::Form;
use super::ribbon_actions::missing_item;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, dialog};
use crate::ribbon::facts::Facts;

actions!(zcel, [InsertSignatureLine, SignatureSetupAgain]);

const DIALOG_W: f32 = 372.;
const INSTRUCTIONS_H: f32 = 66.;

/// The list of the ribbon's button. Excel's other item opens a page of
/// companies that sell signing.
pub fn signature_menu(_: &Facts) -> Vec<MenuItem> {
    vec![
        MenuItem::action(
            "Microsoft Office Signature Line\u{2026}",
            InsertSignatureLine,
        ),
        missing_item("Add Signature Services\u{2026}"),
    ]
}

/// What the menu of a line starts with.
pub(super) fn line_menu() -> [MenuItem; 3] {
    [
        missing_item("Sign\u{2026}"),
        MenuItem::action("Signature Setup\u{2026}", SignatureSetupAgain),
        MenuItem::separator(),
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Signer,
    Title,
    Email,
    Instructions,
}

pub(super) struct SignatureDialog {
    /// The line set up again; `None` for a new one.
    line: Option<DrawingId>,
    signer: TextBuffer,
    title: TextBuffer,
    email: TextBuffer,
    instructions: TextBuffer,
    comments: bool,
    date: bool,
    field: Field,
}

impl SignatureDialog {
    fn of(line: Option<DrawingId>, setup: SignatureSetup) -> Self {
        let mut signer = TextBuffer::new(setup.signer);
        signer.select_all();
        Self {
            line,
            signer,
            title: TextBuffer::new(setup.title),
            email: TextBuffer::new(setup.email),
            instructions: TextBuffer::new(setup.instructions),
            comments: setup.comments,
            date: setup.date,
            field: Field::Signer,
        }
    }

    fn setup(&self) -> SignatureSetup {
        let line = |buffer: &TextBuffer| buffer.text().trim().to_owned();
        SignatureSetup {
            signer: line(&self.signer),
            title: line(&self.title),
            email: line(&self.email),
            instructions: self.instructions.text().to_owned(),
            comments: self.comments,
            date: self.date,
        }
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        Some(match self.field {
            Field::Signer => &mut self.signer,
            Field::Title => &mut self.title,
            Field::Email => &mut self.email,
            Field::Instructions => &mut self.instructions,
        })
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        Some(self.text_of(self.field))
    }

    fn text_of(&self, field: Field) -> &TextBuffer {
        match field {
            Field::Signer => &self.signer,
            Field::Title => &self.title,
            Field::Email => &self.email,
            Field::Instructions => &self.instructions,
        }
    }

    /// Whether the field typed in is the one of several lines.
    pub(super) fn in_lines(&self) -> bool {
        self.field == Field::Instructions
    }
}

impl Workbook {
    pub(super) fn signature_line_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &InsertSignatureLine, window, cx| {
            let mut may = !this.is_modal();
            if may {
                this.update(cx, |s| may = s.may_insert_object());
            }
            if may {
                let dialog = SignatureDialog::of(None, SignatureSetup::default());
                this.open_form(Form::Signature(Box::new(dialog)), window, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &SignatureSetupAgain, window, cx| {
            if let Some(id) = this.state.selected_signature_line() {
                this.set_up_signature_line(id, window, cx);
            }
        }))
    }

    /// Asks for the setup of a line there is, unless it may not change.
    pub(super) fn set_up_signature_line(
        &mut self,
        id: DrawingId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut may = !self.is_modal();
        if may {
            self.update(cx, |s| may = s.may_set_up_signature_line(id));
        }
        let setup = self.state.signature_line(id).map(|l| l.setup.clone());
        if let Some(setup) = setup.filter(|_| may) {
            let dialog = SignatureDialog::of(Some(id), setup);
            self.open_form(Form::Signature(Box::new(dialog)), window, cx);
        }
    }

    fn edit_signature(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut SignatureDialog)) {
        if let Some(Form::Signature(d)) = &mut self.forms.dialog {
            f(d);
            cx.notify();
        }
    }

    fn apply_signature(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::Signature(d)) = &self.forms.dialog else {
            return;
        };
        let (line, setup) = (d.line, d.setup());
        self.close_form(window, cx);
        self.apply(cx, |s| {
            match line {
                None => s.insert_signature_line(setup),
                Some(id) => s.set_up_signature_line(id, setup),
            };
        });
    }

    pub(super) fn signature_panel(
        &self,
        d: &SignatureDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let enter = |field| {
            move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                this.edit_signature(cx, |d| d.field = field);
            }
        };
        let mut body = column().gap_1();
        for (field, label, name) in [
            (
                Field::Signer,
                "&Suggested signer (for example, John Doe):",
                "Suggested signer (for example, John Doe)",
            ),
            (
                Field::Title,
                "Suggested signer's &title (for example, Manager):",
                "Suggested signer's title (for example, Manager)",
            ),
            (
                Field::Email,
                "Suggested signer's &e-mail address:",
                "Suggested signer's e-mail address",
            ),
        ] {
            let label = dialog::label(label);
            let text = self.dialog_field(
                TextTarget::Form,
                name,
                d.text_of(field).text(),
                d.field == field,
                false,
                window,
                cx,
                enter(field),
            );
            body = body.child(label).child(text);
        }
        let label = dialog::label("&Instructions to the signer:");
        let instructions = self.form_lines(
            "Instructions to the signer",
            &d.instructions,
            d.field == Field::Instructions,
            INSTRUCTIONS_H,
            window,
            cx,
            enter(Field::Instructions),
        );
        let comments = dialog::checkbox(
            "Allow the signer to add &comments in the Sign dialog",
            d.comments,
            cx,
            |this, _, cx| this.edit_signature(cx, |d| d.comments = !d.comments),
        );
        let date = dialog::checkbox(
            "Show sign &date in signature line",
            d.date,
            cx,
            |this, _, cx| this.edit_signature(cx, |d| d.date = !d.date),
        );
        self.form_panel("Signature Setup", DIALOG_W, window, cx)
            .child(body.child(label).child(instructions))
            .child(div().mt_2().flex().child(comments))
            .child(div().flex().child(date))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_signature),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(
                cx.listener(|this, _: &Confirm, window, cx| this.apply_signature(window, cx)),
            )
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use gpui::accesskit::Role;
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn workbook(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        (wb, vcx)
    }

    fn setups(wb: &Entity<Workbook>, vcx: &VisualTestContext) -> Vec<SignatureSetup> {
        wb.read_with(vcx, |wb, _| {
            assert!(wb.forms.dialog.is_none());
            let state = &wb.state;
            let ids: Vec<_> = state.drawings().map(|d| d.id).collect();
            ids.iter()
                .filter_map(|id| Some(state.signature_line(*id)?.setup.clone()))
                .collect()
        })
    }

    #[gpui::test]
    fn a_line_is_set_up_from_the_keyboard_and_again(cx: &mut TestAppContext) {
        let (wb, vcx) = workbook(cx);
        vcx.dispatch_action(InsertSignatureLine);
        vcx.run_until_parked();
        let named = |role: Role| -> Vec<String> {
            seen::last_frame()
                .into_iter()
                .filter(|a| a.role == role)
                .map(|a| a.label.to_string())
                .collect()
        };
        assert!(named(Role::CheckBox).contains(&"Show sign date in signature line".to_owned()));
        // The instructions, longer than the box is wide, can be read.
        let lines = vcx.debug_bounds("idle-line").expect("shown");
        assert!(
            f32::from(lines.size.height) >= 2. * crate::workbook::LINE_H,
            "{lines:?}"
        );
        vcx.simulate_input("Ada Example");
        vcx.simulate_keystrokes("tab");
        vcx.simulate_input("Head of Tests");
        vcx.simulate_keystrokes("alt-e");
        vcx.simulate_input("ada@example.com");
        // Enter breaks a line of the instructions.
        vcx.simulate_keystrokes("alt-i ctrl-a");
        vcx.simulate_input("Read.");
        vcx.simulate_keystrokes("enter");
        vcx.simulate_input("Sign.");
        vcx.simulate_keystrokes("alt-c alt-d enter");
        let set = SignatureSetup {
            signer: "Ada Example".to_owned(),
            title: "Head of Tests".to_owned(),
            email: "ada@example.com".to_owned(),
            instructions: "Read.\nSign.".to_owned(),
            comments: true,
            date: false,
        };
        assert_eq!(setups(&wb, vcx), std::slice::from_ref(&set));
        // The line on the sheet is told by its alternative text.
        vcx.run_until_parked();
        assert!(seen::last_frame().iter().any(|a| a.role == Role::Image
            && a.label == zcel_core::signature::DESCRIPTION
            && a.kind.as_deref() == Some("signature line")));

        // It is selected: set up again, it starts from what it has.
        vcx.dispatch_action(SignatureSetupAgain);
        vcx.simulate_input("Grace");
        vcx.simulate_keystrokes("enter");
        let again = SignatureSetup {
            signer: "Grace".to_owned(),
            ..set.clone()
        };
        assert_eq!(setups(&wb, vcx), std::slice::from_ref(&again));
        // Escape changes nothing, and each was one step.
        vcx.dispatch_action(SignatureSetupAgain);
        vcx.simulate_input("Nobody");
        vcx.simulate_keystrokes("escape");
        assert_eq!(setups(&wb, vcx), [again]);
        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.undo()));
        assert_eq!(setups(&wb, vcx), [set]);
        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.undo()));
        assert_eq!(setups(&wb, vcx), []);
    }

    #[gpui::test]
    fn a_protected_sheet_opens_no_dialog(cx: &mut TestAppContext) {
        let (wb, vcx) = workbook(cx);
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.protect_sheet(zcel_core::SheetProtection::default(), "")
            });
        });
        vcx.dispatch_action(InsertSignatureLine);
        assert!(wb.read_with(vcx, |wb, _| wb.forms.dialog.is_none()));
    }
}
