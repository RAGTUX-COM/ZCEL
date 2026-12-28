//! The Watch Window (Formulas > Watch Window): the watched cells of the
//! book, each with its book, sheet, name, cell, value and formula, as
//! they are now. Excel's is a tool window that floats or docks; this one
//! is a pane of the dock (`task_pane.rs`). Add Watch asks for the cells
//! in a box with the selection in it (`go_to.rs`), Delete Watch takes
//! away the row chosen, and a double-click on a row goes to its cell.
//! Which cells are watched is the book's (`state/watches.rs`).

use gpui::accesskit::Role;
use gpui::{
    Context, Div, ElementId, MouseButton, MouseDownEvent, SharedString, Stateful, Window, actions,
    div, prelude::*, px,
};
use zcel_core::{CellRef, SheetId};

use super::a11y_shell::Access;
use super::controls::{self, Button};
use super::dialog_keys::Kind;
use super::task_pane::{self, PaneId};
use super::tokens;
use super::{Cancel, Confirm, Delete, Workbook, colors, dialog};
use crate::state::Watch;

actions!(zcel, [WatchWindow]);

/// The columns, as Excel heads them, and the share of the pane each
/// takes.
const COLUMNS: [(&str, f32); 6] = [
    ("Book", 0.17),
    ("Sheet", 0.15),
    ("Name", 0.14),
    ("Cell", 0.1),
    ("Value", 0.18),
    ("Formula", 0.26),
];

/// What a row is read as: where the cell is, what it shows and its
/// formula.
pub(super) fn row_name(book: &str, watch: &Watch) -> String {
    let mut name = format!("{book} {} {}", watch.sheet_name, watch.at);
    for part in [&watch.name, &watch.value, &watch.formula] {
        if !part.is_empty() {
            name.push_str(", ");
            name.push_str(part);
        }
    }
    name
}

impl Workbook {
    pub(super) fn watch_window_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &WatchWindow, window, cx| {
            this.toggle_task_pane(PaneId::WatchWindow, window, cx);
        }))
    }

    /// Delete Watch: the row chosen is watched no longer, and the row
    /// that takes its place is chosen.
    pub(super) fn delete_watch(&mut self, cx: &mut Context<Self>) {
        let Some(chosen) = self.task_panes.watch else {
            return;
        };
        if self.is_calculating() {
            return;
        }
        let rows = self.state.watches();
        let at = rows.iter().position(|w| (w.sheet, w.at) == chosen);
        self.apply(cx, |s| s.delete_watches(&[chosen]));
        let rows = self.state.watches();
        self.task_panes.watch = at
            .and_then(|i| rows.get(i).or(rows.last()))
            .map(|w| (w.sheet, w.at));
        cx.notify();
    }

    /// Chooses a row; a second press on it goes to its cell.
    fn pick_watch(&mut self, row: (SheetId, CellRef), go: bool, cx: &mut Context<Self>) {
        self.task_panes.watch = Some(row);
        if go {
            self.apply(cx, |s| s.go_to_watch(row.0, row.1));
        }
        cx.notify();
    }

    /// A row of the list: its six cells, cut where they do not fit.
    fn watch_row(
        &self,
        index: usize,
        book: &str,
        watch: &Watch,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let row = (watch.sheet, watch.at);
        let selected = self.task_panes.watch == Some(row);
        let el = dialog::option(
            div(),
            index,
            row_name(book, watch),
            selected,
            false,
            cx,
            move |this, _, cx| this.pick_watch(row, false, cx),
        );
        let cell = watch.at.to_string();
        let texts = [
            book,
            &watch.sheet_name,
            &watch.name,
            &cell,
            &watch.value,
            &watch.formula,
        ];
        let cells = COLUMNS.iter().zip(texts).map(|((_, share), text)| {
            div()
                .w(gpui::relative(*share))
                .flex_none()
                .pr_1()
                .truncate()
                .child(SharedString::from(text.to_owned()))
        });
        controls::list_row(el, selected, false)
            .children(cells)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.pick_watch(row, event.click_count >= 2, cx);
                }),
            )
    }

    /// The Watch Window.
    pub(super) fn render_watch_window(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let rows = self.state.watches();
        // The row chosen may have gone (deleted, undone, its sheet).
        if let Some(chosen) = self.task_panes.watch
            && !rows.iter().any(|w| (w.sheet, w.at) == chosen)
        {
            self.task_panes.watch = None;
        }
        let book = self.display_name();
        let scroll = self.task_panes.scroll.clone();
        let add_id = ElementId::from("watch-add");
        let chosen = self.task_panes.watch.is_some();
        let (top, list) = dialog::scrolled(&scroll, || {
            let add = task_pane::button(
                add_id.clone(),
                Access::new(Role::Button, "Add Watch..."),
                Button::Standard,
                cx,
                |this, window, cx| this.open_add_watch(window, cx),
            )
            .child("Add Watch...");
            let delete = task_pane::button(
                "watch-delete",
                Access::new(Role::Button, "Delete Watch").disabled(!chosen),
                Button::Standard,
                cx,
                |this, _, cx| this.delete_watch(cx),
            )
            .when(!chosen, |d| d.text_color(colors::fg3()))
            .child("Delete Watch");
            let top = div()
                .mt(px(task_pane::BODY_INSET))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(tokens::SPACE_12))
                .child(add)
                .child(delete);
            let heads = COLUMNS.iter().map(|(head, share)| {
                div()
                    .w(gpui::relative(*share))
                    .flex_none()
                    .pr_1()
                    .truncate()
                    .child(*head)
            });
            let header = Access::new(Role::Row, "Book, Sheet, Name, Cell, Value, Formula")
                .apply(div().id("watch-heads"))
                .h(px(controls::LIST_ROW_H))
                .px_1()
                .flex()
                .flex_none()
                .items_center()
                .border_b_1()
                .border_color(colors::stroke1())
                .text_color(colors::fg2())
                .children(heads);
            dialog::new_set();
            let listed: Vec<Stateful<Div>> = rows
                .iter()
                .enumerate()
                .map(|(i, watch)| self.watch_row(i, &book, watch, cx))
                .collect();
            let list = controls::list_box(dialog::list("Watches"))
                .mt(px(tokens::SPACE_12))
                .flex_1()
                .min_h(px(4. * controls::LIST_ROW_H))
                .child(header)
                .children(listed);
            (top, list)
        });
        let body = task_pane::body("watch-body")
            .track_scroll(&scroll)
            .child(top)
            .child(list);
        let focus = self.task_panes.focus.clone();
        self.task_pane(PaneId::WatchWindow, &focus, Some(add_id), window, cx)
            .child(body)
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                // Enter presses the control the ring is on; on a row it
                // goes to the row's cell.
                let on_row = matches!(this.focused_stop_kind(), Some(Kind::Row { .. }));
                match this.task_panes.watch {
                    Some(row) if on_row => this.pick_watch(row, true, cx),
                    _ => this.dialog_space(window, cx),
                }
            }))
            .on_action(cx.listener(|this, _: &Delete, _, cx| {
                this.delete_watch(cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.leave_task_pane(window, cx);
            }))
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext, size};
    use zcel_core::Book;

    use super::*;
    use crate::state::GridState;
    use crate::workbook::a11y_shell::{Access as Seen, seen};
    use crate::workbook::key_bindings;

    fn at(cell: &str) -> CellRef {
        cell.parse().unwrap()
    }

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, at("A1"), "5").unwrap();
        book.set_input(sheet, at("A2"), "=A1*2").unwrap();
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.simulate_resize(size(px(1280.), px(800.)));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn try_find(role: Role, name: &str) -> Option<Seen> {
        seen::last_frame()
            .into_iter()
            .find(|a| a.role == role && a.label == name)
    }

    fn find(role: Role, name: &str) -> Seen {
        try_find(role, name).unwrap_or_else(|| {
            let names: Vec<_> = seen::last_frame()
                .into_iter()
                .filter(|a| a.role == role)
                .map(|a| a.label.to_string())
                .collect();
            panic!("no {role:?} named {name:?} among {names:?}")
        })
    }

    fn rows() -> Vec<String> {
        seen::last_frame()
            .into_iter()
            .filter(|a| a.role == Role::ListBoxOption)
            .map(|a| a.label.to_string())
            .collect()
    }

    #[test]
    fn a_row_is_read_with_what_it_shows() {
        let watch = Watch {
            sheet: Book::new().first_sheet(),
            at: at("B2"),
            sheet_name: "Sheet1".to_owned(),
            name: String::new(),
            value: "10".to_owned(),
            formula: "=A1*2".to_owned(),
        };
        assert_eq!(
            row_name("Book.xlsx", &watch),
            "Book.xlsx Sheet1 B2, 10, =A1*2"
        );
    }

    #[gpui::test]
    fn the_watch_window_adds_lists_follows_and_deletes_watches(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(WatchWindow);
        vcx.run_until_parked();
        assert_eq!(find(Role::Pane, "Watch Window").role, Role::Pane);
        assert!(find(Role::Button, "Add Watch...").current);
        assert!(find(Role::Button, "Delete Watch").disabled);
        assert_eq!(find(Role::ListBox, "Watches").role, Role::ListBox);
        assert!(rows().is_empty());
        // Add Watch offers the selection, and Add watches it.
        wb.update_in(vcx, |wb, window, cx| {
            wb.leave_task_pane(window, cx);
            wb.update(cx, |s| {
                s.select(at("A1"), false);
                s.select(at("A2"), true);
            });
            wb.open_add_watch(window, cx);
        });
        vcx.run_until_parked();
        assert_eq!(find(Role::Dialog, "Add Watch").role, Role::Dialog);
        let offered = wb.read_with(vcx, |wb, _| {
            wb.go_to_ui.buffer_ref().map(|b| b.text().to_owned())
        });
        assert_eq!(offered.as_deref(), Some("=Sheet1!$A$1:$A$2"));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert!(try_find(Role::Dialog, "Add Watch").is_none());
        assert_eq!(
            rows(),
            ["Untitled Sheet1 A1, 5", "Untitled Sheet1 A2, 10, =A1*2"]
        );
        // The value follows the cell.
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| s.set_cell(at("A1"), "7").unwrap());
        });
        vcx.run_until_parked();
        assert_eq!(
            rows(),
            ["Untitled Sheet1 A1, 7", "Untitled Sheet1 A2, 14, =A1*2"]
        );
        // A row chosen can be gone to and deleted; undo brings it back.
        let sheet = wb.read_with(vcx, |wb, _| wb.state.sheet());
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| s.select(at("D9"), false));
            wb.pick_watch((sheet, at("A2")), true, cx);
        });
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| wb.state.active()), at("A2"));
        assert_eq!(
            find(Role::ListBoxOption, "Untitled Sheet1 A2, 14, =A1*2").selected,
            Some(true)
        );
        assert!(!find(Role::Button, "Delete Watch").disabled);
        wb.update(vcx, |wb, cx| wb.delete_watch(cx));
        vcx.run_until_parked();
        assert_eq!(rows(), ["Untitled Sheet1 A1, 7"]);
        // The row left is chosen in its place.
        assert_eq!(
            find(Role::ListBoxOption, "Untitled Sheet1 A1, 7").selected,
            Some(true)
        );
        wb.update(vcx, |wb, cx| wb.apply(cx, GridState::undo));
        vcx.run_until_parked();
        assert_eq!(rows().len(), 2);
        // The command again closes the window.
        vcx.dispatch_action(WatchWindow);
        vcx.run_until_parked();
        assert!(try_find(Role::Pane, "Watch Window").is_none());
    }
}
