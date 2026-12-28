//! F4 and Ctrl+Y: Redo after an Undo, else the last command again on what
//! is selected now (`state/repeat.rs`). While a formula is typed F4 turns
//! a reference's `$` as before (`formula_aids.rs`).

use gpui::{Context, Div, InteractiveElement, KeyBinding, Window, actions};

use super::{GRID_CONTEXT, Workbook, commands};
use crate::state::{Again, GridState};

actions!(zcel, [RepeatLast]);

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
        if self.is_modal() {
            return;
        }
        if self.state.can_redo() || self.state.editor().is_some() {
            self.update(cx, GridState::redo);
            return;
        }
        if self.state.selected_drawing().is_some() {
            return;
        }
        // These two are commands of their own and never one of several.
        match self.state.to_repeat() {
            [Again::FitColumns] => self.update(cx, |s| commands::fit_columns(s, window)),
            [Again::Paste(special)] => {
                let special = *special;
                self.paste_with(special, cx);
            }
            [] => {}
            _ => self.update(cx, GridState::repeat_on_grid),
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
