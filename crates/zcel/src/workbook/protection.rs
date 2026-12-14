//! Protecting sheets and the workbook: the Protect Sheet dialog (a
//! password, typed twice, and what users may still do), Protect
//! Workbook (a password for the structure), and the password asked for
//! to unprotect either. What protection refuses is said in the status
//! bar (see `GridState::take_refusal`).

use gpui::{
    Context, Div, FocusHandle, MenuItem, ScrollHandle, Stateful, Window, actions, div, prelude::*,
    px,
};
use zcel_core::{SheetProtection, TextBuffer};

use super::dialog_field::{column, error_line};
use super::document::Notice;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, colors, dialog};

actions!(
    zcel,
    [
        ProtectSheet,
        UnprotectSheet,
        ProtectWorkbook,
        UnprotectWorkbook
    ]
);

/// Excel's widths with the frame: Protect Sheet 290, the workbook's and
/// the unprotecting ones 283; the box of allowances is 253 high.
const SHEET_W: f32 = 290.;
const WORKBOOK_W: f32 = 283.;
const UNLOCK_W: f32 = 380.;
const ALLOWANCES_H: f32 = 253.;
const DIALOG_CONTEXT: &str = "ProtectionDialog";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    ProtectSheet,
    UnprotectSheet,
    ProtectWorkbook,
    UnprotectWorkbook,
    /// The password of an editable range, asked for when one of its cells
    /// is changed.
    UnlockRange,
}

impl Kind {
    /// Whether the password is typed twice.
    fn confirms(self) -> bool {
        matches!(self, Self::ProtectSheet | Self::ProtectWorkbook)
    }
}

pub(super) struct ProtectionDialog {
    kind: Kind,
    password: TextBuffer,
    confirm: TextBuffer,
    /// Typing goes to the confirmation field.
    second: bool,
    options: SheetProtection,
    error: Option<String>,
    /// Where the box of allowances is scrolled to.
    scroll: ScrollHandle,
}

pub(super) struct ProtectionUi {
    pub(super) dialog: Option<ProtectionDialog>,
    pub(super) focus: FocusHandle,
}

impl ProtectionUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
        }
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        self.dialog.as_mut().map(|d| {
            if d.second {
                &mut d.confirm
            } else {
                &mut d.password
            }
        })
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.dialog
            .as_ref()
            .map(|d| if d.second { &d.confirm } else { &d.password })
    }
}

/// The Sheet menu's protection items.
pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::separator(),
        MenuItem::action("Protect Sheet…", ProtectSheet),
        MenuItem::action("Unprotect Sheet…", UnprotectSheet),
        MenuItem::action("Allow Edit Ranges…", super::edit_ranges::AllowEditRanges),
        MenuItem::action("Protect Workbook…", ProtectWorkbook),
        MenuItem::action("Unprotect Workbook…", UnprotectWorkbook),
    ]
}

/// The allowances Protect Sheet lists, with how each is named.
type Allowance = (&'static str, fn(&mut SheetProtection) -> &mut bool);

const ALLOWANCES: [Allowance; 14] = [
    ("Select &locked cells", |p| &mut p.select_locked_cells),
    ("Select &unlocked cells", |p| &mut p.select_unlocked_cells),
    ("&Format cells", |p| &mut p.format_cells),
    ("For&mat columns", |p| &mut p.format_columns),
    ("Format &rows", |p| &mut p.format_rows),
    ("&Insert columns", |p| &mut p.insert_columns),
    ("I&nsert rows", |p| &mut p.insert_rows),
    ("Insert &hyperlinks", |p| &mut p.insert_hyperlinks),
    ("&Delete columns", |p| &mut p.delete_columns),
    ("Delete ro&ws", |p| &mut p.delete_rows),
    ("&Sort", |p| &mut p.sort),
    ("Use &AutoFilter", |p| &mut p.auto_filter),
    ("Use Pi&votTable and PivotChart", |p| &mut p.pivot_tables),
    ("Edit &objects", |p| &mut p.edit_objects),
];

impl Workbook {
    pub(super) fn protection_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ProtectSheet, window, cx| {
            this.protect_sheet_dialog(window, cx);
        }))
        .on_action(cx.listener(|this, _: &UnprotectSheet, window, cx| {
            if this.state.sheet_protection().is_none() {
                this.notice = Some(Notice::info("The sheet isn't protected."));
                cx.notify();
            } else if this.state.sheet_has_password() {
                this.open_protection(Kind::UnprotectSheet, window, cx);
            } else {
                let mut result = Ok(());
                this.update(cx, |s| result = s.unprotect_sheet(""));
                this.report_protection(result, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &ProtectWorkbook, window, cx| {
            if this.state.workbook_protected() {
                this.notice = Some(Notice::info("The workbook is protected already."));
                cx.notify();
                return;
            }
            this.open_protection(Kind::ProtectWorkbook, window, cx);
        }))
        .on_action(cx.listener(|this, _: &UnprotectWorkbook, window, cx| {
            if !this.state.workbook_protected() {
                this.notice = Some(Notice::info("The workbook isn't protected."));
                cx.notify();
            } else if this.state.workbook_has_password() {
                this.open_protection(Kind::UnprotectWorkbook, window, cx);
            } else {
                let mut result = Ok(());
                this.update(cx, |s| result = s.unprotect_workbook(""));
                this.report_protection(result, cx);
            }
        }))
    }

    /// Opens Protect Sheet, unless the sheet is protected already.
    pub(super) fn protect_sheet_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.sheet_protection().is_some() {
            self.notice = Some(Notice::info("The sheet is protected already."));
            cx.notify();
            return;
        }
        self.open_protection(Kind::ProtectSheet, window, cx);
    }

    fn report_protection(&mut self, result: Result<(), &'static str>, cx: &mut Context<Self>) {
        if let Err(e) = result {
            self.notice = Some(Notice::error(e));
        }
        cx.notify();
    }

    fn open_protection(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        self.protection.dialog = Some(ProtectionDialog {
            kind,
            password: TextBuffer::default(),
            confirm: TextBuffer::default(),
            second: false,
            options: SheetProtection::default(),
            error: None,
            scroll: ScrollHandle::new(),
        });
        window.focus(&self.protection.focus, cx);
        cx.notify();
    }

    /// Asks for an editable range's password when the grid wants it.
    pub(super) fn ask_range_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.take_unlock_request().is_some() {
            self.open_protection(Kind::UnlockRange, window, cx);
            if self.protection.dialog.is_none() {
                self.state.cancel_unlock();
            }
        }
    }

    fn close_protection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.protection.dialog.take()
            && d.kind == Kind::UnlockRange
        {
            self.state.cancel_unlock();
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn edit_protection(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut ProtectionDialog)) {
        if let Some(d) = &mut self.protection.dialog {
            f(d);
            cx.notify();
        }
    }

    fn confirm_protection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.protection.dialog.as_ref() else {
            return;
        };
        let (kind, password) = (d.kind, d.password.text().to_owned());
        if kind.confirms() && d.confirm.text() != password {
            self.edit_protection(cx, |d| {
                d.error = Some("The passwords don't match.".into());
            });
            return;
        }
        let options = d.options.clone();
        let mut result = Ok(());
        self.apply(cx, |s| match kind {
            Kind::ProtectSheet => s.protect_sheet(options, &password),
            Kind::UnprotectSheet => result = s.unprotect_sheet(&password),
            Kind::ProtectWorkbook => s.protect_workbook(&password),
            Kind::UnprotectWorkbook => result = s.unprotect_workbook(&password),
            Kind::UnlockRange => result = s.unlock_range(&password),
        });
        match result {
            Ok(()) => {
                // What asked for the password has carried on.
                self.protection.dialog = None;
                self.close_protection(window, cx);
            }
            Err(e) => self.edit_protection(cx, |d| d.error = Some(e.to_owned())),
        }
    }

    /// A password field; its text shows as bullets.
    #[track_caller]
    fn password_field(
        &self,
        second: bool,
        name: &'static str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let d = self.protection.dialog.as_ref();
        let text = d
            .map(|d| if second { &d.confirm } else { &d.password })
            .map_or("", |b| b.text());
        self.dialog_field(
            TextTarget::Protection,
            name,
            text,
            d.is_some_and(|d| d.second == second),
            true,
            window,
            cx,
            move |this, _, cx| this.edit_protection(cx, |d| d.second = second),
        )
    }

    pub(super) fn render_protection_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let d = self.protection.dialog.as_ref()?;
        // Excel's titles, labels and widths. Its Protect Workbook is
        // "Protect Structure and Windows".
        let (title, width, label, name) = match d.kind {
            Kind::ProtectSheet => (
                "Protect Sheet",
                SHEET_W,
                "&Password to unprotect sheet",
                "Password to unprotect sheet",
            ),
            Kind::UnprotectSheet => ("Unprotect Sheet", WORKBOOK_W, "&Password:", "Password"),
            Kind::ProtectWorkbook => (
                "Protect Structure and Windows",
                WORKBOOK_W,
                "&Password (optional):",
                "Password (optional)",
            ),
            Kind::UnprotectWorkbook => ("Unprotect Workbook", WORKBOOK_W, "&Password:", "Password"),
            Kind::UnlockRange => (
                "Unlock Range",
                UNLOCK_W,
                "&Enter the password to change this cell:",
                "Password",
            ),
        };
        let mut body = column().mt_1().gap_1();
        if d.kind == Kind::UnlockRange {
            body = body.child("A cell you are trying to change is password protected.");
        }
        body = body
            .child(dialog::label(label))
            .child(self.password_field(false, name, window, cx));
        // Excel asks for the password again in a dialog of its own,
        // Confirm Password, after OK; zcel asks here, in its words.
        if d.kind.confirms() {
            body = body
                .child(dialog::label("Reenter password to proceed."))
                .child(self.password_field(true, "Reenter password to proceed", window, cx));
        }
        if d.kind == Kind::ProtectSheet {
            let options = d.options.clone();
            // The box scrolls: a checkbox the keys reach below what shows
            // is scrolled into view.
            let make = || -> Vec<gpui::Stateful<Div>> {
                ALLOWANCES
                    .iter()
                    .map(|(label, field)| {
                        let mut copy = options.clone();
                        let on = *field(&mut copy);
                        let field = *field;
                        dialog::checkbox(*label, on, cx, move |this, _, cx| {
                            this.edit_protection(cx, |d| {
                                let flag = field(&mut d.options);
                                *flag = !*flag;
                            });
                        })
                    })
                    .collect()
            };
            let boxes = dialog::scrolled(&d.scroll, make);
            // Protecting is what the dialog does, and zcel keeps no
            // scenarios: Excel's first and last boxes are shown, fixed.
            body = body
                .child(dialog::disabled_checkbox(
                    "Protect worksheet and &contents of locked cells",
                    true,
                ))
                .child("Allow all users of this worksheet to")
                .child(
                    div()
                        .id("protection-allowances")
                        .h(px(ALLOWANCES_H))
                        .px_1()
                        .flex()
                        .flex_col()
                        .items_start()
                        .overflow_y_scroll()
                        .track_scroll(&d.scroll)
                        .bg(colors::bg1())
                        .border_1()
                        .border_color(colors::stroke_control())
                        .children(boxes)
                        .child(dialog::disabled_checkbox("&Edit scenarios", false)),
                );
        }
        if d.kind == Kind::ProtectWorkbook {
            // zcel protects the structure and no more; Excel greys
            // Windows too.
            body = body.child("Protect workbook for").child(
                column()
                    .pl_2()
                    .items_start()
                    .child(dialog::disabled_checkbox("&Structure", true))
                    .child(dialog::disabled_checkbox("&Windows", false)),
            );
        }
        let panel = dialog::panel(title, width, self.bar_height() + 24., window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.protection.focus)
            .child(body)
            .children(error_line(d.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_protection),
                dialog::button("Cancel", cx, Self::close_protection),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_protection(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_protection(window, cx);
            }));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::backdrop(cx, Self::close_protection))
                .child(self.text_keys(panel, TextTarget::Protection, cx)),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use gpui::accesskit::{Role, Toggled};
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
    fn protect_sheet_and_workbook_are_laid_out_as_excels(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(ProtectSheet);
        vcx.run_until_parked();
        let password = of(Role::PasswordInput, "Password to unprotect sheet");
        assert_eq!(password.shortcut.as_deref(), Some("Alt+P"));
        assert!(password.current);
        let fixed = of(
            Role::CheckBox,
            "Protect worksheet and contents of locked cells",
        );
        assert!(fixed.disabled && fixed.toggled == Some(Toggled::True));
        assert!(of(Role::CheckBox, "Edit scenarios").disabled);
        let boxes: Vec<(String, bool)> = seen::last_frame()
            .into_iter()
            .filter(|a| a.role == Role::CheckBox && !a.disabled)
            .map(|a| (a.label.to_string(), a.toggled == Some(Toggled::True)))
            .collect();
        assert_eq!(boxes.len(), 14);
        assert_eq!(boxes[0], ("Select locked cells".to_owned(), true));
        assert_eq!(boxes[1], ("Select unlocked cells".to_owned(), true));
        assert!(boxes[2..].iter().all(|(_, on)| !on));
        assert_eq!(boxes[12].0, "Use PivotTable and PivotChart");
        // Excel's keys tick: Alt+S lets everyone sort.
        assert_eq!(
            of(Role::CheckBox, "Delete rows").shortcut.as_deref(),
            Some("Alt+W")
        );
        vcx.simulate_keystrokes("alt-s");
        vcx.run_until_parked();
        assert_eq!(of(Role::CheckBox, "Sort").toggled, Some(Toggled::True));
        wb.update_in(vcx, |wb, window, cx| wb.confirm_protection(window, cx));
        vcx.run_until_parked();
        let protection = wb.read_with(vcx, |wb, _| {
            assert!(wb.protection.dialog.is_none());
            wb.state.sheet_protection().cloned()
        });
        assert!(protection.is_some_and(|p| p.sort && !p.format_cells));

        vcx.dispatch_action(ProtectWorkbook);
        vcx.run_until_parked();
        assert!(
            seen::last_frame()
                .iter()
                .any(|a| a.role == Role::Dialog && a.label == "Protect Structure and Windows")
        );
        of(Role::PasswordInput, "Password (optional)");
        let structure = of(Role::CheckBox, "Structure");
        assert!(structure.disabled && structure.toggled == Some(Toggled::True));
        assert!(of(Role::CheckBox, "Windows").disabled);
    }
    #[gpui::test]
    fn the_keys_scroll_the_allowances_to_the_box_they_reach(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(ProtectSheet);
        vcx.run_until_parked();
        let scrolled = |vcx: &mut gpui::VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let scroll = &wb.protection.dialog.as_ref().unwrap().scroll;
                (scroll.offset().y, scroll.max_offset().y)
            })
        };
        let (top, most) = scrolled(vcx);
        assert_eq!(top, gpui::px(0.));
        assert!(most > gpui::px(0.), "the box scrolls");
        // Scrolled to its foot, as the wheel leaves it, the list comes
        // back up for the first box when Tab reaches it from the two
        // password fields.
        wb.update(vcx, |wb, cx| {
            let scroll = &wb.protection.dialog.as_ref().unwrap().scroll;
            scroll.set_offset(gpui::point(gpui::px(0.), -most));
            cx.notify();
        });
        vcx.run_until_parked();
        assert_eq!(scrolled(vcx).0, -most);
        vcx.simulate_keystrokes("tab tab");
        vcx.run_until_parked();
        let first = seen::last_frame().into_iter().find(|a| a.current).unwrap();
        assert_eq!(first.label.as_ref(), "Select locked cells");
        // The least that shows the box whole: the list's own edge may
        // stay above it.
        let (y, _) = scrolled(vcx);
        assert!(y > -most && y > gpui::px(-4.), "{y:?} of {most:?}");
    }
}
