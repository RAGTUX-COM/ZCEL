//! Workbook Performance (Review > Check Performance): the empty cells
//! with formatting they have no use for, sheet by sheet, and what clears
//! it, on one sheet or all of them. Which cells those are is
//! `zcel_core`'s (`book/excess.rs`); a press on a sheet lists its ranges,
//! and one on a range goes to it. Finding them takes seconds in a large
//! workbook, so it is done off the UI thread, and the pane shows the last
//! list until the next is there.

use std::sync::Arc;

use gpui::accesskit::Role;
use gpui::{
    Context, Div, ElementId, SharedString, Stateful, Task, Window, actions, div, prelude::*, px,
};
use zcel_core::{ExcessCells, SheetId, SheetItemPlace, SheetVisibility};

use super::a11y_shell::Access;
use super::controls::Button;
use super::task_pane::{self, PaneId};
use super::tokens::{self, TokenStyle};
use super::{Cancel, Confirm, Workbook, colors, dialog};

actions!(zcel, [CheckPerformance]);

/// The most ranges of a sheet the pane lists one by one.
const MOST_LISTED: usize = 200;

/// The cells found, by sheet; sheets without any are left out.
type Found = Vec<(SheetId, Vec<ExcessCells>)>;

#[derive(Default)]
pub(super) struct PerformanceUi {
    /// The state's revision the list was made at; none before the first.
    checked: Option<u64>,
    /// The next list being made.
    checking: Option<Task<()>>,
    found: Arc<Found>,
    /// The sheet whose ranges show.
    sheet: Option<SheetId>,
    /// How many cells the last press cleared.
    cleared: Option<u64>,
}

fn cells(n: u64) -> String {
    match n {
        1 => "1 cell".to_owned(),
        n => format!("{} cells", grouped(n)),
    }
}

/// `n` with its thousands apart.
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(d);
    }
    out
}

fn total(found: &[ExcessCells]) -> u64 {
    found.iter().map(ExcessCells::count).sum()
}

impl PerformanceUi {
    /// Shows `found`, and all sheets if the one shown is not among them.
    fn list(&mut self, found: Found) {
        self.sheet = self
            .sheet
            .filter(|s| found.iter().any(|(sheet, _)| sheet == s));
        self.found = Arc::new(found);
    }
}

impl Workbook {
    pub(super) fn performance_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &CheckPerformance, window, cx| {
            this.task_panes.performance = PerformanceUi::default();
            this.toggle_task_pane(PaneId::Performance, window, cx);
        }))
    }

    /// Reads the workbook again after a change. A change while it is being
    /// read waits for that to end: there is never more than one reading.
    fn sync_performance(&mut self, cx: &mut Context<Self>) {
        let revision = self.state.revision();
        let ui = &mut self.task_panes.performance;
        if ui.checked == Some(revision) || ui.checking.is_some() {
            return;
        }
        let book = self.state.book.clone();
        let reading = cx.background_executor().spawn(async move {
            let sheets = book.sheet_ids().into_iter();
            sheets
                .map(|sheet| (sheet, book.excess_formatting(sheet)))
                .filter(|(_, found)| !found.is_empty())
                .collect::<Found>()
        });
        ui.checking = Some(cx.spawn(async move |this, cx| {
            let found = reading.await;
            let _ = this.update(cx, |wb, cx| {
                let ui = &mut wb.task_panes.performance;
                ui.checking = None;
                ui.checked = Some(revision);
                ui.list(found);
                cx.notify();
            });
        }));
    }

    fn clear_excess(&mut self, sheets: &[SheetId], cx: &mut Context<Self>) {
        if self.is_calculating() {
            return;
        }
        let mut cleared = 0;
        self.apply(cx, |s| cleared = s.clear_excess(sheets));
        if cleared > 0 {
            let ui = &mut self.task_panes.performance;
            ui.cleared = Some(cleared);
            // Nothing is left on these, which needs no reading to know.
            let rest = ui.found.iter().filter(|(s, _)| !sheets.contains(s));
            ui.list(rest.cloned().collect());
        }
    }

    pub(super) fn render_performance_pane(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.sync_performance(cx);
        // A sheet deleted since is not listed.
        let sheets = self.state.book.sheet_ids();
        let found = self.task_panes.performance.found.clone();
        let found: Vec<&(SheetId, Vec<ExcessCells>)> =
            found.iter().filter(|(s, _)| sheets.contains(s)).collect();
        let first_time = self.task_panes.performance.checked.is_none();
        let shown = self.task_panes.performance.sheet;
        let cleared = self.task_panes.performance.cleared;
        let scroll = self.task_panes.scroll.clone();
        let text = |id: &'static str, text: String| {
            Access::new(Role::Label, text.clone())
                .apply(div().id(id))
                .child(SharedString::from(text))
        };
        let first = match (shown, found.is_empty()) {
            (Some(_), _) => Some(ElementId::from("performance-back")),
            (None, false) => Some(ElementId::from("performance-clear")),
            (None, true) => None,
        };
        let parts: Vec<gpui::AnyElement> = dialog::scrolled(&scroll, || {
            let mut parts: Vec<gpui::AnyElement> = Vec::new();
            let all: u64 = found.iter().map(|(_, f)| total(f)).sum();
            if let Some(cleared) = cleared {
                let said = format!("Formatting was cleared from {}.", cells(cleared));
                parts.push(text("performance-cleared", said).into_any_element());
            }
            if found.is_empty() {
                let said = match first_time {
                    true => "Checking the workbook\u{2026}",
                    false => "No cells away from the data have formatting they do not need.",
                };
                parts.push(text("performance-none", said.to_owned()).into_any_element());
                return parts;
            }
            if let Some((sheet, ranges)) = found.iter().find(|(s, _)| Some(*s) == shown) {
                let sheet = *sheet;
                let name = self.state.book.sheet_name(sheet).to_owned();
                parts.push(
                    task_pane::button(
                        "performance-back",
                        Access::new(Role::Button, "All sheets"),
                        Button::Standard,
                        cx,
                        |this, _, cx| {
                            this.task_panes.performance.sheet = None;
                            this.dialog_keys.start_on("performance-clear".into());
                            cx.notify();
                        },
                    )
                    .child("All sheets")
                    .into_any_element(),
                );
                let head = format!("{name}: {} to clear", cells(total(ranges)));
                parts.push(
                    text("performance-sheet", head)
                        .type_body_strong()
                        .into_any_element(),
                );
                parts.push(
                    task_pane::button(
                        "performance-clear-sheet",
                        Access::new(Role::Button, "Optimize sheet"),
                        Button::Brand,
                        cx,
                        move |this, _, cx| this.clear_excess(&[sheet], cx),
                    )
                    .child("Optimize sheet")
                    .into_any_element(),
                );
                let hidden = self.state.book.sheet_visibility(sheet) != SheetVisibility::Visible;
                let rows = ranges.iter().take(MOST_LISTED).enumerate().map(|(i, r)| {
                    let range = r.range;
                    let what = r.excess.label();
                    let el = task_pane::button(
                        ("performance-range", i),
                        Access::new(Role::Button, format!("{range}, {what}")).disabled(hidden),
                        Button::Subtle { on: false },
                        cx,
                        move |this, _, cx| {
                            this.apply(cx, |s| {
                                let _ = s.go_to_item(sheet, Some(SheetItemPlace::Cells(range)));
                            });
                        },
                    );
                    entry(el, range.to_string(), what)
                });
                parts.push(list("Cells to clear").children(rows).into_any_element());
                if ranges.len() > MOST_LISTED {
                    let more = format!("and {} more", grouped((ranges.len() - MOST_LISTED) as u64));
                    parts.push(text("performance-more", more).into_any_element());
                }
                return parts;
            }
            let said = format!(
                "{} away from the data {} formatting that makes the file larger and slower to \
                 open. Clearing it leaves what is in cells, notes and rules.",
                cells(all),
                if all == 1 { "has" } else { "have" }
            );
            parts.push(text("performance-all", said).into_any_element());
            let sheets: Vec<SheetId> = found.iter().map(|(s, _)| *s).collect();
            parts.push(
                task_pane::button(
                    "performance-clear",
                    Access::new(Role::Button, "Optimize all"),
                    Button::Brand,
                    cx,
                    move |this, _, cx| this.clear_excess(&sheets, cx),
                )
                .child("Optimize all")
                .into_any_element(),
            );
            let rows = found.iter().enumerate().map(|(i, (sheet, ranges))| {
                let sheet = *sheet;
                let name = self.state.book.sheet_name(sheet).to_owned();
                let count = match ranges.len() {
                    1 => "1 range".to_owned(),
                    n => format!("{} ranges", grouped(n as u64)),
                };
                let el = task_pane::button(
                    ("performance-on", i),
                    Access::new(Role::Button, format!("{name}, {count}")),
                    Button::Subtle { on: false },
                    cx,
                    move |this, _, cx| {
                        this.task_panes.performance.sheet = Some(sheet);
                        this.task_panes.performance.cleared = None;
                        this.dialog_keys.start_on("performance-back".into());
                        cx.notify();
                    },
                );
                entry(el, name, count)
            });
            parts.push(list("Sheets").children(rows).into_any_element());
            parts
        });
        let body = task_pane::body("performance-body")
            .track_scroll(&scroll)
            .pt(px(task_pane::BODY_INSET))
            .gap(px(tokens::SPACE_12))
            .items_start()
            .children(parts);
        let focus = self.task_panes.focus.clone();
        self.task_pane(PaneId::Performance, &focus, first, window, cx)
            .child(body)
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.dialog_space(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.leave_task_pane(window, cx);
            }))
    }
}

fn list(name: &'static str) -> Stateful<Div> {
    Access::new(Role::List, name)
        .apply(div().id(name))
        .w_full()
        .flex()
        .flex_col()
}

/// A row of a list: `name` at the left, `what` after it.
fn entry(el: Stateful<Div>, name: String, what: String) -> Stateful<Div> {
    el.w_full()
        .justify_start()
        .gap(px(tokens::SPACE_12))
        .child(div().flex_none().child(SharedString::from(name)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(colors::fg2())
                .child(SharedString::from(what)),
        )
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, size};
    use zcel_core::{Book, CellRef, Color};

    use super::*;
    use crate::state::GridState;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn labels() -> Vec<String> {
        let frame = seen::last_frame().into_iter();
        frame.map(|a| a.label.to_string()).collect()
    }

    #[test]
    fn thousands_are_set_apart() {
        assert_eq!(cells(1), "1 cell");
        assert_eq!(cells(999), "999 cells");
        assert_eq!(cells(1_234_567), "1,234,567 cells");
    }

    #[gpui::test]
    fn the_pane_finds_clears_and_follows_undo(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, CellRef::new(0, 0), "1").unwrap();
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.simulate_resize(size(px(1280.), px(800.)));
        wb.update_in(vcx, |wb, window, cx| {
            let focus = wb.focus.clone();
            window.focus(&focus, cx);
            wb.apply(cx, |s| {
                s.select(CellRef::new(39, 3), false);
                s.set_fill(Some(Color::rgb(0xFF0000)));
            });
        });
        vcx.dispatch_action(CheckPerformance);
        vcx.run_until_parked();
        assert!(labels().iter().any(|l| l == "Sheet1, 1 range"));
        // After a change the list stays until the workbook is read again,
        // off this thread and once at a time.
        wb.update(vcx, |wb, cx| {
            let ranges = |wb: &Workbook| wb.task_panes.performance.found[0].1.len();
            let fill = |s: &mut GridState, row| {
                s.select(CellRef::new(row, 3), false);
                s.set_fill(Some(Color::rgb(0xFF0000)));
            };
            wb.apply(cx, |s| fill(s, 79));
            wb.sync_performance(cx);
            assert!(wb.task_panes.performance.checking.is_some());
            assert_eq!(ranges(wb), 1);
            wb.apply(cx, |s| fill(s, 119));
            wb.sync_performance(cx);
            assert_eq!(ranges(wb), 1);
        });
        vcx.run_until_parked();
        assert!(labels().iter().any(|l| l == "Sheet1, 3 ranges"));
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.undo();
                s.undo();
            });
        });
        vcx.run_until_parked();
        assert!(labels().iter().any(|l| l == "Sheet1, 1 range"));
        // Into the sheet's list and back, by the keyboard.
        wb.update(vcx, |wb, cx| {
            wb.task_panes.performance.sheet = Some(sheet);
            cx.notify();
        });
        vcx.run_until_parked();
        assert!(labels().iter().any(|l| l == "D40, Remove fill color"));
        wb.update(vcx, |wb, cx| wb.clear_excess(&[sheet], cx));
        vcx.run_until_parked();
        let said = labels();
        assert!(
            said.iter()
                .any(|l| l == "Formatting was cleared from 1 cell.")
        );
        assert!(!said.iter().any(|l| l == "Optimize all"));
        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.undo()));
        vcx.run_until_parked();
        assert!(labels().iter().any(|l| l == "Optimize all"));
    }
}
