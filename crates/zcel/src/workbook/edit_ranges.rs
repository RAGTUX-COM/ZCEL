//! The Allow Edit Ranges dialog (Sheet > Allow Edit Ranges…, Excel's
//! Review > Allow Edit Ranges): the sheet's editable ranges with the
//! cells each refers to and whether it has a password and, on a
//! protected sheet, whether that was given; New…, Modify… and Delete
//! (refused while the sheet is protected, as in Excel); and Protect
//! Sheet… The grid does the work (`state/edit_ranges.rs`).

use gpui::{
    Context, Div, FocusHandle, MouseButton, MouseDownEvent, SharedString, Stateful, Window,
    actions, div, prelude::*, px,
};
use zcel_core::TextBuffer;

use super::dialog_field::{column, error_line, row};
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, colors, controls, dialog, widgets};
use crate::state::{BoxStyle, EditRange, NewPassword};

actions!(zcel, [AllowEditRanges]);

/// Excel's dialog is 382 wide with its frame and its list 267 by 90;
/// New Range is 353 wide.
const DIALOG_W: f32 = 382.;
const LIST_W: f32 = 267.;
const LIST_H: f32 = 90.;
const FORM_W: f32 = 353.;
const DIALOG_CONTEXT: &str = "EditRangesDialog";

/// A text field of the range form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Field {
    Title,
    Cells,
    Password,
    Confirm,
}

impl Field {
    /// Its text shows as bullets.
    pub(super) fn secret(self) -> bool {
        matches!(self, Self::Password | Self::Confirm)
    }
}

/// The New Range or Modify Range form.
struct RangeForm {
    /// The range modified; `None` for a new one.
    index: Option<usize>,
    title: TextBuffer,
    cells: TextBuffer,
    password: TextBuffer,
    confirm: TextBuffer,
    /// Modifying: the password typed replaces the range's.
    change_password: bool,
    field: Field,
}

impl RangeForm {
    fn buffer(&mut self, field: Field) -> &mut TextBuffer {
        match field {
            Field::Title => &mut self.title,
            Field::Cells => &mut self.cells,
            Field::Password => &mut self.password,
            Field::Confirm => &mut self.confirm,
        }
    }

    fn buffer_ref(&self, field: Field) -> &TextBuffer {
        match field {
            Field::Title => &self.title,
            Field::Cells => &self.cells,
            Field::Password => &self.password,
            Field::Confirm => &self.confirm,
        }
    }
}

pub(super) struct EditRangesDialog {
    selected: Option<usize>,
    form: Option<RangeForm>,
    error: Option<String>,
}

pub(super) struct EditRangesUi {
    pub(super) dialog: Option<EditRangesDialog>,
    pub(super) focus: FocusHandle,
}

impl EditRangesUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
        }
    }

    fn form(&mut self) -> Option<&mut RangeForm> {
        self.dialog.as_mut()?.form.as_mut()
    }

    pub(super) fn buffer(&mut self, field: Field) -> Option<&mut TextBuffer> {
        self.form()
            .filter(|f| f.field == field)
            .map(|f| f.buffer(field))
    }

    pub(super) fn buffer_ref(&self, field: Field) -> Option<&TextBuffer> {
        self.dialog
            .as_ref()?
            .form
            .as_ref()
            .filter(|f| f.field == field)
            .map(|f| f.buffer_ref(field))
    }
}

impl Workbook {
    pub(super) fn edit_ranges_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &AllowEditRanges, window, cx| {
            if this.is_modal() || !this.state.commit() {
                cx.notify();
                return;
            }
            let any = !this.state.edit_ranges().is_empty();
            this.edit_ranges.dialog = Some(EditRangesDialog {
                selected: any.then_some(0),
                form: None,
                error: None,
            });
            window.focus(&this.edit_ranges.focus, cx);
            cx.notify();
        }))
    }

    fn edit_ranges_dialog(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut EditRangesDialog),
    ) {
        if let Some(d) = &mut self.edit_ranges.dialog {
            f(d);
            cx.notify();
        }
    }

    fn close_edit_ranges(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit_ranges.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Opens the form for a new range (`index` `None`) or to modify one.
    fn open_range_form(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        self.dialog_keys.enter_field();
        let ranges = self.state.edit_ranges();
        let (title, cells) = match index.and_then(|i| ranges.get(i)) {
            Some(r) => (r.title.clone(), self.state.shown_reference(&r.refers_to)),
            None if index.is_some() => return,
            None => (
                self.state.next_range_title(),
                self.state.selection_refers_to(),
            ),
        };
        let mut title = TextBuffer::new(title);
        title.select_all();
        self.edit_ranges_dialog(cx, |d| {
            d.error = None;
            d.form = Some(RangeForm {
                index,
                title,
                cells: TextBuffer::new(cells),
                password: TextBuffer::default(),
                confirm: TextBuffer::default(),
                change_password: false,
                field: Field::Title,
            });
        });
    }

    fn delete_selected_range(&mut self, cx: &mut Context<Self>) {
        let Some(index) = self.edit_ranges.dialog.as_ref().and_then(|d| d.selected) else {
            return;
        };
        let mut result = Ok(());
        self.apply(cx, |s| result = s.delete_edit_range(index));
        let count = self.state.edit_ranges().len();
        self.edit_ranges_dialog(cx, |d| match result {
            Ok(()) => {
                d.error = None;
                d.selected = (count > 0).then(|| index.min(count - 1));
            }
            Err(e) => d.error = Some(e.to_owned()),
        });
    }

    fn confirm_range_form(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self
            .edit_ranges
            .dialog
            .as_ref()
            .and_then(|d| d.form.as_ref())
        else {
            return;
        };
        let sets_password = form.index.is_none() || form.change_password;
        if sets_password && form.password.text() != form.confirm.text() {
            self.edit_ranges_dialog(cx, |d| {
                d.error = Some("The passwords don't match.".into());
            });
            return;
        }
        let (index, title, cells, password) = (
            form.index,
            form.title.text().to_owned(),
            form.cells.text().to_owned(),
            form.password.text().to_owned(),
        );
        let mut result = Ok(());
        self.apply(cx, |s| {
            result = match index {
                None => s.add_edit_range(&title, &cells, &password),
                Some(i) => s.modify_edit_range(
                    i,
                    &title,
                    &cells,
                    if sets_password {
                        NewPassword::Set(&password)
                    } else {
                        NewPassword::Keep
                    },
                ),
            }
        });
        let count = self.state.edit_ranges().len();
        self.edit_ranges_dialog(cx, |d| match result {
            Ok(()) => {
                d.form = None;
                d.error = None;
                d.selected = Some(index.unwrap_or(count.saturating_sub(1)));
            }
            Err(e) => d.error = Some(e.to_owned()),
        });
    }

    /// Enter: the form's OK, else the dialog's.
    fn confirm_edit_ranges(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .edit_ranges
            .dialog
            .as_ref()
            .is_some_and(|d| d.form.is_some())
        {
            self.confirm_range_form(cx);
        } else {
            self.close_edit_ranges(window, cx);
        }
    }

    /// Escape: the form's Cancel, else the dialog's.
    fn cancel_edit_ranges(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .edit_ranges
            .dialog
            .as_ref()
            .is_some_and(|d| d.form.is_some())
        {
            self.edit_ranges_dialog(cx, |d| {
                d.form = None;
                d.error = None;
            });
        } else {
            self.close_edit_ranges(window, cx);
        }
    }

    #[track_caller]
    fn range_field(&self, field: Field, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let form = self
            .edit_ranges
            .dialog
            .as_ref()
            .and_then(|d| d.form.as_ref());
        let name = match field {
            Field::Title => "Title",
            Field::Cells => "Refers to cells",
            Field::Password => "Range password",
            Field::Confirm => "Reenter password to proceed",
        };
        let target = TextTarget::EditRanges(field);
        let text = form.map_or("", |f| f.buffer_ref(field).text());
        let current = form.is_some_and(|f| f.field == field);
        let enter = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            if let Some(f) = this.edit_ranges.form() {
                f.field = field;
                cx.notify();
            }
        };
        if field == Field::Cells {
            let style = BoxStyle::REFERENCE;
            self.dialog_ref_field(target, name, text, current, style, window, cx, enter)
        } else {
            let secret = field.secret();
            self.dialog_field(target, name, text, current, secret, window, cx, enter)
        }
    }

    /// The list of ranges, with Excel's two columns.
    fn render_range_list(
        &self,
        ranges: &[EditRange],
        selected: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let cell = |text: SharedString| {
            div()
                .w(px(LIST_W / 2. - 4.))
                .flex_none()
                .overflow_hidden()
                .whitespace_nowrap()
                .child(text)
        };
        let header = div()
            .flex()
            .flex_none()
            .px_1()
            .h(px(controls::LIST_ROW_H + 3.))
            .items_center()
            .border_b_1()
            .border_color(colors::stroke1())
            .child(cell("Title".into()))
            .child(cell("Refers to cells".into()));
        let list = widgets::list_box("Ranges", LIST_H)
            .w(px(LIST_W))
            .flex_none();
        let rows: Vec<Stateful<Div>> = ranges
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let cells = self.state.shown_reference(&r.refers_to);
                let name = format!("{}, {cells}, {}", r.title, r.access.label());
                let on = selected == Some(i);
                let row = dialog::option(div(), i, name, on, on, cx, move |this, _, cx| {
                    this.edit_ranges_dialog(cx, |d| d.selected = Some(i));
                });
                controls::list_row(row, on, false)
                    .cursor_pointer()
                    .child(cell(r.title.clone().into()))
                    .child(cell(cells.into()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.edit_ranges_dialog(cx, |d| d.selected = Some(i));
                            if event.click_count == 2 {
                                this.open_range_form(Some(i), cx);
                            }
                        }),
                    )
            })
            .collect();
        list.child(header).children(rows)
    }

    /// New Range or Modify Range: Excel's three fields one under
    /// another, and zcel's own for typing the password again, which
    /// Excel asks in a dialog after OK.
    fn render_range_form(
        &self,
        form: &RangeForm,
        error: Option<&str>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let title = if form.index.is_some() {
            "Modify Range"
        } else {
            "New Range"
        };
        let mut body = column()
            .mt_1()
            .gap_1()
            .child(dialog::label("&Title:"))
            .child(self.range_field(Field::Title, window, cx))
            .child(dialog::label("&Refers to cells:"))
            .child(self.range_field(Field::Cells, window, cx));
        if form.index.is_some() {
            let on = form.change_password;
            body = body.child(div().flex().child(dialog::checkbox(
                "&Change the range's password",
                on,
                cx,
                |this, _, cx| {
                    if let Some(f) = this.edit_ranges.form() {
                        f.change_password = !f.change_password;
                        cx.notify();
                    }
                },
            )));
        }
        if form.index.is_none() || form.change_password {
            body = body
                .child(dialog::label("Range &password:"))
                .child(self.range_field(Field::Password, window, cx))
                .child(dialog::label("Reenter password to proceed."))
                .child(self.range_field(Field::Confirm, window, cx));
        }
        // zcel's ranges open by password, not by who the user is.
        let buttons = div()
            .flex()
            .items_end()
            .justify_between()
            .child(dialog::disabled_button("P&ermissions\u{2026}"))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, |this, _, cx| this.confirm_range_form(cx)),
                dialog::button("Cancel", cx, |this, _, cx| {
                    this.edit_ranges_dialog(cx, |d| {
                        d.form = None;
                        d.error = None;
                    });
                }),
            ]));
        dialog::panel(title, FORM_W, self.bar_height() + 24., window, cx)
            .child(body)
            .children(error_line(error))
            .child(buttons)
    }

    /// Allow Users to Edit Ranges itself: the list with New, Modify and
    /// Delete beside it, and Protect Sheet, OK, Cancel and Apply under.
    fn render_ranges(
        &self,
        d: &EditRangesDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let ranges = self.state.edit_ranges();
        let protected = self.state.sheet_protection().is_some();
        let unlocked: Vec<&str> = ranges
            .iter()
            .filter(|r| r.access == crate::state::RangeAccess::Unlocked)
            .map(|r| r.title.as_str())
            .collect();
        let label = dialog::label("&Ranges unlocked by a password when sheet is protected:");
        let list = self.render_range_list(&ranges, d.selected, cx);
        let new = dialog::button("&New\u{2026}", cx, |this, _, cx| {
            if this.state.sheet_protection().is_some() {
                this.edit_ranges_dialog(cx, |d| {
                    d.error = Some(crate::state::EDIT_RANGES_PROTECTED.into());
                });
            } else {
                this.open_range_form(None, cx);
            }
        });
        // Without a range selected Excel greys Modify and Delete.
        let (modify, delete) = if d.selected.is_some_and(|i| i < ranges.len()) {
            (
                dialog::button("&Modify\u{2026}", cx, |this, _, cx| {
                    let selected = this.edit_ranges.dialog.as_ref().and_then(|d| d.selected);
                    if this.state.sheet_protection().is_some() {
                        this.edit_ranges_dialog(cx, |d| {
                            d.error = Some(crate::state::EDIT_RANGES_PROTECTED.into());
                        });
                    } else if selected.is_some() {
                        this.open_range_form(selected, cx);
                    }
                }),
                dialog::button("&Delete", cx, |this, _, cx| {
                    this.delete_selected_range(cx);
                }),
            )
        } else {
            (
                dialog::disabled_button("&Modify\u{2026}"),
                dialog::disabled_button("&Delete"),
            )
        };
        let beside = column()
            .gap(px(controls::BUTTON_GAP - 3.))
            .children([new, modify, delete].map(|b| b.min_w(px(controls::BUTTON_W))));
        // What zcel says of the sheet's state, which Excel does not.
        let state = if !protected {
            "Ranges with no password can be edited by anyone once the sheet is protected."
                .to_owned()
        } else if unlocked.is_empty() {
            "The sheet is protected and no range's password has been given.".to_owned()
        } else {
            format!(
                "The sheet is protected; unlocked by their password: {}.",
                unlocked.join(", ")
            )
        };
        let foot = dialog::buttons([
            dialog::button("Pr&otect Sheet\u{2026}", cx, |this, window, cx| {
                this.close_edit_ranges(window, cx);
                this.protect_sheet_dialog(window, cx);
            }),
            dialog::default_button("OK", cx, Self::close_edit_ranges),
            dialog::button("Cancel", cx, Self::cancel_edit_ranges),
            // Each change is made as it is asked for; nothing waits.
            dialog::disabled_button("&Apply"),
        ]);
        dialog::panel(
            "Allow Users to Edit Ranges",
            DIALOG_W,
            self.bar_height() + 24.,
            window,
            cx,
        )
        .child(
            column()
                .mt_1()
                .gap_1()
                .child(label)
                .child(
                    row()
                        .items_start()
                        .justify_between()
                        .child(list)
                        .child(beside),
                )
                .child(widgets::disabled_label(
                    "Specify who may edit the range without a password:",
                ))
                .child(
                    div()
                        .flex()
                        .child(dialog::disabled_button("&Permissions\u{2026}")),
                )
                .child(div().mt_1().h(px(1.)).bg(colors::stroke2()))
                .child(div().flex().child(dialog::disabled_checkbox(
                    "Pa&ste permissions information into a new workbook",
                    false,
                )))
                .child(
                    div()
                        .text_color(colors::fg3())
                        .child(SharedString::from(state)),
                ),
        )
        .children(error_line(d.error.as_deref()))
        .child(foot)
    }

    pub(super) fn render_edit_ranges_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let d = self.edit_ranges.dialog.as_ref()?;
        let panel = match &d.form {
            Some(form) => self.render_range_form(form, d.error.as_deref(), window, cx),
            None => self.render_ranges(d, window, cx),
        };
        let field = d.form.as_ref().map_or(Field::Title, |f| f.field);
        let panel = panel
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.edit_ranges.focus)
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_edit_ranges(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.cancel_edit_ranges(window, cx);
            }));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::modal_backdrop(cx))
                .child(self.text_keys(panel, TextTarget::EditRanges(field), cx)),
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
    fn the_ranges_dialog_and_new_range_are_laid_out_as_excels(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(AllowEditRanges);
        vcx.run_until_parked();
        of(Role::ListBox, "Ranges");
        assert_eq!(
            of(Role::Button, "New\u{2026}").shortcut.as_deref(),
            Some("Alt+N")
        );
        // No range yet: Modify and Delete wait, with what zcel has not.
        for name in ["Modify\u{2026}", "Delete", "Permissions\u{2026}", "Apply"] {
            assert!(of(Role::Button, name).disabled, "{name}");
        }
        assert!(
            of(
                Role::CheckBox,
                "Paste permissions information into a new workbook"
            )
            .disabled
        );
        assert_eq!(
            of(Role::Button, "Protect Sheet\u{2026}")
                .shortcut
                .as_deref(),
            Some("Alt+O")
        );
        of(Role::Button, "Cancel");
        // Alt+N opens New Range on its title.
        vcx.simulate_keystrokes("alt-n");
        vcx.run_until_parked();
        assert!(
            seen::last_frame()
                .iter()
                .any(|a| a.role == Role::Dialog && a.label == "New Range")
        );
        let title = of(Role::TextInput, "Title");
        assert!(title.current);
        assert_eq!(title.shortcut.as_deref(), Some("Alt+T"));
        assert_eq!(
            of(Role::TextInput, "Refers to cells").shortcut.as_deref(),
            Some("Alt+R")
        );
        assert_eq!(
            of(Role::PasswordInput, "Range password")
                .shortcut
                .as_deref(),
            Some("Alt+P")
        );
        assert!(of(Role::Button, "Permissions\u{2026}").disabled);
        // OK keeps the range; it is listed, and Modify and Delete wake.
        wb.update(vcx, |wb, cx| wb.confirm_range_form(cx));
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| wb.state.edit_ranges().len()), 1);
        vcx.simulate_keystrokes("alt-r");
        vcx.run_until_parked();
        assert!(!of(Role::Button, "Modify\u{2026}").disabled);
        assert_eq!(
            of(Role::Button, "Delete").shortcut.as_deref(),
            Some("Alt+D")
        );
    }
}
