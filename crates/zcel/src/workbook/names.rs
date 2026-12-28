//! Defined names in the window: the Name Manager dialog (list, new, edit,
//! delete, scope) and the dropdown of names on the name box.

use std::rc::Rc;

use gpui::accesskit::{HasPopup, Role};
use gpui::{
    Context, Div, FocusHandle, KeyBinding, MenuItem, MouseButton, MouseDownEvent, SharedString,
    Stateful, Window, actions, div, prelude::*, px,
};
use zcel_core::{CellRef, SheetId, TextBuffer};

use super::a11y_shell::{Access, Press, on_expand};
use super::apply_names::ApplyNames;
use super::controls::Glyph;
use super::create_names::CreateFromSelection;
use super::dialog_field::{self, column, error_line, glyph_button, row};
use super::text_input::TextTarget;
use super::{CONTEXT, Cancel, Confirm, Workbook, colors, controls, dialog, formula_bar, widgets};
use crate::state::{BoxStyle, NameInfo};
use crate::workbook::tokens::{self, TokenStyle};

actions!(zcel, [NameManager, DefineName]);

const DIALOG_CONTEXT: &str = "NameManager";
const ROW_H: f32 = 24.;
/// Relative references in a name are kept as for a formula in A1.
const NAME_CELL: CellRef = CellRef::new(0, 0);
const DROPDOWN_W: f32 = 240.;
/// The chevron of the name box (10 pixels, 6 from the box's edge).
const NAME_CHEVRON: f32 = 10.;
const NAME_CHEVRON_PAD: f32 = 6.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    Name,
    RefersTo,
}

/// The form for a new name or one being edited.
pub(super) struct NameForm {
    /// The name being edited, or `None` for a new one.
    editing: Option<(String, Option<SheetId>)>,
    name: TextBuffer,
    refers_to: TextBuffer,
    scope: Option<SheetId>,
    /// The name's comment, which is shown and kept.
    comment: String,
    field: Field,
}

pub(super) struct NameDialog {
    names: Vec<NameInfo>,
    selected: Option<usize>,
    form: Option<NameForm>,
    error: Option<String>,
    /// New Name opened by itself (Define Name), not from the manager:
    /// OK and Cancel close it.
    alone: bool,
}

pub(super) struct NamesUi {
    pub(super) dialog: Option<NameDialog>,
    pub(super) focus: FocusHandle,
    /// The name box's dropdown of names is open.
    pub(super) dropdown: bool,
}

impl NamesUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
            dropdown: false,
        }
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        let form = self.dialog.as_mut()?.form.as_mut()?;
        Some(match form.field {
            Field::Name => &mut form.name,
            Field::RefersTo => &mut form.refers_to,
        })
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        let form = self.dialog.as_ref()?.form.as_ref()?;
        Some(match form.field {
            Field::Name => &form.name,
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
            names: self.state.name_list(),
            selected: None,
            form: None,
            error: None,
            alone: false,
        });
        window.focus(&self.names.focus, cx);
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
        let definition = format!("={}", self.state.selection_definition());
        let definition = self.state.shown_input(&definition, NAME_CELL).into_owned();
        let dialog = self.names.dialog.as_ref();
        let shown = dialog
            .and_then(|d| d.names.get(d.selected?))
            .map(|n| {
                self.state
                    .shown_input(&format!("={}", n.formula), NAME_CELL)
                    .into_owned()
            })
            .unwrap_or_default();
        self.edit_name_dialog(cx, |d| {
            d.error = None;
            let existing = edit
                .then(|| d.selected.and_then(|i| d.names.get(i)))
                .flatten();
            d.form = Some(match existing {
                Some(n) => NameForm {
                    editing: Some((n.name.clone(), n.scope)),
                    name: TextBuffer::new(n.name.clone()),
                    refers_to: TextBuffer::new(shown),
                    scope: n.scope,
                    comment: n.comment.clone().unwrap_or_default(),
                    field: Field::Name,
                },
                None => NameForm {
                    editing: None,
                    name: TextBuffer::default(),
                    refers_to: TextBuffer::new(definition),
                    scope: None,
                    comment: String::new(),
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
        // Typed in the formula language, kept in the invariant form.
        let typed = form.refers_to.text().trim();
        let typed = typed.strip_prefix('=').unwrap_or(typed);
        let refers_to = self.state.typed_input(&format!("={typed}"), NAME_CELL);
        let refers_to = refers_to.strip_prefix('=').unwrap_or_default().to_owned();
        let (scope, editing) = (form.scope, form.editing.clone());
        if refers_to.trim_start_matches('=').is_empty() {
            self.edit_name_dialog(cx, |d| {
                d.error = Some("Type what the name refers to".to_owned());
            });
            return;
        }
        let mut result = Ok(());
        self.apply(cx, |s| {
            result = match &editing {
                Some((old, old_scope)) => s.edit_name((old, *old_scope), &name, scope, &refers_to),
                None => s.define_name(&name, scope, &refers_to),
            };
        });
        let alone = self.names.dialog.as_ref().is_some_and(|d| d.alone);
        if alone && result.is_ok() {
            self.close_name_manager(window, cx);
            return;
        }
        let names = self.state.name_list();
        self.edit_name_dialog(cx, |d| match result {
            Ok(()) => {
                d.form = None;
                d.error = None;
                d.selected = names
                    .iter()
                    .position(|n| n.name.eq_ignore_ascii_case(&name) && n.scope == scope);
                d.names = names;
            }
            Err(e) => d.error = Some(e),
        });
    }

    fn delete_selected_name(&mut self, cx: &mut Context<Self>) {
        let Some(n) = self
            .names
            .dialog
            .as_ref()
            .and_then(|d| d.selected.and_then(|i| d.names.get(i)))
            .cloned()
        else {
            return;
        };
        self.apply(cx, |s| {
            s.delete_name(&n.name, n.scope);
        });
        let names = self.state.name_list();
        self.edit_name_dialog(cx, |d| {
            d.names = names;
            d.selected = None;
            d.form = None;
            d.error = None;
        });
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
            Field::RefersTo => ("Refers to", &form.refers_to),
        };
        self.dialog_ref_field(
            TextTarget::Names,
            name,
            buffer.text(),
            form.field == field,
            (field == Field::RefersTo).then_some(BoxStyle {
                from: Some(NAME_CELL),
                ..BoxStyle::FORMULA.named()
            }),
            window,
            cx,
            move |this, _, cx| {
                this.edit_name_dialog(cx, |d| {
                    if let Some(f) = &mut d.form {
                        f.field = field;
                    }
                });
            },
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
        let scope = widgets::combo("Scope", &labels, at, &[], SCOPE_W, cx, {
            move |this, at, _, cx| {
                let scope = scopes[at].1;
                this.edit_name_dialog(cx, |d| {
                    if let Some(f) = &mut d.form {
                        f.scope = scope;
                    }
                });
            }
        });
        // zcel keeps a name's comment and does not edit it.
        let comment_label = lead(widgets::disabled_label("C&omment:"));
        let comment = dialog_field::disabled_field("Comment", form.comment.clone())
            .flex_1()
            .h(px(COMMENT_H))
            .items_start();
        let refers_label = lead(dialog::label("&Refers to:"));
        let refers_to = self.nm_field(Field::RefersTo, form, window, cx).flex_1();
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
            .child(cell(REFERS_W).child("Refers To"))
            .child(cell(SCOPE_COL_W).child("Scope"))
            .child(div().child("Comment"));
        // The list is made first and the buttons after it, so that the
        // keys start in the list as Excel's do, though the buttons stand
        // over it.
        let list = widgets::list_box("Names", LIST_H).overflow_hidden();
        let rows: Vec<Stateful<Div>> = d
            .names
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let formula = format!("={}", n.formula);
                let formula = self.state.shown_input(&formula, NAME_CELL);
                let name = format!("{}, {formula}, {}", n.name, n.scope_label);
                let selected = d.selected == Some(i);
                let row = dialog::option(div(), i, name, selected, selected, cx, {
                    move |this, _, cx| {
                        this.edit_name_dialog(cx, |d| {
                            d.selected = Some(i);
                            d.error = None;
                        });
                    }
                });
                controls::list_row(row, selected, false)
                    .cursor_pointer()
                    .child(cell(NAME_W).child(SharedString::from(n.name.clone())))
                    .child(cell(REFERS_W).child(SharedString::from(formula)))
                    .child(cell(SCOPE_COL_W).child(SharedString::from(n.scope_label.clone())))
                    .child(
                        div()
                            .overflow_hidden()
                            .child(SharedString::from(n.comment.clone().unwrap_or_default())),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            window.focus(&this.names.focus, cx);
                            this.edit_name_dialog(cx, |d| {
                                d.selected = Some(i);
                                d.error = None;
                            });
                            if event.click_count >= 2 {
                                this.start_name_form(true, cx);
                            }
                        }),
                    )
            })
            .collect();
        let list = list.child(header).children(rows);
        let chosen = d.selected.and_then(|i| d.names.get(i));
        let new = dialog::button("&New\u{2026}", cx, |this, _, cx| {
            this.start_name_form(false, cx)
        });
        // Without a name selected Excel greys Edit and Delete.
        let (edit, delete) = if chosen.is_some() {
            (
                dialog::button("&Edit\u{2026}", cx, |this, _, cx| {
                    this.start_name_form(true, cx)
                }),
                dialog::button("&Delete", cx, |this, _, cx| this.delete_selected_name(cx)),
            )
        } else {
            (
                dialog::disabled_button("&Edit\u{2026}"),
                dialog::disabled_button("&Delete"),
            )
        };
        // zcel lists every name: Excel's Filter menu it has not.
        let bar = div()
            .mt_1()
            .flex()
            .items_center()
            .justify_between()
            .child(dialog::buttons([new, edit, delete]).mt_0())
            .child(dialog::disabled_button("&Filter").min_w(px(controls::BUTTON_W)));
        // What the selected name refers to. Excel's box can be typed in,
        // with a button each to take and to drop the change; zcel changes
        // a name in Edit Name.
        let refers = chosen.map(|n| {
            let formula = format!("={}", n.formula);
            self.state.shown_input(&formula, NAME_CELL).into_owned()
        });
        let refers_to = column()
            .mt_1()
            .child(widgets::disabled_label("&Refers to:"))
            .child(
                row()
                    .gap_0p5()
                    .child(glyph_button("Cancel", Glyph::Close, cx, None))
                    .child(glyph_button("Enter", Glyph::Check, cx, None))
                    .child(
                        dialog_field::disabled_field("Refers to", refers.unwrap_or_default())
                            .flex_1(),
                    ),
            );
        dialog::panel(
            "Name Manager",
            DIALOG_W,
            self.bar_height() + 24.,
            window,
            cx,
        )
        .child(bar)
        .child(div().mt_1().child(list))
        .child(refers_to)
        .children(error_line(d.error.as_deref()))
        .child(dialog::buttons([dialog::default_button(
            "Close",
            cx,
            Self::close_name_manager,
        )]))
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
                        this.close_name_manager(window, cx);
                    }
                }))
                .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                    let in_form = this.names.dialog.as_ref().is_some_and(|d| d.form.is_some());
                    if in_form {
                        this.leave_name_form(window, cx);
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
/// high; the columns of the list are the widths Excel opens with, less
/// Value, which zcel does not list.
const DIALOG_W: f32 = 563.;
const LIST_H: f32 = 276.;
const NAME_W: f32 = 130.;
const REFERS_W: f32 = 200.;
const SCOPE_COL_W: f32 = 80.;
/// New Name and Edit Name: 314 wide, labels 59, the scope's combo box
/// 159 and the comment's box 80 high.
const FORM_W: f32 = 314.;
const FORM_LABEL_W: f32 = 52.;
const SCOPE_W: f32 = 159.;
const COMMENT_H: f32 = 80.;

#[cfg(test)]
mod tests {
    use gpui::accesskit::Role;
    use gpui::{TestAppContext, VisualTestContext};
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
        // Nothing is selected: Edit and Delete wait, as does what zcel
        // has not (Filter, and typing in Refers to).
        assert_eq!(
            of(Role::Button, "New\u{2026}").shortcut.as_deref(),
            Some("Alt+N")
        );
        assert!(of(Role::Button, "Edit\u{2026}").disabled);
        assert!(of(Role::Button, "Delete").disabled);
        assert!(of(Role::Button, "Filter").disabled);
        assert!(of(Role::TextInput, "Refers to").disabled);
        of(Role::ListBox, "Names");
        // The row selected, its definition shows under the list and the
        // two buttons wake.
        keys(vcx, "tab");
        let refers = of(Role::TextInput, "Refers to");
        assert_eq!(refers.value.as_deref(), Some("=Sheet1!B2"));
        assert_eq!(
            of(Role::Button, "Edit\u{2026}").shortcut.as_deref(),
            Some("Alt+E")
        );
        assert_eq!(
            of(Role::Button, "Delete").shortcut.as_deref(),
            Some("Alt+D")
        );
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
        assert!(of(Role::TextInput, "Comment").disabled);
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
}
