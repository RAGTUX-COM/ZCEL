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

use super::text_input::{Surface, TextTarget};
use super::{Cancel, Confirm, LINE_H, TabNext, TabPrev, Workbook, colors, dialog};
use crate::state::{EditRange, NewPassword};

actions!(zcel, [AllowEditRanges]);

const DIALOG_W: f32 = 460.;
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

    /// The fields Tab goes through.
    fn fields(&self) -> Vec<Field> {
        let mut fields = vec![Field::Title, Field::Cells];
        if self.index.is_none() || self.change_password {
            fields.extend([Field::Password, Field::Confirm]);
        }
        fields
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
        let ranges = self.state.edit_ranges();
        let (title, cells) = match index.and_then(|i| ranges.get(i)) {
            Some(r) => (r.title.clone(), r.refers_to.clone()),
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

    fn step_range_field(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(form) = self.edit_ranges.form() {
            let fields = form.fields();
            let i = fields.iter().position(|f| *f == form.field).unwrap_or(0);
            let n = fields.len();
            form.field = fields[if forward {
                (i + 1) % n
            } else {
                (i + n - 1) % n
            }];
            cx.notify();
        }
    }

    fn range_field(&self, field: Field, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let form = self
            .edit_ranges
            .dialog
            .as_ref()
            .and_then(|d| d.form.as_ref());
        let active =
            form.is_some_and(|f| f.field == field) && self.edit_ranges.focus.is_focused(window);
        let content = if active {
            self.text_view(
                Surface::Field(TextTarget::EditRanges(field)),
                LINE_H,
                window,
                cx,
            )
        } else {
            let text = form.map_or(String::new(), |f| f.buffer_ref(field).text().to_owned());
            div()
                .whitespace_nowrap()
                .child(SharedString::from(if field.secret() {
                    "\u{2022}".repeat(text.chars().count())
                } else {
                    text
                }))
        };
        let el = div()
            .flex_1()
            .h(px(LINE_H + 2.))
            .px_1()
            .flex()
            .items_center()
            .overflow_hidden()
            .bg(colors::surface())
            .border_1()
            .border_color(if active {
                colors::accent()
            } else {
                colors::header_border()
            })
            .cursor_text()
            .child(content)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.edit_ranges.focus, cx);
                    let same = this.edit_ranges.form().is_some_and(|f| f.field == field);
                    if same {
                        this.text_mouse_down(
                            Surface::Field(TextTarget::EditRanges(field)),
                            event,
                            window,
                            cx,
                        );
                    } else if let Some(f) = this.edit_ranges.form() {
                        f.field = field;
                        cx.notify();
                    }
                }),
            );
        dialog::field(
            el,
            match field {
                Field::Title => "Title",
                Field::Cells => "Refers to cells",
                Field::Password => "Range password",
                Field::Confirm => "Confirm password",
            },
            &form.map_or(String::new(), |f| f.buffer_ref(field).text().to_owned()),
            field.secret(),
            active,
        )
    }

    fn render_range_list(
        &self,
        ranges: &[EditRange],
        selected: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let cell = |w: f32, text: SharedString| {
            div()
                .w(px(w))
                .overflow_hidden()
                .whitespace_nowrap()
                .child(text)
        };
        let header = div()
            .flex()
            .px_1()
            .font_weight(gpui::FontWeight::BOLD)
            .child(cell(130., "Title".into()))
            .child(cell(200., "Refers to cells".into()))
            .child(cell(100., "Password".into()));
        let rows = ranges.iter().enumerate().map(|(i, r)| {
            let name = format!("{}, {}, {}", r.title, r.refers_to, r.access.label());
            let on = selected == Some(i);
            dialog::option(div(), i, name, on, on)
                .flex()
                .px_1()
                .h(px(LINE_H + 2.))
                .items_center()
                .cursor_pointer()
                .when(selected == Some(i), |d| {
                    d.bg(colors::header_active_bg())
                        .text_color(colors::accent())
                })
                .hover(|d| d.bg(colors::header_active_bg()))
                .child(cell(130., r.title.clone().into()))
                .child(cell(200., r.refers_to.clone().into()))
                .child(cell(100., r.access.label().into()))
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
        });
        dialog::list("Ranges")
            .mt_1()
            .flex()
            .flex_col()
            .border_1()
            .border_color(colors::header_border())
            .min_h(px(5. * (LINE_H + 2.)))
            .child(header)
            .children(rows)
    }

    pub(super) fn render_edit_ranges_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let d = self.edit_ranges.dialog.as_ref()?;
        let ranges = self.state.edit_ranges();
        let protected = self.state.sheet_protection().is_some();
        let mut panel = dialog::panel(
            "Allow Edit Ranges",
            DIALOG_W,
            self.bar_height() + 24.,
            window,
        )
        .key_context(DIALOG_CONTEXT)
        .track_focus(&self.edit_ranges.focus);
        if let Some(form) = &d.form {
            let row = |label: &'static str, field: Stateful<Div>| {
                div()
                    .mt_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(120.)).child(label))
                    .child(field)
            };
            panel = panel
                .child(dialog::title(if form.index.is_some() {
                    "Modify Range"
                } else {
                    "New Range"
                }))
                .child(row("Title:", self.range_field(Field::Title, window, cx)))
                .child(row(
                    "Refers to cells:",
                    self.range_field(Field::Cells, window, cx),
                ));
            if form.index.is_some() {
                let on = form.change_password;
                panel = panel.child(div().mt_2().child(dialog::checkbox(
                    "Change the range's password",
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
                panel = panel
                    .child(row(
                        "Range password:",
                        self.range_field(Field::Password, window, cx),
                    ))
                    .child(row(
                        "Type it again:",
                        self.range_field(Field::Confirm, window, cx),
                    ));
            }
            panel = panel
                .children(d.error.clone().map(|e| {
                    div()
                        .mt_1()
                        .text_color(colors::error())
                        .child(SharedString::from(e))
                }))
                .child(div().mt_3().flex().justify_end().gap_2().children([
                    dialog::button("OK", cx, |this, _, cx| this.confirm_range_form(cx)),
                    dialog::button("Cancel", cx, |this, _, cx| {
                        this.edit_ranges_dialog(cx, |d| {
                            d.form = None;
                            d.error = None;
                        });
                    }),
                ]));
        } else {
            let unlocked: Vec<&str> = ranges
                .iter()
                .filter(|r| r.access == crate::state::RangeAccess::Unlocked)
                .map(|r| r.title.as_str())
                .collect();
            panel = panel
                .child(dialog::title("Allow Users to Edit Ranges"))
                .child(
                    div()
                        .mt_2()
                        .child("Ranges unlocked by a password when the sheet is protected:"),
                )
                .child(self.render_range_list(&ranges, d.selected, cx))
                .child(
                    div()
                        .mt_1()
                        .text_color(colors::muted())
                        .child(SharedString::from(if !protected {
                            "Ranges with no password can be edited by anyone once the sheet is \
                         protected."
                                .to_owned()
                        } else if unlocked.is_empty() {
                            "The sheet is protected and no range's password has been given."
                                .to_owned()
                        } else {
                            format!(
                                "The sheet is protected; unlocked by their password: {}.",
                                unlocked.join(", ")
                            )
                        })),
                )
                .children(d.error.clone().map(|e| {
                    div()
                        .mt_1()
                        .text_color(colors::error())
                        .child(SharedString::from(e))
                }))
                .child(
                    div()
                        .mt_3()
                        .flex()
                        .justify_between()
                        .child(div().flex().gap_2().children([
                            dialog::button("New…", cx, |this, _, cx| {
                                if this.state.sheet_protection().is_some() {
                                    this.edit_ranges_dialog(cx, |d| {
                                        d.error = Some(crate::state::EDIT_RANGES_PROTECTED.into());
                                    });
                                } else {
                                    this.open_range_form(None, cx);
                                }
                            }),
                            dialog::button("Modify…", cx, |this, _, cx| {
                                let selected =
                                    this.edit_ranges.dialog.as_ref().and_then(|d| d.selected);
                                if this.state.sheet_protection().is_some() {
                                    this.edit_ranges_dialog(cx, |d| {
                                        d.error = Some(crate::state::EDIT_RANGES_PROTECTED.into());
                                    });
                                } else if selected.is_some() {
                                    this.open_range_form(selected, cx);
                                }
                            }),
                            dialog::button("Delete", cx, |this, _, cx| {
                                this.delete_selected_range(cx);
                            }),
                        ]))
                        .child(div().flex().gap_2().children([
                            dialog::button("Protect Sheet…", cx, |this, window, cx| {
                                this.close_edit_ranges(window, cx);
                                this.protect_sheet_dialog(window, cx);
                            }),
                            dialog::button("OK", cx, Self::close_edit_ranges),
                        ])),
                );
        }
        let field = d.form.as_ref().map_or(Field::Title, |f| f.field);
        let panel = panel
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_edit_ranges(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.cancel_edit_ranges(window, cx);
            }))
            .on_action(cx.listener(|this, _: &TabNext, _, cx| {
                this.step_range_field(true, cx);
            }))
            .on_action(cx.listener(|this, _: &TabPrev, _, cx| {
                this.step_range_field(false, cx);
            }));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::backdrop(cx, Self::close_edit_ranges))
                .child(self.text_keys(panel, TextTarget::EditRanges(field), cx)),
        )
    }
}
