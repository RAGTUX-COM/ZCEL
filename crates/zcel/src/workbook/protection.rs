//! Protecting sheets and the workbook: the Protect Sheet dialog (a
//! password, typed twice, and what users may still do), Protect
//! Workbook (a password for the structure), and the password asked for
//! to unprotect either. What protection refuses is said in the status
//! bar (see `GridState::take_refusal`).

use gpui::{
    Context, Div, FocusHandle, MenuItem, MouseButton, MouseDownEvent, SharedString, Stateful,
    Window, actions, div, prelude::*, px,
};
use zcel_core::{SheetProtection, TextBuffer};

use super::document::Notice;
use super::text_input::{Surface, TextTarget};
use super::{Cancel, Confirm, LINE_H, TabNext, TabPrev, Workbook, colors, dialog};

actions!(
    zcel,
    [
        ProtectSheet,
        UnprotectSheet,
        ProtectWorkbook,
        UnprotectWorkbook
    ]
);

const DIALOG_W: f32 = 380.;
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
    ("Select locked cells", |p| &mut p.select_locked_cells),
    ("Select unlocked cells", |p| &mut p.select_unlocked_cells),
    ("Format cells", |p| &mut p.format_cells),
    ("Format columns", |p| &mut p.format_columns),
    ("Format rows", |p| &mut p.format_rows),
    ("Insert columns", |p| &mut p.insert_columns),
    ("Insert rows", |p| &mut p.insert_rows),
    ("Insert hyperlinks", |p| &mut p.insert_hyperlinks),
    ("Delete columns", |p| &mut p.delete_columns),
    ("Delete rows", |p| &mut p.delete_rows),
    ("Sort", |p| &mut p.sort),
    ("Use AutoFilter", |p| &mut p.auto_filter),
    ("Use pivot tables", |p| &mut p.pivot_tables),
    ("Edit objects", |p| &mut p.edit_objects),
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
    fn password_field(
        &self,
        second: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let d = self.protection.dialog.as_ref();
        let active =
            d.is_some_and(|d| d.second == second) && self.protection.focus.is_focused(window);
        let content = if active {
            self.text_view(Surface::Field(TextTarget::Protection), LINE_H, window, cx)
        } else {
            let n = d
                .map(|d| if second { &d.confirm } else { &d.password })
                .map_or(0, |b| b.text().chars().count());
            div().child(SharedString::from("\u{2022}".repeat(n)))
        };
        let el = div()
            .flex_1()
            .h(px(LINE_H + 2.))
            .px_1()
            .flex()
            .items_center()
            .overflow_hidden()
            .bg(colors::bg1())
            .border_1()
            .border_color(if active {
                colors::stroke_focus()
            } else {
                colors::stroke_control()
            })
            .cursor_text()
            .child(content)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.protection.focus, cx);
                    this.edit_protection(cx, |d| d.second = second);
                }),
            );
        dialog::field(
            el,
            if second {
                "Confirm password"
            } else {
                "Password"
            },
            "",
            true,
            active,
        )
    }

    pub(super) fn render_protection_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let d = self.protection.dialog.as_ref()?;
        let title = match d.kind {
            Kind::ProtectSheet => "Protect Sheet",
            Kind::UnprotectSheet => "Unprotect Sheet",
            Kind::ProtectWorkbook => "Protect Workbook",
            Kind::UnprotectWorkbook => "Unprotect Workbook",
            Kind::UnlockRange => "Unlock Range",
        };
        let row = |label: &'static str, field: Stateful<Div>| {
            div()
                .mt_2()
                .flex()
                .items_center()
                .gap_2()
                .child(div().w(px(130.)).child(label))
                .child(field)
        };
        let mut panel = dialog::panel(title, DIALOG_W, self.bar_height() + 24., window)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.protection.focus)
            .child(dialog::title(title))
            .when(d.kind == Kind::UnlockRange, |panel| {
                panel.child(
                    div()
                        .mt_2()
                        .child("A cell you are trying to change is password protected."),
                )
            })
            .child(row(
                if d.kind.confirms() {
                    "Password (optional)"
                } else {
                    "Password"
                },
                self.password_field(false, window, cx),
            ));
        if d.kind.confirms() {
            panel = panel.child(row("Type it again", self.password_field(true, window, cx)));
        }
        if d.kind == Kind::ProtectSheet {
            let options = d.options.clone();
            panel = panel.child(dialog::section("Allow everyone to")).child(
                div()
                    .mt_1()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(ALLOWANCES.iter().map(|(label, field)| {
                        let mut copy = options.clone();
                        let on = *field(&mut copy);
                        let field = *field;
                        dialog::checkbox(*label, on, cx, move |this, _, cx| {
                            this.edit_protection(cx, |d| {
                                let flag = field(&mut d.options);
                                *flag = !*flag;
                            });
                        })
                    })),
            );
        }
        if d.kind == Kind::ProtectWorkbook {
            panel = panel.child(
                div()
                    .mt_2()
                    .text_color(colors::fg3())
                    .child("Sheets can't be added, deleted, renamed, moved, hidden or shown."),
            );
        }
        let panel = panel
            .children(d.error.clone().map(|e| {
                div()
                    .mt_1()
                    .text_color(colors::danger_fg())
                    .child(SharedString::from(e))
            }))
            .child(div().mt_3().flex().justify_end().gap_2().children([
                dialog::button("Cancel", cx, Self::close_protection),
                dialog::button("OK", cx, Self::confirm_protection),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_protection(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_protection(window, cx);
            }))
            .on_action(cx.listener(|this, _: &TabNext, _, cx| {
                this.edit_protection(cx, |d| d.second = d.kind.confirms() && !d.second);
            }))
            .on_action(cx.listener(|this, _: &TabPrev, _, cx| {
                this.edit_protection(cx, |d| d.second = d.kind.confirms() && !d.second);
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
