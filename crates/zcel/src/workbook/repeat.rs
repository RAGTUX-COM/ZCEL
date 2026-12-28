//! F4 and Ctrl+Y: Redo after an Undo, else the last command again on what
//! is selected now (`state/repeat.rs`). While a formula is typed F4 turns
//! a reference's `$` as before (`formula_aids.rs`).

use gpui::{Context, Div, InteractiveElement, KeyBinding, Window, actions};

use super::document::Notice;
use super::{Drag, GRID_CONTEXT, Workbook, clipboard, commands, merges};
use crate::state::{Again, GridState};

actions!(zcel, [RepeatLast]);

/// Said instead of pasting again when something else was copied since.
const CLIPBOARD_CHANGED: &str = "What was pasted is no longer on the clipboard.";

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("f4", RepeatLast, Some(GRID_CONTEXT)),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-y"
            } else {
                "ctrl-y"
            },
            RepeatLast,
            Some(GRID_CONTEXT),
        ),
    ]
}

impl Workbook {
    pub(super) fn on_repeat(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &RepeatLast, window, cx| {
            this.redo_or_repeat(window, cx);
        }))
    }

    pub(super) fn redo_or_repeat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Not while the edge of a heading is held: its size is no step yet.
        if self.is_held() || matches!(self.drag, Drag::Resize { .. }) {
            return;
        }
        if self.state.can_redo() || self.state.editor().is_some() {
            self.update_at_once(cx, GridState::redo);
            return;
        }
        // Only what was undone comes back while a calculation is under way.
        if self.is_calculating() {
            return;
        }
        if self.state.selected_drawing().is_some() {
            return;
        }
        // These two are commands of their own and never one of several.
        match self.state.to_repeat() {
            [Again::FitColumns] => self.update(cx, |s| commands::fit_columns(s, window)),
            [Again::Paste(special, held)] => {
                let special = *special;
                let now = cx.read_from_clipboard();
                if *held == clipboard::mark_of(now.as_ref()) {
                    self.paste_with(special, cx);
                } else {
                    self.notice = Some(Notice::info(CLIPBOARD_CHANGED));
                    cx.notify();
                }
            }
            [] => {}
            _ => {
                let mut discarded = 0;
                self.update_in_a_moment(cx, |s| discarded = s.repeat_on_grid());
                if discarded > 0 {
                    self.notice = merges::merge_notice(Ok(discarded));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext, px};
    use zcel_core::{Axis, CellRef, HAlign};

    use super::*;
    use crate::state::MergeKind;
    use crate::workbook::{key_bindings, primary};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = zcel_core::Book::new();
        let sheet = book.first_sheet();
        for (cell, input) in [
            ("A1", "7"),
            ("B2", "0.5"),
            ("B3", "3"),
            ("B5", "9"),
            ("E9", "x"),
        ] {
            book.set_input(sheet, at(cell), input).unwrap();
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.simulate_resize(gpui::size(px(1200.), px(800.)));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn press(vcx: &mut VisualTestContext, keys: &str) {
        vcx.simulate_keystrokes(keys);
        vcx.run_until_parked();
    }

    /// Selects a range by going there: no step of its own.
    fn go(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, range: &str) {
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| s.go_to_reference(range).unwrap());
        });
        vcx.run_until_parked();
    }

    /// Runs `f` as a command of the window.
    fn run(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, f: impl FnOnce(&mut GridState)) {
        wb.update(vcx, |wb, cx| wb.update(cx, f));
        vcx.run_until_parked();
    }

    fn see<R>(
        wb: &Entity<Workbook>,
        vcx: &mut VisualTestContext,
        f: impl FnOnce(&GridState) -> R,
    ) -> R {
        wb.read_with(vcx, |wb, _| f(&wb.state))
    }

    #[gpui::test]
    fn bold_repeats_as_bold_and_not_as_its_opposite(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        go(&wb, vcx, "B2");
        press(vcx, primary("b"));
        press(vcx, "right right f4");
        let bold =
            |vcx: &mut VisualTestContext, cell: &str| see(&wb, vcx, |s| s.style_at(at(cell)).bold);
        assert!(bold(vcx, "D2"));
        // On a cell that is bold already it stays so.
        press(vcx, "f4");
        assert!(bold(vcx, "D2"));
        go(&wb, vcx, "A9,C9:D9");
        press(vcx, primary("y"));
        assert!(bold(vcx, "A9") && bold(vcx, "D9") && !bold(vcx, "B9"));
        // Undone it is one step, and then the keys redo.
        press(vcx, primary("z"));
        assert!(!bold(vcx, "A9") && !bold(vcx, "D9"));
        go(&wb, vcx, "F1");
        press(vcx, "f4");
        assert!(bold(vcx, "D9"), "redone");
        assert!(!bold(vcx, "F1"), "and not repeated");
        go(&wb, vcx, "F1");
        press(vcx, "f4");
        assert!(bold(vcx, "F1"), "nothing left to redo");
    }

    /// Every kind of command that repeats, as Excel's Repeat did
    /// (`tools/oracle/windows/repeat.ps1`): run at one place, repeated at
    /// another, and one undo takes the repetition back.
    #[gpui::test]
    fn every_repeatable_command_repeats(cx: &mut TestAppContext) {
        type Command = fn(&mut GridState);
        type Seen = fn(&GridState) -> bool;
        let cases: &[(&str, &str, Command, &str, Seen)] = &[
            (
                "percent",
                "B2",
                |s| s.set_number_format(zcel_core::NumberFormat::new("0%")),
                "E8",
                |s| s.format_at(at("E8")).is_some_and(|f| f.code() == "0%"),
            ),
            (
                "decimals: the format they gave, not one more",
                "B2",
                |s| s.change_decimals(1),
                "E8",
                |s| s.format_at(at("E8")).is_some_and(|f| f.code() == "0.00"),
            ),
            (
                "centre",
                "B2",
                |s| s.align(HAlign::Center),
                "E8",
                |s| s.style_at(at("E8")).h_align == HAlign::Center,
            ),
            (
                "indent",
                "B2",
                |s| s.change_indent(1),
                "E8",
                |s| s.style_at(at("E8")).indent == 1,
            ),
            (
                "borders",
                "B2",
                |s| s.set_outside_borders(zcel_core::Border::thin()),
                "E8",
                |s| s.style_at(at("E8")).borders != zcel_core::Borders::default(),
            ),
            (
                "merge",
                "B7:C7",
                |s| {
                    s.merge_cells(MergeKind::Center).unwrap();
                },
                "E8:F8",
                |s| s.merge_at(at("F8")).is_some(),
            ),
            (
                "insert rows",
                "B7",
                |s| s.insert_lines(Axis::Rows).unwrap(),
                "B4",
                |s| s.input(at("B6")).is_some(),
            ),
            (
                "insert columns",
                "F1",
                |s| s.insert_lines(Axis::Cols).unwrap(),
                "A1",
                |s| s.input(at("C2")).is_some(),
            ),
            (
                "delete rows",
                "A7",
                |s| s.delete_lines(Axis::Rows).unwrap(),
                "A4",
                |s| s.input(at("B4")).is_some(),
            ),
            (
                "delete columns",
                "G1",
                |s| s.delete_lines(Axis::Cols).unwrap(),
                "A1",
                |s| s.input(at("A2")).is_some(),
            ),
            (
                "insert cells",
                "F1",
                |s| s.shift_cells(true, Axis::Rows).unwrap(),
                "B5",
                |s| s.input(at("B6")).is_some() && s.input(at("E9")).is_some(),
            ),
            (
                "hide rows",
                "A7",
                |s| s.hide_lines(Axis::Rows).unwrap(),
                "A12",
                |s| s.is_row_hidden(11),
            ),
            (
                "row height",
                "A7",
                |s| s.set_selected_row_points(33.),
                "A12",
                |s| s.book.row_points(s.sheet(), 11) == 33.,
            ),
            (
                "column width",
                "F1",
                |s| s.set_selected_col_chars(20.),
                "H1",
                |s| s.size_tip(Axis::Cols, 7) == s.size_tip(Axis::Cols, 5),
            ),
            (
                "fill down",
                "A1:A2",
                |s| s.try_fill_down().unwrap(),
                "B5:B6",
                |s| s.input(at("B6")).as_deref() == Some("9"),
            ),
            (
                "clear contents",
                "A1",
                GridState::clear_contents,
                "B5",
                |s| s.input(at("B5")).is_none(),
            ),
            ("the Delete key", "A1", GridState::delete, "B5", |s| {
                s.input(at("B5")).is_none()
            }),
            ("new sheet", "A1", GridState::add_sheet, "A1", |s| {
                s.book.sheet_ids().len() == 3
            }),
            (
                "group rows",
                "A7",
                |s| s.group_lines(Axis::Rows).unwrap(),
                "A12:A13",
                |s| {
                    let level = |row| s.book.outline_level(s.sheet(), Axis::Rows, row);
                    (level(11), level(12)) == (1, 1)
                },
            ),
            (
                "cell style",
                "B2",
                |s| {
                    let good = s.book.named_style("Good").unwrap();
                    s.apply_cell_style(Some(&good));
                },
                "E8",
                |s| s.style_at(at("E8")).fill.is_some(),
            ),
            (
                "fill right",
                "A1:B1",
                |s| s.try_fill_right().unwrap(),
                "B5:D5",
                |s| s.input(at("D5")).as_deref() == Some("9"),
            ),
            (
                "fill up",
                "A1:A2",
                |s| s.try_fill_up().unwrap(),
                "E8:E9",
                |s| s.input(at("E8")).as_deref() == Some("x"),
            ),
            (
                "fill left",
                "F8:G8",
                |s| {
                    s.set_cell(at("G8"), "1").unwrap();
                    s.try_fill_left().unwrap();
                },
                "D9:E9",
                |s| s.input(at("D9")).as_deref() == Some("x"),
            ),
            (
                "series",
                "A1:A3",
                |s| {
                    s.try_fill_series(crate::state::SeriesRequest {
                        rows: false,
                        kind: Some(zcel_core::series::SeriesKind::Linear),
                        step: 2.,
                        stop: None,
                        trend: false,
                    })
                    .unwrap();
                },
                "B5:B7",
                |s| s.input(at("B7")).as_deref() == Some("13"),
            ),
            ("clear all", "A1", GridState::clear_all, "B5", |s| {
                s.input(at("B5")).is_none()
            }),
        ];
        for (name, from, command, to, seen) in cases {
            let (wb, vcx) = open(cx);
            go(&wb, vcx, from);
            run(&wb, vcx, command);
            go(&wb, vcx, to);
            assert!(!see(&wb, vcx, seen), "{name}: too soon");
            press(vcx, "f4");
            assert!(see(&wb, vcx, seen), "{name}");
            press(vcx, primary("z"));
            assert!(!see(&wb, vcx, seen), "{name}: one step");
        }
    }

    /// Those that take something back, where there is something of it at
    /// both places.
    #[gpui::test]
    fn commands_that_take_something_back_repeat(cx: &mut TestAppContext) {
        type Command = fn(&mut GridState);
        type Seen = fn(&GridState) -> bool;
        let cases: &[(&str, Command, Command, Seen)] = &[
            (
                "clear formats",
                |s| s.align(HAlign::Center),
                GridState::clear_formatting,
                |s| s.style_at(at("E9")).h_align != HAlign::Center,
            ),
            (
                "ungroup",
                |s| s.group_lines(Axis::Rows).unwrap(),
                |s| s.ungroup_lines(Axis::Rows).unwrap(),
                |s| s.book.outline_level(s.sheet(), Axis::Rows, 8) == 0,
            ),
            (
                "unmerge",
                |s| {
                    s.merge_cells(MergeKind::Merge).unwrap();
                },
                GridState::unmerge_cells,
                |s| s.merge_at(at("E9")).is_none(),
            ),
            (
                "unhide",
                |s| s.hide_lines(Axis::Rows).unwrap(),
                |s| s.unhide_lines(Axis::Rows),
                |s| !s.is_row_hidden(8),
            ),
            (
                "fit rows",
                |s| s.set_selected_row_points(50.),
                GridState::fit_selected_rows,
                |s| s.book.row_points(s.sheet(), 8) < 50.,
            ),
        ];
        for (name, first, command, seen) in cases {
            let (wb, vcx) = open(cx);
            for range in ["A12:B13", "E9:F10"] {
                go(&wb, vcx, range);
                run(&wb, vcx, first);
            }
            go(&wb, vcx, "A12:B13");
            run(&wb, vcx, command);
            go(&wb, vcx, "E9:F10");
            assert!(!see(&wb, vcx, seen), "{name}: too soon");
            press(vcx, "f4");
            assert!(see(&wb, vcx, seen), "{name}");
            press(vcx, primary("z"));
            assert!(!see(&wb, vcx, seen), "{name}: one step");
        }
    }

    #[gpui::test]
    fn a_tab_colour_repeats_on_another_sheet(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        run(&wb, vcx, GridState::add_sheet);
        let red = zcel_core::Color::rgb(0xFF0000);
        run(&wb, vcx, |s| s.set_tab_color(Some(red)));
        run(&wb, vcx, |s| s.cycle_sheet(1));
        let colour = |s: &GridState| s.book.tab_color(s.sheet());
        assert_eq!(see(&wb, vcx, colour), None);
        press(vcx, "f4");
        assert_eq!(see(&wb, vcx, colour), Some(red));
        press(vcx, primary("z"));
        assert_eq!(see(&wb, vcx, colour), None);
    }

    /// Read off Excel (`tools/oracle/windows/repeat.ps1`): rows deleted and
    /// a column selected, it is the column that goes. Every row would.
    #[gpui::test]
    fn lines_repeat_as_the_lines_or_cells_selected_now(cx: &mut TestAppContext) {
        let inputs = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
            let held = |s: &GridState, c: &str| s.input(at(c)).map(|i| i.into_owned());
            see(wb, vcx, |s| {
                ["A1", "B2", "B3", "B5", "E9"].map(|c| held(s, c).unwrap_or_default())
            })
        };
        let all = ["7", "0.5", "3", "9", "x"].map(str::to_owned);
        let delete = |wb: &mut Workbook, cx: &mut Context<Workbook>| wb.edit_lines(false, None, cx);
        let rows = |wb: &mut Workbook, cx: &mut Context<Workbook>| {
            wb.edit_lines(false, Some(Axis::Rows), cx);
        };
        type Command = fn(&mut Workbook, &mut Context<Workbook>);
        let cases: [(&str, Command, &str, [&str; 5]); 7] = [
            ("7:7", delete, "C:C", ["7", "0.5", "3", "9", ""]),
            ("7:7", rows, "C:C", ["7", "0.5", "3", "9", ""]),
            // The cells below move up, and the rest of the row stays.
            ("7:7", delete, "B4", ["7", "0.5", "3", "", "x"]),
            ("H:H", delete, "4:4", ["7", "0.5", "3", "", ""]),
            ("H:H", delete, "A2", ["7", "", "3", "9", "x"]),
            ("B7", rows, "B4", ["7", "0.5", "3", "", ""]),
            // Refused, as in Excel.
            ("7:7", delete, "B3,E:E", ["7", "0.5", "3", "9", "x"]),
        ];
        for (from, command, to, left) in cases {
            let (wb, vcx) = open(cx);
            go(&wb, vcx, from);
            wb.update(vcx, command);
            go(&wb, vcx, to);
            assert_eq!(
                inputs(&wb, vcx),
                all.clone().map(|v| match from {
                    // Deleted below what is there but the last.
                    "7:7" | "B7" if v == "x" => String::new(),
                    _ => v,
                })
            );
            press(vcx, "f4");
            let now = inputs(&wb, vcx);
            let left = left.map(str::to_owned);
            assert_eq!(now[..4], left[..4], "{from} then {to}");
            let undo = see(&wb, vcx, GridState::can_undo);
            assert!(undo);
        }
    }

    #[gpui::test]
    fn no_part_of_a_command_repeats_by_itself(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let sheets = |s: &GridState| s.book.sheet_ids().len();
        run(&wb, vcx, |s| s.set_cell(at("B1"), "Units").unwrap());
        go(&wb, vcx, "B1:B3");
        run(&wb, vcx, |s| {
            s.create_pivot_table("Sheet1!B1:B3", None).unwrap()
        });
        let now = see(&wb, vcx, sheets);
        press(vcx, "f4");
        assert_eq!(see(&wb, vcx, sheets), now, "a PivotTable is no new sheet");
        // A table without headings moves the cells down for them.
        let (wb, vcx) = open(cx);
        go(&wb, vcx, "B2:B3");
        run(&wb, vcx, |s| s.insert_table(s.selection(), false).unwrap());
        go(&wb, vcx, "E9");
        press(vcx, "f4");
        assert!(see(&wb, vcx, |s| s.input(at("E9")).is_some()));
        // Nor is what was done before it repeated.
        let (wb, vcx) = open(cx);
        go(&wb, vcx, "B2");
        press(vcx, primary("b"));
        run(&wb, vcx, |s| {
            s.select_columns(5, false);
            s.select_columns(6, true);
            let before = s.col_width_setting(5);
            s.set_col_width(5, 120.);
            s.end_col_resize(5, before);
        });
        go(&wb, vcx, "E9");
        press(vcx, "f4");
        assert!(see(&wb, vcx, |s| !s.style_at(at("E9")).bold
            && s.col_width(4) < 100.));
    }

    #[gpui::test]
    fn a_paste_does_not_put_in_what_was_copied_since(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let held = |s: &GridState, c: &str| s.input(at(c)).map(|i| i.into_owned());
        go(&wb, vcx, "B2");
        press(vcx, primary("c"));
        go(&wb, vcx, "D4");
        press(vcx, primary("v"));
        // Copied in another program (the test's own clipboard).
        vcx.write_to_clipboard(gpui::ClipboardItem::new_string("a secret".to_owned()));
        go(&wb, vcx, "D6");
        press(vcx, "f4");
        assert_eq!(see(&wb, vcx, |s| held(s, "D6")), None);
        assert!(wb.read_with(vcx, |wb, _| wb.notice.is_some()));
        // Pasted itself it is what repeats.
        press(vcx, primary("v"));
        go(&wb, vcx, "D8");
        press(vcx, "f4");
        assert_eq!(
            see(&wb, vcx, |s| held(s, "D8")).as_deref(),
            Some("a secret")
        );
        press(vcx, primary("z"));
        assert_eq!(see(&wb, vcx, |s| held(s, "D8")), None, "one step");
    }

    #[gpui::test]
    fn a_merge_repeated_says_what_it_discarded(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        go(&wb, vcx, "G1:H1");
        run(&wb, vcx, |s| {
            s.merge_cells(MergeKind::Center).unwrap();
        });
        go(&wb, vcx, "B2:B5");
        press(vcx, "f4");
        assert!(see(&wb, vcx, |s| s.input(at("B5")).is_none()));
        assert!(wb.read_with(vcx, |wb, _| wb.notice.is_some()));
        press(vcx, primary("z"));
        assert!(see(&wb, vcx, |s| s.input(at("B5")).is_some()));
    }

    #[gpui::test]
    fn a_repeat_is_refused_where_the_command_is(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        go(&wb, vcx, "A7");
        run(&wb, vcx, |s| s.group_lines(Axis::Rows).unwrap());
        run(&wb, vcx, |s| {
            s.add_sheet();
            s.group_all_sheets();
        });
        // A new sheet is the last command now: group again, on one.
        run(&wb, vcx, |s| {
            s.ungroup_sheets();
            s.group_lines(Axis::Rows).unwrap();
            s.group_all_sheets();
        });
        go(&wb, vcx, "A12");
        let steps = see(&wb, vcx, GridState::steps_made);
        press(vcx, "f4");
        assert_eq!(see(&wb, vcx, GridState::steps_made), steps);
        assert!(wb.read_with(vcx, |wb, _| wb.notice.is_some()));
        // On a protected sheet nothing is formatted.
        run(&wb, vcx, |s| {
            s.ungroup_sheets();
            s.protect_sheet(zcel_core::SheetProtection::default(), "");
            s.cycle_sheet(1);
        });
        press(vcx, primary("b"));
        run(&wb, vcx, |s| s.cycle_sheet(1));
        go(&wb, vcx, "E8");
        press(vcx, "f4");
        assert!(!see(&wb, vcx, |s| s.style_at(at("E8")).bold));
        assert!(wb.read_with(vcx, |wb, _| wb.notice.is_some()));
    }

    #[gpui::test]
    fn cells_are_inserted_on_every_sheet_of_a_group(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        run(&wb, vcx, |s| {
            s.add_sheet();
            s.group_all_sheets();
            s.set_cell(at("B2"), "1").unwrap();
        });
        run(&wb, vcx, |s| s.cycle_sheet(1));
        run(&wb, vcx, GridState::group_all_sheets);
        go(&wb, vcx, "B1");
        run(&wb, vcx, |s| s.shift_cells(true, Axis::Rows).unwrap());
        let moved = |s: &GridState, cell: &str| {
            let sheets = s.book.sheet_ids();
            sheets
                .iter()
                .all(|id| s.book.input(*id, at(cell)).is_some())
        };
        assert!(see(&wb, vcx, |s| moved(s, "B3") && !moved(s, "B2")));
        press(vcx, primary("z"));
        assert!(
            see(&wb, vcx, |s| moved(s, "B2") && !moved(s, "B3")),
            "one step"
        );
    }

    #[test]
    fn another_window_on_the_book_repeats_the_last_command_of_either() {
        let mut one = GridState::new(zcel_core::Book::new());
        let mut two = one.new_view();
        one.align(HAlign::Center);
        two.adopt(one.document());
        two.select(at("C3"), false);
        two.repeat_on_grid();
        assert_eq!(two.style_at(at("C3")).h_align, HAlign::Center);
        // Typed in the second, there is nothing to repeat in the first.
        two.type_text("1");
        two.confirm(true);
        one.adopt(two.document());
        assert!(one.to_repeat().is_empty());
    }

    #[gpui::test]
    fn autofit_and_paste_repeat_in_the_window(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        go(&wb, vcx, "B2");
        // The test's own clipboard, not the system's.
        press(vcx, primary("c"));
        go(&wb, vcx, "D4");
        press(vcx, primary("v"));
        go(&wb, vcx, "D6");
        press(vcx, "f4");
        assert_eq!(
            see(&wb, vcx, |s| s.input(at("D6")).map(|i| i.into_owned())).as_deref(),
            Some("0.5")
        );
        go(&wb, vcx, "E9");
        vcx.dispatch_action(commands::AutoFitColumnWidth);
        let was = see(&wb, vcx, |s| s.col_width(1));
        go(&wb, vcx, "B2");
        press(vcx, "f4");
        assert!(see(&wb, vcx, |s| s.col_width(1)) < was);
    }

    #[gpui::test]
    fn cells_cut_and_drawings_are_not_repeated(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        go(&wb, vcx, "B2");
        press(vcx, primary("x"));
        go(&wb, vcx, "D4");
        press(vcx, primary("v"));
        go(&wb, vcx, "D6");
        press(vcx, "f4");
        assert!(see(&wb, vcx, |s| s.input(at("D6")).is_none()));
        // A chart deleted by the Delete key empties no cells after it.
        go(&wb, vcx, "A1");
        run(&wb, vcx, |s| {
            let choice = zcel_core::chart::ChartType::Column;
            s.insert_chart(choice).unwrap();
        });
        assert!(see(&wb, vcx, |s| s.selected_drawing().is_some()));
        press(vcx, "delete");
        assert!(see(&wb, vcx, |s| s.selected_drawing().is_none()));
        go(&wb, vcx, "A1");
        press(vcx, "f4");
        assert!(see(&wb, vcx, |s| s.input(at("A1")).is_some()));
    }

    #[gpui::test]
    fn what_one_dialog_did_repeats_together(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        go(&wb, vcx, "B2");
        run(&wb, vcx, |s| {
            s.align(HAlign::Center);
            s.set_number_format(zcel_core::NumberFormat::new("0%"));
        });
        go(&wb, vcx, "E8");
        press(vcx, "f4");
        let both = |s: &GridState| {
            (
                s.style_at(at("E8")).h_align == HAlign::Center,
                s.format_at(at("E8")).is_some_and(|f| f.code() == "0%"),
            )
        };
        assert_eq!(see(&wb, vcx, both), (true, true));
        press(vcx, primary("z"));
        assert_eq!(see(&wb, vcx, both), (false, false));
        // A refusal is said, and changes nothing.
        go(&wb, vcx, "A1:A2");
        run(&wb, vcx, |s| s.delete_lines(Axis::Rows).unwrap());
        let steps = see(&wb, vcx, GridState::steps_made);
        go(&wb, vcx, "A3,A3:A4");
        press(vcx, "f4");
        assert_eq!(see(&wb, vcx, GridState::steps_made), steps);
        assert!(wb.read_with(vcx, |wb, _| wb.notice.is_some()));
    }

    #[gpui::test]
    fn what_cannot_be_repeated_leaves_nothing(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        // Nothing was done yet.
        press(vcx, "f4");
        assert!(!see(&wb, vcx, GridState::can_undo));
        go(&wb, vcx, "B2");
        press(vcx, primary("i"));
        // A name defined is no command to repeat.
        run(&wb, vcx, |s| s.define_name("Rate", None, "2").unwrap());
        go(&wb, vcx, "E8");
        let steps = see(&wb, vcx, GridState::steps_made);
        press(vcx, "f4");
        assert_eq!(see(&wb, vcx, GridState::steps_made), steps);
        // Refused, a command is not kept in the place of the last one.
        press(vcx, primary("i"));
        go(&wb, vcx, "D1");
        press(vcx, "f4");
        assert!(see(&wb, vcx, |s| s.style_at(at("D1")).italic));
    }

    #[gpui::test]
    fn f4_in_an_entry_still_turns_the_dollars(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        go(&wb, vcx, "B2");
        press(vcx, primary("b"));
        go(&wb, vcx, "E1");
        vcx.simulate_input("=A1");
        press(vcx, "f4");
        let typed = see(&wb, vcx, |s| s.editor().map(|e| e.buffer.text().to_owned()));
        assert_eq!(typed.as_deref(), Some("=$A$1"));
        press(vcx, "escape");
        assert!(!see(&wb, vcx, |s| s.style_at(at("E1")).bold));
    }
}
