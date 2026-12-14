//! Defined names in the window: the Name Manager dialog (list, new, edit,
//! delete, scope) and the dropdown of names on the name box.

use std::rc::Rc;

use gpui::accesskit::{HasPopup, Role};
use gpui::{
    Context, Div, FocusHandle, KeyBinding, MenuItem, MouseButton, MouseDownEvent, SharedString,
    Stateful, Window, actions, div, prelude::*, px,
};
use zcel_core::{SheetId, TextBuffer};

use super::a11y_shell::{Access, Press, on_expand};
use super::text_input::{Surface, TextTarget};
use super::{CONTEXT, Cancel, Confirm, LINE_H, Workbook, colors, dialog, formula_bar};
use crate::state::NameInfo;
use crate::workbook::tokens::{self, TokenStyle};

actions!(zcel, [NameManager]);

const DIALOG_W: f32 = 600.;
const DIALOG_CONTEXT: &str = "NameManager";
const ROW_H: f32 = 24.;
const LIST_H: f32 = 220.;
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
    field: Field,
}

pub(super) struct NameDialog {
    names: Vec<NameInfo>,
    selected: Option<usize>,
    form: Option<NameForm>,
    error: Option<String>,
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
    vec![KeyBinding::new("ctrl-f3", NameManager, Some(CONTEXT))]
}

pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::separator(),
        MenuItem::action("Name Manager…", NameManager),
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
        });
        window.focus(&self.names.focus, cx);
        cx.notify();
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
        let locale = self.state.formula_locale();
        let definition = locale
            .localize(&self.state.selection_definition())
            .into_owned();
        self.edit_name_dialog(cx, |d| {
            d.error = None;
            let existing = edit
                .then(|| d.selected.and_then(|i| d.names.get(i)))
                .flatten();
            d.form = Some(match existing {
                Some(n) => NameForm {
                    editing: Some((n.name.clone(), n.scope)),
                    name: TextBuffer::new(n.name.clone()),
                    refers_to: TextBuffer::new(format!("={}", locale.localize(&n.formula))),
                    scope: n.scope,
                    field: Field::Name,
                },
                None => NameForm {
                    editing: None,
                    name: TextBuffer::default(),
                    refers_to: TextBuffer::new(format!("={definition}")),
                    scope: None,
                    field: Field::Name,
                },
            });
        });
    }

    /// Saves the form: defines or edits the name, then refreshes the list.
    fn save_name_form(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.names.dialog.as_ref().and_then(|d| d.form.as_ref()) else {
            return;
        };
        let name = form.name.text().trim().to_owned();
        // Typed in the formula language, kept in the invariant form.
        let typed = form.refers_to.text().trim();
        let refers_to = self
            .state
            .formula_locale()
            .delocalize(typed.strip_prefix('=').unwrap_or(typed))
            .into_owned();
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

    fn nm_field(
        &self,
        field: Field,
        form: &NameForm,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = form.field == field && self.names.focus.is_focused(window);
        let buffer = match field {
            Field::Name => &form.name,
            Field::RefersTo => &form.refers_to,
        };
        let content = if active {
            self.text_view(Surface::Field(TextTarget::Names), LINE_H, window, cx)
        } else {
            div()
                .whitespace_nowrap()
                .child(SharedString::from(buffer.text().to_owned()))
        };
        let el = div()
            .flex_1()
            .h(px(ROW_H - 4.))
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
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.names.focus, cx);
                    let same = this
                        .names
                        .dialog
                        .as_ref()
                        .and_then(|d| d.form.as_ref())
                        .is_some_and(|f| f.field == field);
                    if same {
                        this.text_mouse_down(Surface::Field(TextTarget::Names), event, window, cx);
                    } else {
                        this.edit_name_dialog(cx, |d| {
                            if let Some(f) = &mut d.form {
                                f.field = field;
                            }
                        });
                    }
                }),
            );
        dialog::field(
            el,
            match field {
                Field::Name => "Name",
                Field::RefersTo => "Refers to",
            },
            buffer.text(),
            false,
            active,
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

    pub(super) fn render_name_manager(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let d = self.names.dialog.as_ref()?;
        let locale = self.state.formula_locale();
        let header = div()
            .flex()
            .px_2()
            .h(px(ROW_H))
            .items_center()
            .text_color(colors::fg3())
            .border_b_1()
            .border_color(colors::stroke1())
            .child(div().w(px(160.)).child("Name"))
            .child(div().flex_1().child("Refers to"))
            .child(div().w(px(100.)).child("Scope"));
        let rows: Vec<Stateful<Div>> = d
            .names
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let formula = format!("={}", locale.localize(&n.formula));
                let name = format!("{}, {formula}, {}", n.name, n.scope_label);
                let selected = d.selected == Some(i);
                let current = selected && d.form.is_none();
                dialog::option(div(), i, name, selected, current, cx, move |this, _, cx| {
                    this.edit_name_dialog(cx, |d| {
                        d.selected = Some(i);
                        d.error = None;
                    });
                })
                .flex()
                .px_2()
                .h(px(ROW_H))
                .items_center()
                .cursor_pointer()
                .when(d.selected == Some(i), |el| el.bg(colors::bg1_selected()))
                .hover(|el| el.bg(colors::bg1_hover()))
                .child(
                    div()
                        .w(px(160.))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(SharedString::from(n.name.clone())),
                )
                .child(
                    div()
                        .flex_1()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_color(colors::fg3())
                        .child(SharedString::from(formula)),
                )
                .child(
                    div()
                        .w(px(100.))
                        .child(SharedString::from(n.scope_label.clone())),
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
        let list = dialog::list("Names")
            .h(px(LIST_H))
            .flex()
            .flex_col()
            .overflow_hidden()
            .border_1()
            .border_color(colors::stroke1())
            .child(header)
            .children(rows)
            .when(d.names.is_empty(), |el| {
                el.child(
                    div()
                        .p_2()
                        .text_color(colors::fg3())
                        .child("No names yet. New defines one for the selection."),
                )
            });
        let has_selection = d.selected.is_some();
        let mut buttons =
            div()
                .mt_2()
                .flex()
                .gap_2()
                .child(dialog::button("New…", cx, |this, _, cx| {
                    this.start_name_form(false, cx)
                }));
        if has_selection {
            buttons = buttons
                .child(dialog::button("Edit…", cx, |this, _, cx| {
                    this.start_name_form(true, cx)
                }))
                .child(dialog::button("Delete", cx, |this, _, cx| {
                    this.delete_selected_name(cx)
                }));
        }
        // Close is the default button, as in Excel, until a name's form
        // opens with its own.
        let close = if d.form.is_none() {
            dialog::default_button("Close", cx, Self::close_name_manager)
        } else {
            dialog::button("Close", cx, Self::close_name_manager)
        };
        buttons = buttons.child(div().flex_1()).child(close);

        let form = d.form.as_ref().map(|form| {
            // Made in the order they are drawn, which is the order Tab
            // takes them in.
            let name = self.nm_field(Field::Name, form, window, cx);
            let refers_to = self.nm_field(Field::RefersTo, form, window, cx);
            let scopes: Vec<Stateful<Div>> = std::iter::once(("Workbook".to_owned(), None))
                .chain(
                    self.state
                        .book
                        .sheet_ids()
                        .into_iter()
                        .map(|s| (self.state.book.sheet_name(s).to_owned(), Some(s))),
                )
                .map(|(label, scope)| {
                    dialog::choice(label, scope == form.scope, cx, move |this, _, cx| {
                        this.edit_name_dialog(cx, |d| {
                            if let Some(f) = &mut d.form {
                                f.scope = scope;
                            }
                        });
                    })
                })
                .collect();
            div()
                .mt_3()
                .pt_2()
                .border_t_1()
                .border_color(colors::stroke1())
                .flex()
                .flex_col()
                .gap_2()
                .child(dialog::section(if form.editing.is_some() {
                    "Edit name"
                } else {
                    "New name"
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().w(px(80.)).text_color(colors::fg3()).child("Name"))
                        .child(name),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .w(px(80.))
                                .text_color(colors::fg3())
                                .child("Refers to"),
                        )
                        .child(refers_to),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().w(px(80.)).text_color(colors::fg3()).child("Scope"))
                        .child(dialog::group("Scope", scopes).flex_wrap()),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(dialog::button("Cancel", cx, |this, _, cx| {
                            this.edit_name_dialog(cx, |d| {
                                d.form = None;
                                d.error = None;
                            });
                        }))
                        .child(dialog::default_button("Save", cx, |this, _, cx| {
                            this.save_name_form(cx)
                        })),
                )
        });

        let panel = self.text_keys(
            dialog::panel(
                "Name Manager",
                DIALOG_W,
                self.bar_height() + 24.,
                window,
                cx,
            )
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.names.focus)
            .child(div().mt_2().child(list))
            .child(buttons)
            .children(form)
            .children(d.error.clone().map(|e| {
                div()
                    .mt_1()
                    .text_color(colors::danger_fg())
                    .child(SharedString::from(e))
            }))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                let in_form = this.names.dialog.as_ref().is_some_and(|d| d.form.is_some());
                if in_form {
                    this.save_name_form(cx);
                } else {
                    this.close_name_manager(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                let in_form = this.names.dialog.as_ref().is_some_and(|d| d.form.is_some());
                if in_form {
                    this.edit_name_dialog(cx, |d| d.form = None);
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
                .child(dialog::backdrop(cx, Self::close_name_manager))
                .child(panel),
        )
    }
}
