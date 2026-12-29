//! Defined names in the window: the Name Manager dialog (list, new, edit,
//! delete, scope) and the dropdown of names on the name box.

use std::rc::Rc;

use gpui::accesskit::{HasPopup, Role};
use gpui::{
    Context, Div, FocusHandle, KeyBinding, MenuItem, MouseButton, MouseDownEvent, PromptLevel,
    ScrollHandle, SharedString, Stateful, Window, actions, div, prelude::*, px,
};
use zcel_core::{SheetId, TextBuffer};

use super::a11y_shell::{Access, Press, on_expand};
use super::apply_names::ApplyNames;
use super::controls::Glyph;
use super::create_names::CreateFromSelection;
use super::dialog_field::{self, column, error_line, glyph_button, row};
use super::text_input::TextTarget;
use super::{CONTEXT, Cancel, Confirm, Workbook, colors, controls, dialog, formula_bar, widgets};
use crate::state::{BoxStyle, GridState, ListedName, NameFilter};
use crate::workbook::tokens::{self, TokenStyle};

actions!(zcel, [NameManager, DefineName]);

const DIALOG_CONTEXT: &str = "NameManager";
const ROW_H: f32 = 24.;
/// How cells are written into a box for what a name refers to.
const NAME_BOX: BoxStyle = BoxStyle::FORMULA.named();
const NO_DEFINITION: &str = "Type what the name refers to";
const KEEP_CHANGES: &str = "Do you want to save the changes you made to the name reference?";
const DROPDOWN_W: f32 = 240.;
/// The chevron of the name box (10 pixels, 6 from the box's edge).
const NAME_CHEVRON: f32 = 10.;
const NAME_CHEVRON_PAD: f32 = 6.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    Name,
    Comment,
    RefersTo,
}

/// The form for a new name or one being edited.
pub(super) struct NameForm {
    /// The name being edited, or `None` for a new one.
    editing: Option<(String, Option<SheetId>)>,
    /// It is a table's name, of which only the name itself can be changed.
    table: bool,
    name: TextBuffer,
    refers_to: TextBuffer,
    scope: Option<SheetId>,
    comment: TextBuffer,
    field: Field,
}

pub(super) struct NameDialog {
    /// The names the filter leaves.
    names: Vec<ListedName>,
    filter: NameFilter,
    selected: Option<usize>,
    scroll: ScrollHandle,
    /// The box under the list: what the selected name refers to, and
    /// whether it is being typed in.
    refers_to: TextBuffer,
    typing: bool,
    form: Option<NameForm>,
    error: Option<String>,
    /// New Name opened by itself (Define Name), not from the manager:
    /// OK and Cancel close it.
    alone: bool,
}

pub(super) struct NamesUi {
    pub(super) dialog: Option<NameDialog>,
    /// The question whether to keep what was typed under the list is
    /// being asked, or whether to delete a name.
    asking: bool,
    pub(super) focus: FocusHandle,
    /// The name box's dropdown of names is open.
    pub(super) dropdown: bool,
}

impl NamesUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            asking: false,
            focus: cx.focus_handle(),
            dropdown: false,
        }
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        let d = self.dialog.as_mut()?;
        let Some(form) = &mut d.form else {
            return d.typing.then_some(&mut d.refers_to);
        };
        Some(match form.field {
            Field::Name => &mut form.name,
            Field::Comment => &mut form.comment,
            Field::RefersTo => &mut form.refers_to,
        })
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        let d = self.dialog.as_ref()?;
        let Some(form) = &d.form else {
            return d.typing.then_some(&d.refers_to);
        };
        Some(match form.field {
            Field::Name => &form.name,
            Field::Comment => &form.comment,
            Field::RefersTo => &form.refers_to,
        })
    }
}

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("ctrl-f3", NameManager, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-f3", CreateFromSelection, Some(CONTEXT)),
    ]
}

pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::separator(),
        MenuItem::action("Name Manager…", NameManager),
        MenuItem::action("Define Name…", DefineName),
        MenuItem::action("Apply Names…", ApplyNames),
        MenuItem::action("Create Names from Selection…", CreateFromSelection),
    ]
}

impl Workbook {
    pub(super) fn open_name_manager(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.commit() {
            cx.notify();
            return;
        }
        self.names.dropdown = false;
        self.names.dialog = Some(NameDialog {
            names: Vec::new(),
            filter: NameFilter::default(),
            selected: None,
            scroll: ScrollHandle::new(),
            refers_to: TextBuffer::default(),
            typing: false,
            form: None,
            error: None,
            alone: false,
        });
        // Excel's opens with the first name selected.
        self.list_names(0);
        window.focus(&self.names.focus, cx);
        cx.notify();
    }

    /// What a name refers to, as it is shown and typed.
    fn shown_definition(&self, name: &ListedName) -> String {
        self.state.shown_definition(&name.info.formula)
    }

    /// Reads the names again and selects the one at `row`, or the last.
    fn list_names(&mut self, row: usize) {
        let names = self.state.listed_names();
        let Some(d) = &mut self.names.dialog else {
            return;
        };
        let filter = d.filter;
        d.names = names.into_iter().filter(|n| filter.leaves(n)).collect();
        self.choose_name(row);
    }

    /// Selects the name at `row` of the list, or the last.
    fn choose_name(&mut self, row: usize) {
        let row = self.names.dialog.as_ref().and_then(|d| {
            let last = d.names.len().checked_sub(1)?;
            Some(row.min(last))
        });
        let chosen = row.and_then(|i| self.names.dialog.as_ref()?.names.get(i));
        let shown = chosen.map(|n| self.shown_definition(n));
        if let Some(d) = &mut self.names.dialog {
            d.selected = row;
            widgets::show_row(&d.scroll, ROWS_H, row.unwrap_or(0));
            d.refers_to = TextBuffer::new(shown.unwrap_or_default());
            d.typing = false;
            d.error = None;
        }
    }

    /// Whether the box under the list holds something else than the
    /// selected name refers to.
    fn refers_to_changed(&self) -> bool {
        let Some(d) = self.names.dialog.as_ref().filter(|d| d.form.is_none()) else {
            return false;
        };
        let chosen = d.selected.and_then(|i| d.names.get(i));
        chosen.is_some_and(|n| self.shown_definition(n) != d.refers_to.text())
    }

    /// Gives the selected name what the box under the list holds. False,
    /// with the reason said, when it cannot be.
    fn take_refers_to(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.refers_to_changed() {
            return true;
        }
        let Some(d) = &self.names.dialog else {
            return true;
        };
        let Some((row, name)) = d.selected.and_then(|i| Some((i, d.names.get(i)?))) else {
            return true;
        };
        let (name, scope) = (name.info.name.clone(), name.info.scope);
        let result = match self.state.typed_definition(d.refers_to.text()) {
            None => Err(NO_DEFINITION.to_owned()),
            Some(kept) => {
                let mut result = Ok(());
                self.update_name(cx, |s| result = s.define_name(&name, scope, &kept));
                result
            }
        };
        cx.notify();
        match result {
            Ok(()) => {
                self.list_names(row);
                true
            }
            Err(e) => {
                self.edit_name_dialog(cx, |d| d.error = Some(e));
                false
            }
        }
    }

    /// Runs `then` once what was typed under the list is settled: Excel
    /// asks whether to keep it when another name is chosen or the dialog
    /// closed.
    fn settle_refers_to(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.names.asking {
            return;
        }
        if !self.refers_to_changed() {
            return then(self, window, cx);
        }
        self.names.asking = true;
        let answers = ["Yes", "No"];
        let answer = window.prompt(PromptLevel::Warning, KEEP_CHANGES, None, &answers, cx);
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            let _ = this.update_in(cx, |wb, window, cx| {
                wb.names.asking = false;
                let settled = match answer {
                    Ok(0) => wb.take_refers_to(cx),
                    Ok(_) => {
                        wb.drop_refers_to(cx);
                        true
                    }
                    Err(_) => false,
                };
                if settled {
                    then(wb, window, cx);
                }
            });
        })
        .detach();
    }

    /// Puts back what the selected name refers to in the box under the
    /// list.
    fn drop_refers_to(&mut self, cx: &mut Context<Self>) {
        if let Some(row) = self.names.dialog.as_ref().and_then(|d| d.selected) {
            self.choose_name(row);
        }
        cx.notify();
    }

    /// Whether the sheet is protected, which is said.
    pub(super) fn naming_refused(&mut self, cx: &mut Context<Self>) -> bool {
        let mut refused = false;
        self.apply(cx, |s| refused = s.refuse_naming());
        refused
    }

    /// Define Name: New Name by itself, for the selection, with the
    /// label beside the active cell proposed as the name.
    pub(super) fn open_define_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || self.naming_refused(cx) {
            return;
        }
        self.open_name_manager(window, cx);
        let proposed = self.state.proposed_name();
        if let Some(d) = &mut self.names.dialog {
            d.alone = true;
        } else {
            return;
        }
        self.start_name_form(false, cx);
        self.edit_name_dialog(cx, |d| {
            d.names.clear();
            if let Some(form) = &mut d.form {
                form.name = TextBuffer::new(proposed);
                form.name.select_all();
            }
        });
    }

    /// Leaves New Name or Edit Name: for the manager's list, or for the
    /// sheet when New Name was opened by itself.
    fn leave_name_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.names.dialog.as_ref().is_some_and(|d| d.alone) {
            self.close_name_manager(window, cx);
        } else {
            self.edit_name_dialog(cx, |d| {
                d.form = None;
                d.error = None;
            });
        }
    }

    fn close_name_manager(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.names.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Runs `f`, which changes a name, for as long as a command may take,
    /// what it leaves uncalculated going on after it.
    fn update_name(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut GridState)) {
        let run = super::calculating::command_run(cx);
        self.apply(cx, |s| match run {
            Some(run) => run.watch(|| f(s)),
            None => f(s),
        });
    }

    fn edit_name_dialog(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut NameDialog)) {
        if let Some(d) = &mut self.names.dialog {
            f(d);
            cx.notify();
        }
    }

    /// Opens the form for a new name (defined as the selection) or for
    /// the selected name.
    fn start_name_form(&mut self, edit: bool, cx: &mut Context<Self>) {
        self.dialog_keys.enter_field();
        let definition = self.state.selection_definition();
        let definition = self.state.shown_definition(&definition);
        let dialog = self.names.dialog.as_ref();
        let shown = dialog
            .and_then(|d| d.names.get(d.selected?))
            .map(|n| self.shown_definition(n))
            .unwrap_or_default();
        self.edit_name_dialog(cx, |d| {
            d.error = None;
            let existing = edit
                .then(|| d.selected.and_then(|i| d.names.get(i)))
                .flatten();
            d.form = Some(match existing {
                Some(n) => NameForm {
                    editing: Some((n.info.name.clone(), n.info.scope)),
                    table: n.table,
                    name: TextBuffer::new(n.info.name.clone()),
                    refers_to: TextBuffer::new(shown),
                    scope: n.info.scope,
                    comment: TextBuffer::new(n.info.comment.clone().unwrap_or_default()),
                    field: Field::Name,
                },
                None => NameForm {
                    editing: None,
                    table: false,
                    name: TextBuffer::default(),
                    refers_to: TextBuffer::new(definition),
                    scope: None,
                    comment: TextBuffer::default(),
                    field: Field::Name,
                },
            });
        });
    }

    /// Saves the form: defines or edits the name, then refreshes the list.
    fn save_name_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.names.dialog.as_ref().and_then(|d| d.form.as_ref()) else {
            return;
        };
        let name = form.name.text().trim().to_owned();
        let refers_to = self.state.typed_definition(form.refers_to.text());
        let (scope, editing, table) = (form.scope, form.editing.clone(), form.table);
        let comment: String = form.comment.text().chars().take(MOST_COMMENT).collect();
        let old = editing.as_ref().map(|(name, on)| (name.as_str(), *on));
        let result = if table {
            let old = old.map(|(name, _)| name).unwrap_or_default();
            let mut result = Ok(());
            if old != name {
                self.apply(cx, |s| result = s.rename_table_named(old, &name));
            }
            result.map_err(str::to_owned)
        } else if let Some(taken) = self.state.name_is_taken(&name, scope, old) {
            Err(taken.to_owned())
        } else if let Some(refers_to) = refers_to {
            let mut result = Ok(());
            // The calculation a renaming or a definition needs goes on
            // after a moment, like that of an entry.
            self.update_name(cx, |s| {
                result = s.save_name(old, &name, scope, &refers_to, &comment);
            });
            result
        } else {
            Err(NO_DEFINITION.to_owned())
        };
        let alone = self.names.dialog.as_ref().is_some_and(|d| d.alone);
        if alone && result.is_ok() {
            self.close_name_manager(window, cx);
            return;
        }
        if let Err(e) = result {
            self.edit_name_dialog(cx, |d| d.error = Some(e));
            return;
        }
        self.edit_name_dialog(cx, |d| d.form = None);
        self.list_names(0);
        let row = self.names.dialog.as_ref().and_then(|d| {
            let same = |n: &ListedName| n.info.name.eq_ignore_ascii_case(&name);
            let mut names = d.names.iter();
            names.position(|n| same(n) && (table || n.info.scope == scope))
        });
        if let Some(row) = row {
            self.choose_name(row);
        }
    }

    /// Delete: asks, as Excel does, and deletes the selected name.
    fn delete_selected_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((row, name)) = self.names.dialog.as_ref().and_then(|d| {
            let row = d.selected?;
            Some((row, d.names.get(row)?.info.clone()))
        }) else {
            return;
        };
        if self.names.asking {
            return;
        }
        self.names.asking = true;
        let question = format!("Are you sure you want to delete the name {}?", name.name);
        let answers = ["OK", "Cancel"];
        let answer = window.prompt(PromptLevel::Warning, &question, None, &answers, cx);
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            let _ = this.update_in(cx, |wb, _, cx| {
                wb.names.asking = false;
                if answer == Ok(0) {
                    wb.update_name(cx, |s| {
                        s.delete_name(&name.name, name.scope);
                    });
                    wb.list_names(row);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Goes to a name's cells, as typing it in the name box would.
    fn go_to_name(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.names.dropdown = false;
        window.focus(&self.focus, cx);
        let mut result = Ok(());
        self.update(cx, |s| result = s.name_box_enter(&name));
        if let Err(e) = result {
            self.notice = Some(super::document::Notice::error(e));
            cx.notify();
        }
    }

    /// The dropdown button beside the name box, and the list it opens.
    pub(super) fn render_name_dropdown_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let press: Press = Rc::new(|this, _, cx| {
            this.names.dropdown = !this.names.dropdown;
            cx.notify();
        });
        let el = Access::new(Role::Button, "Names")
            .popup(HasPopup::Listbox)
            .expanded(self.names.dropdown)
            .apply(div().id("name-dropdown"));
        on_expand(el, self.names.dropdown, cx, press)
            .w(px(NAME_CHEVRON + 2. * NAME_CHEVRON_PAD))
            .h_full()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|d| d.bg(colors::bg1_hover()))
            .child(super::chrome::icon(
                "chevron_down",
                NAME_CHEVRON,
                colors::fg2(),
            ))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.names.dropdown = !this.names.dropdown;
                    cx.notify();
                }),
            )
    }

    pub(super) fn render_name_dropdown(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.names.dropdown {
            return None;
        }
        let names = self.state.name_list();
        let rows: Vec<Div> = if names.is_empty() {
            vec![
                div()
                    .px_2()
                    .h(px(ROW_H))
                    .flex()
                    .items_center()
                    .text_color(colors::fg3())
                    .child("No names defined"),
            ]
        } else {
            names
                .iter()
                .map(|n| {
                    let name = n.name.clone();
                    div()
                        .h(px(ROW_H))
                        .px_2()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .cursor_pointer()
                        .hover(|d| d.bg(colors::bg1_hover()))
                        .child(SharedString::from(n.name.clone()))
                        .child(
                            div()
                                .text_color(colors::fg3())
                                .child(SharedString::from(n.scope_label.clone())),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.go_to_name(name.clone(), window, cx);
                            }),
                        )
                })
                .collect()
        };
        // Under the name box.
        let top = self.formula_bar_top() + formula_bar::BOX_TOP + formula_bar::BOX_H;
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::backdrop(cx, |this, _, cx| {
                    this.names.dropdown = false;
                    cx.notify();
                }))
                .child(
                    div()
                        .absolute()
                        .left(px(formula_bar::BAND_PAD))
                        .top(px(top))
                        .w(px(DROPDOWN_W))
                        .py_1()
                        .flex()
                        .flex_col()
                        .bg(colors::bg1())
                        .border_1()
                        .border_color(colors::stroke_accessible())
                        .radius_medium()
                        .elevation(tokens::SHADOW16)
                        .text_color(colors::fg1())
                        .type_body()
                        .children(rows)
                        .child(
                            div()
                                .mt_1()
                                .pt_1()
                                .border_t_1()
                                .border_color(colors::stroke1())
                                .child(
                                    div()
                                        .h(px(ROW_H))
                                        .px_2()
                                        .flex()
                                        .items_center()
                                        .cursor_pointer()
                                        .hover(|d| d.bg(colors::bg1_hover()))
                                        .child("Name Manager…")
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                                cx.stop_propagation();
                                                this.open_name_manager(window, cx);
                                            }),
                                        ),
                                ),
                        ),
                ),
        )
    }

    /// A text field of the New Name form.
    #[track_caller]
    fn nm_field(
        &self,
        field: Field,
        form: &NameForm,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (name, buffer) = match field {
            Field::Name => ("Name", &form.name),
            Field::Comment => ("Comment", &form.comment),
            Field::RefersTo => ("Refers to", &form.refers_to),
        };
        let enter = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            this.edit_name_dialog(cx, |d| {
                if let Some(f) = &mut d.form {
                    f.field = field;
                }
            });
        };
        let current = form.field == field;
        if field == Field::Comment {
            return self.dialog_text_box(
                TextTarget::Names,
                name,
                buffer.text(),
                current,
                COMMENT_H,
                window,
                cx,
                enter,
            );
        }
        self.dialog_ref_field(
            TextTarget::Names,
            name,
            buffer.text(),
            current,
            (field == Field::RefersTo).then_some(NAME_BOX),
            window,
            cx,
            enter,
        )
    }

    /// New Name or Edit Name, which stands in the Name Manager's place
    /// while it is open, as in Excel: the name, its scope, its comment
    /// and what it refers to.
    fn render_name_form(
        &self,
        form: &NameForm,
        error: Option<&str>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let lead = |label: Div| label.w(px(FORM_LABEL_W));
        // Made in the order they are drawn, which is the order Tab takes
        // them in.
        let name_label = lead(dialog::label("&Name:"));
        let name = self.nm_field(Field::Name, form, window, cx).flex_1();
        let scopes: Vec<(SharedString, Option<SheetId>)> =
            std::iter::once(("Workbook".into(), None))
                .chain(self.state.book.sheet_ids().into_iter().map(|s| {
                    let name = self.state.book.sheet_name(s).to_owned();
                    (name.into(), Some(s))
                }))
                .collect();
        let labels: Vec<SharedString> = scopes.iter().map(|(label, _)| label.clone()).collect();
        let at = scopes.iter().position(|(_, scope)| *scope == form.scope);
        let scope_label = lead(dialog::label("&Scope:"));
        // A table is the workbook's.
        let fixed: Vec<usize> = match form.table {
            true => (1..labels.len()).collect(),
            false => Vec::new(),
        };
        let scope = widgets::combo("Scope", &labels, at, &fixed, SCOPE_W, cx, {
            move |this, at, _, cx| {
                let scope = scopes[at].1;
                this.edit_name_dialog(cx, |d| {
                    if let Some(f) = &mut d.form {
                        f.scope = scope;
                    }
                });
            }
        });
        // zcel keeps no comments of tables.
        let (comment_label, comment) = match form.table {
            true => (
                lead(widgets::disabled_label("C&omment:")),
                dialog_field::disabled_field("Comment", String::new())
                    .h(px(COMMENT_H))
                    .items_start(),
            ),
            false => (
                lead(dialog::label("C&omment:")),
                self.nm_field(Field::Comment, form, window, cx),
            ),
        };
        let comment = comment.flex_1();
        let refers_label = lead(dialog::label("&Refers to:"));
        let refers_to = match form.table {
            true => dialog_field::disabled_field("Refers to", form.refers_to.text().to_owned()),
            false => self.nm_field(Field::RefersTo, form, window, cx),
        };
        let refers_to = refers_to.flex_1();
        let title = if form.editing.is_some() {
            "Edit Name"
        } else {
            "New Name"
        };
        dialog::panel(title, FORM_W, self.bar_height() + 24., window, cx)
            .child(
                column()
                    .mt_1()
                    .gap_1()
                    .child(row().child(name_label).child(name))
                    .child(row().child(scope_label).child(scope))
                    .child(row().items_start().child(comment_label).child(comment))
                    .child(row().child(refers_label).child(refers_to)),
            )
            .children(error_line(error))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::save_name_form),
                dialog::button("Cancel", cx, Self::leave_name_form),
            ]))
    }

    /// The Name Manager itself: New, Edit, Delete and Filter over the
    /// list of names, what the selected one refers to under it, and
    /// Close.
    fn render_name_list(
        &self,
        d: &NameDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let cell = |width: f32| div().w(px(width)).flex_none().overflow_hidden();
        let header = div()
            .flex()
            .flex_none()
            .px_1()
            .h(px(controls::LIST_ROW_H + 3.))
            .items_center()
            .border_b_1()
            .border_color(colors::stroke1())
            .child(cell(NAME_W).child("Name"))
            .child(cell(VALUE_W).child("Value"))
            .child(cell(REFERS_W).child("Refers To"))
            .child(cell(SCOPE_COL_W).child("Scope"))
            .child(div().child("Comment"));
        // The list is made first and the buttons after it, so that the
        // keys start in the list as Excel's do, though the buttons stand
        // over it.
        let list = widgets::list_box("Names", ROWS_H).track_scroll(&d.scroll);
        let count = d.names.len();
        let rows = widgets::rows_to_draw(&d.scroll, ROWS_H, count, d.selected);
        let rows: Vec<(usize, Stateful<Div>)> = rows
            .into_iter()
            .map(|i| {
                let n = &d.names[i];
                let formula = self.shown_definition(n);
                // As Excel's list tells a screen reader.
                let name = format!(
                    "{}, Value: {}, Refers To: {formula}, Scope: {}",
                    n.info.name, n.value, n.info.scope_label
                );
                let selected = d.selected == Some(i);
                let current = selected && !d.typing;
                let row = dialog::option(div(), i, name, selected, current, cx, {
                    move |this, window, cx| {
                        this.settle_refers_to(window, cx, move |this, _, cx| {
                            this.choose_name(i);
                            cx.notify();
                        });
                    }
                });
                let part = |width: f32, text: &str| {
                    cell(width).child(controls::row_text(text.replace('\n', " ")).pr_1())
                };
                let comment = n.info.comment.as_deref().unwrap_or_default();
                let row = controls::list_row(row, selected, false)
                    .cursor_pointer()
                    .child(part(NAME_W, &n.info.name))
                    .child(part(VALUE_W, &n.value))
                    .child(part(REFERS_W, &formula))
                    .child(part(SCOPE_COL_W, &n.info.scope_label))
                    .child(controls::row_text(comment.replace('\n', " ")))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            window.focus(&this.names.focus, cx);
                            let twice = event.click_count >= 2;
                            this.settle_refers_to(window, cx, move |this, _, cx| {
                                this.choose_name(i);
                                cx.notify();
                                if twice {
                                    this.start_name_form(true, cx);
                                }
                            });
                        }),
                    );
                (i, row)
            })
            .collect();
        let list = list.children(widgets::with_room(rows, count));
        let chosen = d.selected.and_then(|i| d.names.get(i));
        let new = dialog::button("&New\u{2026}", cx, |this, window, cx| {
            this.settle_refers_to(window, cx, |this, _, cx| this.start_name_form(false, cx));
        });
        // Without a name selected Excel greys Edit and Delete.
        let edit = match chosen {
            Some(_) => dialog::button("&Edit\u{2026}", cx, |this, window, cx| {
                this.settle_refers_to(window, cx, |this, _, cx| this.start_name_form(true, cx));
            }),
            None => dialog::disabled_button("&Edit\u{2026}"),
        };
        // A table goes with its cells, not from here.
        let delete = match chosen {
            Some(n) if !n.table => dialog::button("&Delete", cx, |this, window, cx| {
                this.delete_selected_name(window, cx);
            }),
            _ => dialog::disabled_button("&Delete"),
        };
        let bar = div()
            .mt_1()
            .flex()
            .items_center()
            .justify_between()
            .child(dialog::buttons([new, edit, delete]).mt_0())
            .child(Self::name_filter_menu(d.filter, cx));
        let changed = self.refers_to_changed();
        let shown = d.refers_to.text();
        let label = dialog::label("&Refers to:");
        let field = match chosen {
            Some(n) if !n.table => self.dialog_ref_field(
                TextTarget::Names,
                "Refers to",
                shown,
                d.typing,
                NAME_BOX,
                window,
                cx,
                |this, _, cx| this.edit_name_dialog(cx, |d| d.typing = true),
            ),
            _ => dialog_field::disabled_field("Refers to", shown.to_owned()),
        };
        let mark = |press: Press| changed.then_some(press);
        let cancel: Press = Rc::new(|this, _, cx| this.drop_refers_to(cx));
        let enter: Press = Rc::new(|this, _, cx| {
            this.take_refers_to(cx);
        });
        let refers_to = column().mt_1().child(label).child(
            row()
                .gap_0p5()
                .child(glyph_button("Cancel", Glyph::Close, cx, mark(cancel)))
                .child(glyph_button("Enter", Glyph::Check, cx, mark(enter)))
                .child(field.flex_1().min_w_0()),
        );
        dialog::panel(
            "Name Manager",
            DIALOG_W,
            self.bar_height() + 24.,
            window,
            cx,
        )
        .child(bar)
        .child(div().mt_1().child(header).child(list))
        .child(refers_to)
        .children(error_line(d.error.as_deref()))
        .child(dialog::buttons([dialog::default_button(
            "Close",
            cx,
            Self::leave_name_manager,
        )]))
    }

    /// The Filter of the Name Manager: of each pair of its items one or
    /// neither is on.
    fn name_filter_menu(filter: NameFilter, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = |part: Option<bool>, is: bool| part == Some(is);
        let items = [
            ("Clear Filter", false, false),
            (
                "Names Scoped to Worksheet",
                on(filter.worksheet, true),
                true,
            ),
            (
                "Names Scoped to Workbook",
                on(filter.worksheet, false),
                false,
            ),
            ("Names with Errors", on(filter.errors, true), true),
            ("Names without Errors", on(filter.errors, false), false),
            ("Defined Names", on(filter.tables, false), true),
            ("Table Names", on(filter.tables, true), false),
        ];
        let width = controls::BUTTON_W;
        widgets::menu_button("&Filter", &items, width, cx, |this, at, window, cx| {
            this.settle_refers_to(window, cx, move |this, _, cx| {
                this.edit_name_dialog(cx, |d| {
                    let turn = |part: &mut Option<bool>, to: bool| {
                        *part = (*part != Some(to)).then_some(to);
                    };
                    match at {
                        1 | 2 => turn(&mut d.filter.worksheet, at == 1),
                        3 | 4 => turn(&mut d.filter.errors, at == 3),
                        5 | 6 => turn(&mut d.filter.tables, at == 6),
                        _ => d.filter = NameFilter::default(),
                    }
                });
                this.list_names(0);
            });
        })
    }

    /// Close, and Enter in the list. In the box under it Enter takes what
    /// was typed first.
    fn leave_name_manager(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typing = self.names.dialog.as_ref().is_some_and(|d| d.typing);
        if typing && !self.dialog_keys.on_control() && self.refers_to_changed() {
            self.take_refers_to(cx);
            return;
        }
        self.settle_refers_to(window, cx, Self::close_name_manager);
    }

    pub(super) fn render_name_manager(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let d = self.names.dialog.as_ref()?;
        let panel = match &d.form {
            Some(form) => self.render_name_form(form, d.error.as_deref(), window, cx),
            None => self.render_name_list(d, window, cx),
        };
        let panel = self.text_keys(
            panel
                .key_context(DIALOG_CONTEXT)
                .track_focus(&self.names.focus)
                .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                    let in_form = this.names.dialog.as_ref().is_some_and(|d| d.form.is_some());
                    if in_form {
                        this.save_name_form(window, cx);
                    } else {
                        this.leave_name_manager(window, cx);
                    }
                }))
                .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                    let in_form = this.names.dialog.as_ref().is_some_and(|d| d.form.is_some());
                    if in_form {
                        this.leave_name_form(window, cx);
                    } else if this.refers_to_changed() {
                        // The first Escape is the box's.
                        this.drop_refers_to(cx);
                    } else {
                        this.close_name_manager(window, cx);
                    }
                })),
            TextTarget::Names,
            cx,
        );
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::modal_backdrop(cx))
                .child(panel),
        )
    }
}

/// Excel's Name Manager is 563 wide with its frame and its list 276
/// high, its header included.
const DIALOG_W: f32 = 563.;
const LIST_H: f32 = 276.;
/// Of the list, what its rows have.
const ROWS_H: f32 = LIST_H - controls::LIST_ROW_H - 3.;
const NAME_W: f32 = 110.;
const VALUE_W: f32 = 120.;
const REFERS_W: f32 = 160.;
const SCOPE_COL_W: f32 = 70.;
/// New Name and Edit Name: 314 wide, labels 59, the scope's combo box
/// 159 and the comment's box 80 high.
const FORM_W: f32 = 314.;
const FORM_LABEL_W: f32 = 52.;
const SCOPE_W: f32 = 159.;
const COMMENT_H: f32 = 80.;
/// The characters Excel takes in a comment.
const MOST_COMMENT: usize = 255;

#[cfg(test)]
mod tests {
    use gpui::accesskit::{Role, Toggled};
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::PRIMARY;
    use crate::workbook::a11y_shell::{Access, seen};
    use crate::workbook::key_bindings;

    fn of(role: Role, name: &str) -> Access {
        seen::last_frame()
            .into_iter()
            .find(|a| a.role == role && a.label == name)
            .unwrap_or_else(|| panic!("no {name}"))
    }

    fn keys(vcx: &mut VisualTestContext, keys: &str) {
        vcx.simulate_keystrokes(keys);
        vcx.run_until_parked();
    }

    #[gpui::test]
    fn the_manager_and_new_name_are_laid_out_as_excels(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.define_name("Rate", None, "=Sheet1!B2").unwrap();
            });
        });
        vcx.dispatch_action(NameManager);
        vcx.run_until_parked();
        // The first name is selected, and what it refers to can be typed
        // under the list; the two buttons there wait for a change.
        assert_eq!(
            of(Role::Button, "New\u{2026}").shortcut.as_deref(),
            Some("Alt+N")
        );
        assert_eq!(
            of(Role::Button, "Edit\u{2026}").shortcut.as_deref(),
            Some("Alt+E")
        );
        assert_eq!(
            of(Role::Button, "Delete").shortcut.as_deref(),
            Some("Alt+D")
        );
        assert_eq!(
            of(Role::Button, "Filter").shortcut.as_deref(),
            Some("Alt+F")
        );
        of(Role::ListBox, "Names");
        let refers = of(Role::TextInput, "Refers to");
        assert_eq!(refers.value.as_deref(), Some("=Sheet1!B2"));
        assert_eq!(refers.shortcut.as_deref(), Some("Alt+R"));
        for mark in ["Cancel", "Enter"] {
            assert!(of(Role::Button, mark).disabled);
        }
        // Alt+E opens Edit Name in the manager's place.
        keys(vcx, "alt-e");
        let frame = seen::last_frame();
        assert!(
            frame
                .iter()
                .any(|a| a.role == Role::Dialog && a.label == "Edit Name")
        );
        assert!(
            !frame
                .iter()
                .any(|a| a.role == Role::Dialog && a.label == "Name Manager")
        );
        let name = of(Role::TextInput, "Name");
        assert_eq!(name.value.as_deref(), Some("Rate"));
        assert_eq!(name.shortcut.as_deref(), Some("Alt+N"));
        let scope = of(Role::ComboBox, "Scope");
        assert_eq!(scope.value.as_deref(), Some("Workbook"));
        assert_eq!(scope.shortcut.as_deref(), Some("Alt+S"));
        let comment = of(Role::TextInput, "Comment");
        assert!(!comment.disabled);
        assert_eq!(comment.shortcut.as_deref(), Some("Alt+O"));
        assert_eq!(
            of(Role::TextInput, "Refers to").shortcut.as_deref(),
            Some("Alt+R")
        );
        // The scope steps to the sheet, and OK saves and comes back.
        keys(vcx, "alt-s down");
        assert_eq!(of(Role::ComboBox, "Scope").value.as_deref(), Some("Sheet1"));
        wb.update_in(vcx, |wb, window, cx| wb.save_name_form(window, cx));
        vcx.run_until_parked();
        assert!(
            seen::last_frame()
                .iter()
                .any(|a| a.role == Role::Dialog && a.label == "Name Manager")
        );
        let scoped = wb.read_with(vcx, |wb, _| wb.state.name_list()[0].scope.is_some());
        assert!(scoped);
    }
    #[gpui::test]
    fn escape_leaves_new_name_for_the_manager_and_then_closes_it(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(NameManager);
        vcx.run_until_parked();
        let shown = |name: &str| {
            seen::last_frame()
                .iter()
                .any(|a| a.role == Role::Dialog && a.label == name)
        };
        keys(vcx, "alt-n");
        assert!(shown("New Name"));
        keys(vcx, "escape");
        assert!(shown("Name Manager") && !shown("New Name"));
        keys(vcx, "escape");
        assert!(wb.read_with(vcx, |wb, _| wb.names.dialog.is_none()));
    }

    /// The Name Manager over the names `Bad`, `Rate` and `Sum` and a
    /// table.
    fn manager(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                let at = |cell: &str| cell.parse().unwrap();
                for (cell, input) in [("B2", "20"), ("D1", "Kind"), ("D2", "a")] {
                    s.set_cell(at(cell), input).unwrap();
                }
                s.define_name("Rate", None, "Sheet1!$B$2").unwrap();
                s.define_name("Bad", None, "1/0").unwrap();
                s.define_name("Sum", None, "SUM(Sheet1!$B$2:$B$3)").unwrap();
                let table = zcel_core::CellRange::new(at("D1"), at("D2"));
                s.insert_table(table, true).unwrap();
            });
        });
        vcx.dispatch_action(NameManager);
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn rows() -> Vec<String> {
        let options = seen::last_frame().into_iter();
        // The ribbon's galleries have options too.
        let options =
            options.filter(|a| a.role == Role::ListBoxOption && a.label.contains(", Refers To: "));
        options.map(|a| a.label.to_string()).collect()
    }

    fn definition(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, name: &str) -> String {
        wb.read_with(vcx, |wb, _| {
            let formula = wb.state.book.name_formula(name, None);
            formula.unwrap_or_default().to_owned()
        })
    }

    #[gpui::test]
    fn the_list_has_the_values_and_the_filter_leaves_some(cx: &mut TestAppContext) {
        let (wb, vcx) = manager(cx);
        assert_eq!(
            rows(),
            [
                "Bad, Value: #DIV/0!, Refers To: =1/0, Scope: Workbook",
                "Rate, Value: 20, Refers To: =Sheet1!$B$2, Scope: Workbook",
                "Sum, Value: {...}, Refers To: =SUM(Sheet1!$B$2:$B$3), Scope: Workbook",
                "Table1, Value: {\"a\"}, Refers To: =Sheet1!$D$2, Scope: Workbook",
            ]
        );
        // The menu opens with its key, and Down goes to its items.
        keys(vcx, "alt-f");
        let menu: Vec<_> = seen::last_frame()
            .into_iter()
            .filter(|a| a.role == Role::MenuItemCheckBox)
            .map(|a| (a.label.to_string(), a.toggled == Some(Toggled::True)))
            .collect();
        let names: Vec<&str> = menu.iter().map(|(name, _)| &**name).collect();
        assert_eq!(
            names,
            [
                "Clear Filter",
                "Names Scoped to Worksheet",
                "Names Scoped to Workbook",
                "Names with Errors",
                "Names without Errors",
                "Defined Names",
                "Table Names",
            ]
        );
        assert!(menu.iter().all(|(_, on)| !on));
        keys(vcx, "down down down down enter");
        let left = rows();
        assert_eq!(left.len(), 3);
        assert!(left[0].starts_with("Rate"));
        assert_eq!(
            of(Role::TextInput, "Refers to").value.as_deref(),
            Some("=Sheet1!$B$2")
        );
        // The tables beside it: both have to fit. The item is ticked.
        keys(vcx, "enter");
        assert_eq!(
            of(Role::MenuItemCheckBox, "Names without Errors").toggled,
            Some(Toggled::True)
        );
        keys(vcx, "down down down down down down enter");
        assert_eq!(rows().len(), 1);
        assert!(rows()[0].starts_with("Table1"));
        // A table is renamed there, not deleted or pointed elsewhere.
        assert!(of(Role::Button, "Delete").disabled);
        assert!(of(Role::TextInput, "Refers to").disabled);
        keys(vcx, "alt-e");
        assert!(of(Role::TextInput, "Refers to").disabled);
        keys(vcx, &format!("{PRIMARY}-a K i n d s enter"));
        assert!(rows()[0].starts_with("Kinds,"));
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.book.tables()[0].name, "Kinds");
        });
        keys(vcx, "alt-f enter");
        assert_eq!(rows().len(), 4);
    }

    #[gpui::test]
    fn what_a_name_refers_to_is_changed_under_the_list(cx: &mut TestAppContext) {
        let (wb, vcx) = manager(cx);
        keys(vcx, "down");
        assert_eq!(
            of(Role::TextInput, "Refers to").value.as_deref(),
            Some("=Sheet1!$B$2")
        );
        // Typed, and taken by Enter; the dialog stays.
        keys(vcx, &format!("alt-r {PRIMARY}-a = 5 enter"));
        assert_eq!(definition(&wb, vcx, "Rate"), "5");
        assert!(rows()[1].starts_with("Rate, Value: 5,"));
        // Escape first gives the box back what it had.
        keys(vcx, &format!("alt-r {PRIMARY}-a 7 escape"));
        assert_eq!(
            of(Role::TextInput, "Refers to").value.as_deref(),
            Some("=5")
        );
        assert_eq!(definition(&wb, vcx, "Rate"), "5");
        // Going on asks.
        keys(vcx, &format!("alt-r {PRIMARY}-a 7 alt-n"));
        assert!(vcx.has_pending_prompt());
        vcx.simulate_prompt_answer("No");
        vcx.run_until_parked();
        assert_eq!(of(Role::TextInput, "Name").value.as_deref(), Some(""));
        // The buttons beside the box come after it.
        keys(vcx, &format!("escape alt-r {PRIMARY}-a 8 tab tab enter"));
        assert_eq!(definition(&wb, vcx, "Rate"), "8");
        // Cells are picked for it as for any box.
        keys(vcx, &format!("alt-r {PRIMARY}-a"));
        crate::workbook::range_pick::pick(&wb, vcx, "B2:B3");
        keys(vcx, "enter");
        assert_eq!(definition(&wb, vcx, "Rate"), "Sheet1!$B$2:$B$3");
        // Close asks as well, and closes with the answer.
        keys(vcx, &format!("alt-r {PRIMARY}-a 9 tab tab tab enter"));
        assert!(vcx.has_pending_prompt());
        vcx.simulate_prompt_answer("Yes");
        vcx.run_until_parked();
        assert_eq!(definition(&wb, vcx, "Rate"), "9");
        assert!(wb.read_with(vcx, |wb, _| wb.names.dialog.is_none()));
    }

    #[gpui::test]
    fn new_name_does_not_go_over_a_name_that_is_there(cx: &mut TestAppContext) {
        let (wb, vcx) = manager(cx);
        keys(vcx, "alt-n r a t e enter");
        let said = wb.read_with(vcx, |wb, _| {
            wb.names.dialog.as_ref().and_then(|d| d.error.clone())
        });
        assert_eq!(
            said.as_deref(),
            Some("The name you entered already exists. Enter a unique name.")
        );
        assert_eq!(definition(&wb, vcx, "Rate"), "Sheet1!$B$2");
        // The sheet can have one of that name.
        keys(vcx, "alt-s down enter");
        assert_eq!(rows().len(), 5);
        assert_eq!(definition(&wb, vcx, "Rate"), "Sheet1!$B$2");
    }

    /// Excel 16's Edit Name: the formulas follow, and one step takes the
    /// name, its comment and the formulas back.
    #[gpui::test]
    fn edit_name_renames_with_the_comment_in_one_step(cx: &mut TestAppContext) {
        let (wb, vcx) = manager(cx);
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.set_cell("F1".parse().unwrap(), "=Rate*2").unwrap()
            });
        });
        let formula = |vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let at = "F1".parse().unwrap();
                let input = wb.state.book.input(wb.state.sheet(), at);
                input.unwrap_or_default().into_owned()
            })
        };
        let comment = |vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let names = wb.state.name_list();
                names.iter().find_map(|n| n.comment.clone())
            })
        };
        // Bad, Rate: the second row.
        wb.update(vcx, |wb, _| wb.choose_name(1));
        keys(vcx, &format!("alt-e {PRIMARY}-a t a x alt-o v a t enter"));
        assert!(rows()[3].starts_with("tax,"), "{:?}", rows());
        assert_eq!(formula(vcx), "=tax*2");
        assert_eq!(comment(vcx).as_deref(), Some("vat"));
        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.undo()));
        assert_eq!(formula(vcx), "=Rate*2");
        assert_eq!(comment(vcx), None);
        assert_eq!(definition(&wb, vcx, "tax"), "");
        // New Name takes one too, cut where Excel's box ends.
        keys(vcx, "alt-n n e w alt-o");
        wb.update(vcx, |wb, _| {
            let form = wb.names.dialog.as_mut().unwrap().form.as_mut().unwrap();
            form.comment = TextBuffer::new("x".repeat(300));
        });
        keys(vcx, "enter");
        assert_eq!(comment(vcx).map(|c| c.len()), Some(255));
    }

    #[gpui::test]
    fn delete_asks_first(cx: &mut TestAppContext) {
        let (wb, vcx) = manager(cx);
        wb.update(vcx, |wb, _| wb.choose_name(1));
        for (answer, left) in [("Cancel", "Sheet1!$B$2"), ("OK", "")] {
            keys(vcx, "alt-d");
            assert!(vcx.has_pending_prompt());
            vcx.simulate_prompt_answer(answer);
            vcx.run_until_parked();
            assert_eq!(definition(&wb, vcx, "Rate"), left);
        }
        assert_eq!(rows().len(), 3);
    }

    /// Excel, with B3 active, made `Sheet1!C4` of `=C4` and
    /// `Sheet1!A$1+SUM(Sheet1!B:B)` of `=A$1+SUM(B:B)`, and showed them
    /// one further for D8.
    #[gpui::test]
    fn relative_references_are_counted_from_the_active_cell(cx: &mut TestAppContext) {
        let (wb, vcx) = manager(cx);
        keys(vcx, "escape");
        let select = |vcx: &mut VisualTestContext, cell: &str| {
            let at = cell.parse().unwrap();
            wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.select(at, false)));
            vcx.dispatch_action(NameManager);
            vcx.run_until_parked();
        };
        select(vcx, "B3");
        keys(vcx, &format!("down alt-r {PRIMARY}-a"));
        vcx.simulate_input("=C4");
        keys(vcx, "enter");
        // From A1, as a file has it.
        assert_eq!(definition(&wb, vcx, "Rate"), "Sheet1!B2");
        let refers = || of(Role::TextInput, "Refers to").value.unwrap().to_string();
        assert_eq!(refers(), "=Sheet1!C4");
        keys(vcx, "escape");
        select(vcx, "D8");
        keys(vcx, "down");
        assert_eq!(refers(), "=Sheet1!E9");
        assert!(rows()[1].contains("Refers To: =Sheet1!E9,"), "{:?}", rows());
        // The form shows and takes it the same way, round the edges too.
        keys(vcx, &format!("alt-e tab tab tab {PRIMARY}-a"));
        assert_eq!(refers(), "=Sheet1!E9");
        vcx.simulate_input("=C$1+SUM(D:D)");
        keys(vcx, "enter");
        assert_eq!(definition(&wb, vcx, "Rate"), "Sheet1!XFD$1+SUM(Sheet1!A:A)");
        assert_eq!(refers(), "=Sheet1!C$1+SUM(Sheet1!D:D)");
    }

    /// Of thousands of names those in sight are drawn, and the arrows and
    /// what is done to a name keep the one selected among them.
    #[gpui::test]
    fn thousands_of_names_are_listed_in_time(cx: &mut TestAppContext) {
        let (wb, vcx) = manager(cx);
        keys(vcx, "escape");
        wb.update(vcx, |wb, _| {
            for i in 0..3000 {
                let definition = format!("Sheet1!$C${}", i + 1);
                let name = format!("Name_{i:04}");
                wb.state.book.define_name(&name, None, &definition).unwrap();
            }
        });
        vcx.dispatch_action(NameManager);
        vcx.run_until_parked();
        let began = std::time::Instant::now();
        for _ in 0..30 {
            keys(vcx, "down");
        }
        println!("thirty steps in {:?}", began.elapsed());
        let selected = || {
            let mut all = seen::last_frame().into_iter();
            let row = all.find(|a| {
                a.role == Role::ListBoxOption
                    && a.selected == Some(true)
                    && a.label.contains(", Refers To: ")
            });
            row.map(|a| a.label.to_string()).unwrap_or_default()
        };
        assert!(selected().starts_with("Name_0029,"), "{}", selected());
        assert!(rows().len() < 60, "{} rows", rows().len());
        // One further down is gone to when it is made.
        keys(vcx, "alt-n");
        vcx.simulate_input("Name_2000b");
        keys(vcx, "enter");
        assert!(selected().starts_with("Name_2000b,"), "{}", selected());
        keys(vcx, "alt-d");
        vcx.simulate_prompt_answer("OK");
        vcx.run_until_parked();
        assert!(selected().starts_with("Name_2001,"), "{}", selected());
        // Back to the list from Delete, and up.
        keys(vcx, "shift-tab shift-tab shift-tab up up");
        assert!(selected().starts_with("Name_1999,"), "{}", selected());
    }
}
