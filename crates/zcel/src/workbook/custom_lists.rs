//! The Custom Lists dialog: Excel's built-in lists of days and months,
//! which stay as they are, and the user's own, kept in zcel's settings
//! (`settings.rs`). Fills step through them and sorts can follow them.
//!
//! As Excel's (Options > Advanced > Edit Custom Lists): the lists at the
//! left, the entries of the one chosen beside them, a line each, Add and
//! Delete, and Import from cells, which asks whether rows or columns are
//! the lists when the cells are several of both. What is changed is kept
//! on OK.

use gpui::{Context, Div, SharedString, Stateful, Window, actions, div, prelude::*, px};
use zcel_core::TextBuffer;

use super::dialog_field::{column, error_line, row};
use super::forms::Form;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, controls, dialog, settings, widgets};
use crate::state::BoxStyle;

actions!(zcel, [EditCustomLists]);

/// Excel's dialog is 495 wide, its list of lists 178 and its entries 185
/// by 175, and the question Import asks 210.
const DIALOG_W: f32 = 508.;
const LIST_W: f32 = 178.;
const ENTRIES_W: f32 = 185.;
const LIST_H: f32 = 175.;
const IMPORT_W: f32 = 224.;
/// The rows' ids start here, apart from those of the lists of the dialog
/// this one may be over, whose rows count from 0.
const ROW_IDS: usize = 1000;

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
    /// The entries, a line each.
    entries: TextBuffer,
    cells: TextBuffer,
    /// The field typing goes to; none while the list has the keyboard.
    field: Option<Field>,
    /// Import's question while it is asked: whether rows are the lists.
    importing: Option<bool>,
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

    /// Whether typing goes to the entries, where Enter starts the next.
    pub(super) fn in_lines(&self) -> bool {
        self.field == Some(Field::Entries) && self.importing.is_none()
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
                .map(|l| l.join("\n"))
                .unwrap_or_default(),
        };
        self.entries = TextBuffer::new(shown);
        self.field = None;
    }

    /// The entries as they are typed, blank lines left out.
    fn typed(&self) -> Vec<String> {
        self.entries
            .text()
            .lines()
            .map(|e| e.trim().to_owned())
            .filter(|e| !e.is_empty())
            .collect()
    }

    /// Add: the entries typed become a new list, or replace the user's
    /// list that is chosen. With none typed the entries take the
    /// keyboard.
    fn add(&mut self) {
        let entries = self.typed();
        if entries.is_empty() || (self.picked > 0 && self.own().is_none()) {
            self.pick(0);
            self.field = Some(Field::Entries);
            return;
        }
        let at = match self.own() {
            Some(i) => {
                self.lists[i] = entries;
                i
            }
            None => self.add_list(entries),
        };
        self.pick(1 + self.built_in.len() + at);
    }

    /// Puts `entries` among the user's lists, and gives their place.
    fn add_list(&mut self, entries: Vec<String>) -> usize {
        let same = |list: &Vec<String>| *list == entries;
        match self.lists.iter().position(same) {
            Some(i) => i,
            None => {
                self.lists.push(entries);
                self.lists.len() - 1
            }
        }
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
            if !this.is_modal() {
                this.open_custom_lists(window, cx);
            }
        }))
    }

    /// Every custom list fills and sorts know: the built-in ones, then
    /// the user's.
    pub(super) fn all_custom_lists(user: &[Vec<String>]) -> Vec<Vec<String>> {
        let mut lists = zcel_core::fill::default_lists();
        lists.extend(user.iter().cloned());
        lists
    }

    /// Opens the dialog, over the one that has the keyboard if there is
    /// one (Options, Sort).
    pub(super) fn open_custom_lists(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let form = Form::CustomLists(CustomListsDialog {
            built_in: zcel_core::fill::default_lists(),
            lists: self.user_lists.clone(),
            picked: 0,
            entries: TextBuffer::default(),
            cells: TextBuffer::new(self.absolute_reference(self.state.selection())),
            field: None,
            importing: None,
            error: None,
        });
        self.open_form_over(form, window, cx);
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

    /// Import: each column of the cells named is a list, or a single
    /// row is one; cells of several rows and columns ask which.
    fn import_custom_lists(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::CustomLists(d)) = &self.forms.dialog else {
            return;
        };
        let text = d.cells.text().to_owned();
        match self.state.named_size(&text) {
            Some((2.., 2..)) => self.edit_custom_lists(cx, |d| d.importing = Some(false)),
            Some((rows, _)) => self.take_lists_from_cells(rows == 1, cx),
            None => self.edit_custom_lists(cx, |d| {
                d.field = Some(Field::Cells);
                d.cells.select_all();
                d.error = Some("Reference isn't valid.".to_owned());
            }),
        }
    }

    fn take_lists_from_cells(&mut self, by_row: bool, cx: &mut Context<Self>) {
        let Some(Form::CustomLists(d)) = &self.forms.dialog else {
            return;
        };
        let found = self.state.lists_in_cells(d.cells.text(), by_row);
        self.edit_custom_lists(cx, |d| {
            d.importing = None;
            let (lists, ignored) = found.unwrap_or_default();
            let mut last = None;
            for list in lists {
                last = Some(d.add_list(list));
            }
            if let Some(at) = last {
                d.pick(1 + d.built_in.len() + at);
            }
            if ignored {
                d.error = Some("Cells without simple text were ignored.".to_owned());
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
        if !d.typed().is_empty() && (d.picked == 0 || d.own().is_some()) {
            d.add();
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

    /// The question Import asks of cells that are several rows and
    /// columns, as Excel's "Import Custom Lists".
    fn import_lists_panel(
        &self,
        by_row: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let which = dialog::group(
            "Import lists from",
            [
                dialog::choice("&Rows", by_row, cx, |this, _, cx| {
                    this.edit_custom_lists(cx, |d| d.importing = Some(true));
                }),
                dialog::choice("&Columns", !by_row, cx, |this, _, cx| {
                    this.edit_custom_lists(cx, |d| d.importing = Some(false));
                }),
            ],
        )
        .flex_col()
        .items_start();
        self.form_panel("Import Custom Lists", IMPORT_W, window, cx)
            .child("Import lists from")
            .child(which.mt_1().ml_2())
            .child(dialog::buttons([
                dialog::default_button("OK", cx, move |this, _, cx| {
                    this.take_lists_from_cells(by_row, cx);
                }),
                dialog::button("Cancel", cx, |this, _, cx| {
                    this.edit_custom_lists(cx, |d| d.importing = None);
                }),
            ]))
            .on_action(cx.listener(|this, _: &Cancel, _, cx| {
                this.edit_custom_lists(cx, |d| d.importing = None);
            }))
    }

    pub(super) fn custom_lists_panel(
        &self,
        d: &CustomListsDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if let Some(by_row) = d.importing {
            return self.import_lists_panel(by_row, window, cx);
        }
        let enter = |field: Field| {
            move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                this.edit_custom_lists(cx, |d| d.field = Some(field));
            }
        };
        let list_label = dialog::label("Custom &lists:");
        let names = std::iter::once("NEW LIST".to_owned())
            .chain(d.built_in.iter().chain(&d.lists).map(|l| l.join(", ")));
        let rows: Vec<_> = names
            .enumerate()
            .map(|(i, name)| {
                let picked = d.picked == i;
                widgets::row(
                    ROW_IDS + i,
                    SharedString::from(name),
                    picked,
                    picked && d.field.is_none(),
                    cx,
                    move |this, _, cx| this.edit_custom_lists(cx, |d| d.pick(i)),
                )
                .truncate()
            })
            .collect();
        let list = widgets::list_box("Custom lists", LIST_H)
            .w(px(LIST_W))
            .children(rows);
        let entries_label = dialog::label("List &entries:");
        let entries = self
            .form_lines(
                "List entries",
                &d.entries,
                d.field == Some(Field::Entries),
                LIST_H,
                window,
                cx,
                enter(Field::Entries),
            )
            .w(px(ENTRIES_W));
        let add = dialog::button("&Add", cx, |this, _, cx| {
            this.dialog_keys.enter_field();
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
        let cells = self.dialog_ref_field(
            TextTarget::Form,
            "Import list from cells",
            d.cells.text(),
            d.field == Some(Field::Cells),
            BoxStyle::CELLS,
            window,
            cx,
            enter(Field::Cells),
        );
        let import = dialog::button("I&mport", cx, Self::import_custom_lists);
        let button_w = px(controls::BUTTON_W);
        self.form_panel("Custom Lists", DIALOG_W, window, cx)
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .child(column().gap_1().child(list_label).child(list))
                    .child(column().gap_1().child(entries_label).child(entries))
                    .child(
                        column()
                            .gap_2()
                            .mt_6()
                            .child(add.min_w(button_w))
                            .child(delete.min_w(button_w)),
                    ),
            )
            .child(div().mt_1().child("Press Enter to separate list entries."))
            .child(
                row()
                    .mt_1()
                    .child(
                        row()
                            .w(px(LIST_W))
                            .flex_none()
                            .justify_end()
                            .child(cells_label),
                    )
                    .child(cells.w(px(ENTRIES_W)).flex_none())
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
        // The keyboard starts in the list, on NEW LIST.
        assert!(of(Role::ListBoxOption, "NEW LIST").current);
        of(Role::ListBoxOption, "Sun, Mon, Tue, Wed, Thu, Fri, Sat");
        // A built-in list cannot be deleted.
        assert!(of(Role::Button, "Delete").disabled);
        // Add with nothing typed goes to the entries, where Enter starts
        // the next line.
        vcx.simulate_keystrokes("alt-a");
        vcx.simulate_input("North");
        vcx.simulate_keystrokes("enter");
        vcx.simulate_input("East");
        vcx.simulate_keystrokes("enter");
        vcx.simulate_input("South");
        vcx.simulate_keystrokes("alt-a");
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| {
            wb.edit_custom_lists(cx, |d| {
                assert_eq!(d.lists, [["North", "East", "South"]]);
                assert_eq!(d.picked, 5);
            });
        });
        // Typed entries not yet added are added on OK, here to the list
        // they were chosen from.
        vcx.simulate_keystrokes("alt-e end");
        wb.update(vcx, |wb, cx| {
            wb.edit_text_of(TextTarget::Form, cx, |b| {
                b.move_to_edge(true, false);
                b.insert("\nWest");
            });
        });
        vcx.simulate_keystrokes("tab enter");
        wb.update_in(vcx, |wb, window, cx| wb.apply_custom_lists(window, cx));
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
        // The list is in the dialog next time, and can be deleted; lists
        // are imported from cells, asking which way when there are rows
        // and columns.
        vcx.dispatch_action(EditCustomLists);
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| {
            wb.edit_custom_lists(cx, |d| {
                d.pick(5);
                assert_eq!(d.entries.text(), "North\nEast\nSouth\nWest");
                d.delete();
                assert!(d.lists.is_empty());
                d.cells = TextBuffer::new("A1:A4".to_owned());
            });
        });
        wb.update_in(vcx, |wb, window, cx| wb.import_custom_lists(window, cx));
        wb.update(vcx, |wb, cx| {
            wb.edit_custom_lists(cx, |d| {
                assert_eq!(d.lists, [["East", "South", "West", "North"]]);
                d.cells = TextBuffer::new("A1:B2".to_owned());
            });
        });
        wb.update_in(vcx, |wb, window, cx| wb.import_custom_lists(window, cx));
        vcx.run_until_parked();
        assert!(
            seen::last_frame()
                .iter()
                .any(|a| a.role == Role::Dialog && a.label == "Import Custom Lists")
        );
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| {
            wb.edit_custom_lists(cx, |d| {
                assert_eq!(d.importing, None);
                assert_eq!(d.lists[1], ["East", "South"]);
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

    #[gpui::test]
    fn the_options_dialog_opens_it_over_itself_and_has_the_keyboard_back(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        wb.update_in(vcx, |wb, window, cx| {
            wb.open_options_on("Advanced", window, cx);
        });
        vcx.run_until_parked();
        vcx.simulate_keystrokes("alt-o");
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, _| {
            assert!(wb.forms.focus.is_focused(window));
        });
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, _| {
            assert!(wb.forms.dialog.is_none());
            assert!(wb.options.dialog.is_some());
            assert!(wb.options.focus.is_focused(window));
        });
    }
}
