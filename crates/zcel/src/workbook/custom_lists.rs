//! The Custom Lists dialog: Excel's built-in lists of days and months,
//! which stay as they are, and the user's own, kept in zcel's settings
//! (`settings.rs`). Fills step through them and sorts can follow them.
//!
//! Excel's dialog (Options > Advanced > Edit Custom Lists) has the lists
//! at the left, the entries of the one chosen at the right, Add and
//! Delete, and Import from a range of cells. zcel's entries are typed on
//! one line with commas between them, and what is changed is kept on OK.

use gpui::{Context, Div, SharedString, Stateful, Window, actions, div, prelude::*, px};
use zcel_core::TextBuffer;

use super::dialog_field::{column, error_line, row};
use super::forms::Form;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, controls, dialog, settings, widgets};

actions!(zcel, [EditCustomLists]);

const DIALOG_W: f32 = 430.;
const LIST_W: f32 = 170.;
const LIST_H: f32 = 150.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Entries,
    Cells,
}

pub(super) struct CustomListsDialog {
    /// The lists that came with zcel.
    built_in: Vec<Vec<String>>,
    /// The user's, as edited so far.
    lists: Vec<Vec<String>>,
    /// The row chosen: 0 is NEW LIST, then the built-in lists, then the
    /// user's.
    picked: usize,
    entries: TextBuffer,
    cells: TextBuffer,
    field: Option<Field>,
    error: Option<String>,
}

impl CustomListsDialog {
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        match self.field? {
            Field::Entries => Some(&mut self.entries),
            Field::Cells => Some(&mut self.cells),
        }
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        match self.field? {
            Field::Entries => Some(&self.entries),
            Field::Cells => Some(&self.cells),
        }
    }

    /// The user's list the chosen row stands for.
    fn own(&self) -> Option<usize> {
        self.picked
            .checked_sub(1 + self.built_in.len())
            .filter(|i| *i < self.lists.len())
    }

    fn pick(&mut self, at: usize) {
        self.picked = at;
        let shown = match at.checked_sub(1) {
            None => String::new(),
            Some(i) => self
                .built_in
                .iter()
                .chain(&self.lists)
                .nth(i)
                .map(|l| l.join(", "))
                .unwrap_or_default(),
        };
        self.entries = TextBuffer::new(shown);
        self.error = None;
    }

    /// Add: the entries typed become a new list, or replace the user's
    /// list that is chosen.
    fn add(&mut self) {
        let entries: Vec<String> =
            settings::parse_custom_lists(&self.entries.text().replace(';', "\\;"))
                .into_iter()
                .next()
                .unwrap_or_default();
        if entries.len() < 2 {
            self.error =
                Some("A list needs at least two entries, with commas between them.".to_owned());
            return;
        }
        let taken = |list: &Vec<String>| {
            list.len() == entries.len()
                && list
                    .iter()
                    .zip(&entries)
                    .all(|(a, b)| a.eq_ignore_ascii_case(b))
        };
        if self.built_in.iter().any(taken) {
            self.error = Some("That list is there already.".to_owned());
            return;
        }
        let at = match self.own() {
            Some(i) => {
                self.lists[i] = entries;
                i
            }
            None => match self.lists.iter().position(taken) {
                Some(i) => i,
                None => {
                    self.lists.push(entries);
                    self.lists.len() - 1
                }
            },
        };
        self.pick(1 + self.built_in.len() + at);
    }

    fn delete(&mut self) {
        if let Some(i) = self.own() {
            self.lists.remove(i);
            self.pick(0);
        }
    }
}

impl Workbook {
    pub(super) fn on_custom_list_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &EditCustomLists, window, cx| {
            this.open_custom_lists(window, cx);
        }))
    }

    /// Every custom list fills and sorts know: the built-in ones, then
    /// the user's.
    pub(super) fn all_custom_lists(user: &[Vec<String>]) -> Vec<Vec<String>> {
        let mut lists = zcel_core::fill::default_lists();
        lists.extend(user.iter().cloned());
        lists
    }

    pub(super) fn open_custom_lists(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let form = Form::CustomLists(CustomListsDialog {
            built_in: zcel_core::fill::default_lists(),
            lists: self.user_lists.clone(),
            picked: 0,
            entries: TextBuffer::default(),
            cells: TextBuffer::new(self.state.selection().to_string()),
            field: Some(Field::Entries),
            error: None,
        });
        self.open_form(form, window, cx);
    }

    fn edit_custom_lists(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut CustomListsDialog),
    ) {
        if let Some(Form::CustomLists(d)) = &mut self.forms.dialog {
            d.error = None;
            f(d);
            cx.notify();
        }
    }

    /// Import: the cells named, read along their rows, become the
    /// entries typed.
    fn import_custom_list(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::CustomLists(d)) = &self.forms.dialog else {
            return;
        };
        let found = self.state.cells_named(d.cells.text());
        self.edit_custom_lists(cx, |d| match found {
            Some(texts) => {
                d.picked = 0;
                d.entries = TextBuffer::new(texts.join(", "));
                d.field = Some(Field::Entries);
            }
            None => {
                d.field = Some(Field::Cells);
                d.cells.select_all();
                d.error = Some("Reference isn't valid.".to_owned());
            }
        });
    }

    /// OK: the lists as edited are the user's from now on, in every
    /// window, and kept in the settings.
    fn apply_custom_lists(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::CustomLists(d)) = &mut self.forms.dialog else {
            return;
        };
        // Entries typed and not yet added are added, as Excel adds them.
        if d.picked == 0 && !d.entries.text().trim().is_empty() {
            d.add();
            if d.error.is_some() {
                cx.notify();
                return;
            }
        }
        let lists = d.lists.clone();
        self.close_form(window, cx);
        settings::set_custom_lists(&lists);
        self.take_custom_lists(lists.clone());
        let this = cx.entity();
        cx.defer(move |cx| {
            for handle in cx.windows() {
                if let Some(handle) = handle.downcast::<Workbook>() {
                    let lists = lists.clone();
                    let _ = handle.update(cx, |wb, _, cx| {
                        if cx.entity() != this {
                            wb.take_custom_lists(lists);
                            cx.notify();
                        }
                    });
                }
            }
        });
    }

    fn take_custom_lists(&mut self, user: Vec<Vec<String>>) {
        self.state.set_custom_lists(Self::all_custom_lists(&user));
        self.user_lists = user;
    }

    #[track_caller]
    fn custom_list_field(
        &self,
        field: Field,
        d: &CustomListsDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (name, buffer) = match field {
            Field::Entries => ("List entries", &d.entries),
            Field::Cells => ("Import list from cells", &d.cells),
        };
        self.dialog_field(
            TextTarget::Form,
            name,
            buffer.text(),
            d.field == Some(field),
            false,
            window,
            cx,
            move |this, _, cx| {
                if let Some(Form::CustomLists(d)) = &mut this.forms.dialog {
                    d.field = Some(field);
                    cx.notify();
                }
            },
        )
    }

    pub(super) fn custom_lists_panel(
        &self,
        d: &CustomListsDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let list_label = dialog::label("Custom &lists:");
        let names = std::iter::once("NEW LIST".to_owned())
            .chain(d.built_in.iter().chain(&d.lists).map(|l| l.join(", ")));
        let rows: Vec<_> = names
            .enumerate()
            .map(|(i, name)| {
                let picked = d.picked == i;
                widgets::row(
                    i,
                    SharedString::from(name),
                    picked,
                    picked,
                    cx,
                    move |this, _, cx| this.edit_custom_lists(cx, |d| d.pick(i)),
                )
            })
            .collect();
        let list = widgets::list_box("Custom lists", LIST_H)
            .w(px(LIST_W))
            .children(rows);
        let entries_label = dialog::label("List &entries:");
        let entries = self.custom_list_field(Field::Entries, d, window, cx);
        let add = dialog::button("&Add", cx, |this, _, cx| {
            this.edit_custom_lists(cx, CustomListsDialog::add);
        });
        let delete = if d.own().is_some() {
            dialog::button("&Delete", cx, |this, _, cx| {
                this.edit_custom_lists(cx, CustomListsDialog::delete);
            })
        } else {
            dialog::disabled_button("&Delete")
        };
        let cells_label = dialog::label("&Import list from cells:");
        let cells = self.custom_list_field(Field::Cells, d, window, cx);
        let import = dialog::button("I&mport", cx, Self::import_custom_list);
        let button_w = px(controls::BUTTON_W);
        let right = column()
            .flex_1()
            .gap_1()
            .child(entries_label)
            .child(entries)
            .child("Separate list entries with commas.")
            .child(
                row()
                    .mt_1()
                    .child(add.min_w(button_w))
                    .child(delete.min_w(button_w)),
            );
        self.form_panel("Custom Lists", DIALOG_W, window, cx)
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .child(column().gap_1().child(list_label).child(list))
                    .child(right),
            )
            .child(
                row()
                    .mt_2()
                    .child(cells_label)
                    .child(cells.flex_1())
                    .child(import.min_w(button_w)),
            )
            .children(error_line(d.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_custom_lists),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(
                cx.listener(|this, _: &Confirm, window, cx| this.apply_custom_lists(window, cx)),
            )
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use gpui::accesskit::Role;
    use zcel_core::{Book, CellRange, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    #[gpui::test]
    fn a_list_typed_or_imported_is_kept_and_fills_follow_it(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(EditCustomLists);
        vcx.run_until_parked();
        let frame = seen::last_frame();
        let of = |role: Role, name: &str| {
            frame
                .iter()
                .find(|a| a.role == role && a.label == name)
                .unwrap_or_else(|| panic!("no {name}"))
        };
        of(Role::Dialog, "Custom Lists");
        of(Role::ListBoxOption, "NEW LIST");
        of(Role::ListBoxOption, "Sun, Mon, Tue, Wed, Thu, Fri, Sat");
        assert!(of(Role::TextInput, "List entries").current);
        // A built-in list cannot be deleted.
        assert!(of(Role::Button, "Delete").disabled);
        // Typed entries are added on OK.
        vcx.simulate_input("North, East, South, West");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| {
            assert!(wb.forms.dialog.is_none());
            assert_eq!(wb.user_lists, [["North", "East", "South", "West"]]);
            // The fill handle steps through the new list.
            wb.update(cx, |s| {
                s.set_cell(CellRef::new(0, 0), "East").unwrap();
                s.select(CellRef::new(0, 0), false);
                s.fill_to(CellRange::new(CellRef::new(0, 0), CellRef::new(3, 0)));
            });
            assert_eq!(wb.state.input(CellRef::new(3, 0)).as_deref(), Some("North"));
        });
        // The list is in the dialog next time, and can be deleted;
        // a range of cells can be imported.
        vcx.dispatch_action(EditCustomLists);
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| {
            wb.edit_custom_lists(cx, |d| {
                assert_eq!(d.lists.len(), 1);
                d.pick(5);
                assert_eq!(d.entries.text(), "North, East, South, West");
                d.delete();
                assert!(d.lists.is_empty());
                d.cells = TextBuffer::new("A1:A4".to_owned());
            });
        });
        wb.update_in(vcx, |wb, window, cx| wb.import_custom_list(window, cx));
        wb.update(vcx, |wb, cx| {
            wb.edit_custom_lists(cx, |d| {
                assert_eq!(d.entries.text(), "East, South, West, North");
                d.add();
                assert_eq!(d.lists, [["East", "South", "West", "North"]]);
                // One entry is no list.
                d.pick(0);
                d.entries = TextBuffer::new("alone".to_owned());
                d.add();
                assert!(d.error.is_some());
            });
        });
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(wb.forms.dialog.is_none());
            assert_eq!(
                wb.user_lists.len(),
                1,
                "Cancel keeps the lists as they were"
            );
        });
    }
}
