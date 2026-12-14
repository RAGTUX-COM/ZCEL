//! Data > Outline: Group and Ungroup (with Excel's question, rows or
//! columns, when cells rather than whole lines are selected), Show Detail
//! and Hide Detail, Auto Outline, Clear Outline, the group's Settings and
//! Ctrl+8, which shows or hides the outline bar (`outline_bar.rs`). The
//! grid does the work (`state/outline.rs`).

use gpui::{Context, Div, KeyBinding, Window, actions, div, prelude::*};
use zcel_core::Axis;

use super::data_tools::DataDialog;
use super::{Cancel, Confirm, Workbook, dialog};

actions!(
    zcel,
    [
        GroupLines,
        UngroupLines,
        ShowDetail,
        HideDetail,
        AutoOutline,
        ClearOutline,
        OutlineSettings,
        ToggleOutlineSymbols,
    ]
);

/// Excel's Group and Ungroup dialogs are 180 wide inside their frame,
/// its Settings 357.
const GROUP_W: f32 = 196.;
const SETTINGS_W: f32 = 374.;

/// Excel's question when cells are selected: group (or ungroup) their
/// rows, or their columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct GroupDialog {
    pub ungroup: bool,
    pub axis: Axis,
}

/// The Outline group's Settings: which side summary lines are on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SettingsDialog {
    pub below: bool,
    pub right: bool,
}

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    let ctx = Some(super::GRID_CONTEXT);
    vec![KeyBinding::new("ctrl-8", ToggleOutlineSymbols, ctx)]
}

impl Workbook {
    pub(super) fn on_outline_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &GroupLines, window, cx| {
            this.group_command(false, window, cx);
        }))
        .on_action(cx.listener(|this, _: &UngroupLines, window, cx| {
            this.group_command(true, window, cx);
        }))
        .on_action(cx.listener(|this, _: &ShowDetail, _, cx| {
            this.refusable(cx, |s| s.set_detail_shown(true));
        }))
        .on_action(cx.listener(|this, _: &HideDetail, _, cx| {
            this.refusable(cx, |s| s.set_detail_shown(false));
        }))
        .on_action(cx.listener(|this, _: &AutoOutline, _, cx| {
            this.refusable(cx, |s| s.auto_outline());
        }))
        .on_action(cx.listener(|this, _: &ClearOutline, _, cx| {
            this.refusable(cx, |s| s.clear_outline());
        }))
        .on_action(cx.listener(|this, _: &ToggleOutlineSymbols, _, cx| {
            this.update(cx, |s| s.toggle_outline_symbols());
        }))
        .on_action(cx.listener(|this, _: &OutlineSettings, window, cx| {
            let (below, right) = this.state.outline_summary_sides();
            let dialog = DataDialog::OutlineSettings(SettingsDialog { below, right });
            this.open_data_dialog(dialog, window, cx);
        }))
    }

    /// Group or Ungroup (Alt+Shift+Right and Left), where the active cell
    /// is in no PivotTable: whole rows or columns selected are grouped at
    /// once, and for a range of cells Excel's dialog asks which.
    pub(super) fn group_command(
        &mut self,
        ungroup: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_modal() {
            return;
        }
        if self.state.active_pivot().is_some() {
            if ungroup {
                self.ungroup_pivot_selection(cx);
            } else {
                self.group_pivot_selection(window, cx);
            }
            return;
        }
        match self.state.group_axis() {
            Some(axis) => self.group_lines(ungroup, axis, cx),
            None => {
                let dialog = DataDialog::Group(GroupDialog {
                    ungroup,
                    axis: Axis::Rows,
                });
                self.open_data_dialog(dialog, window, cx);
            }
        }
    }

    fn group_lines(&mut self, ungroup: bool, axis: Axis, cx: &mut Context<Self>) {
        let mut result = Ok(());
        self.apply(cx, |s| {
            result = if ungroup {
                s.ungroup_lines(axis)
            } else {
                s.group_lines(axis)
            };
        });
        if let Err(e) = result {
            self.notice = Some(super::document::Notice::error(e.to_string()));
        }
    }

    fn group_dialog(&mut self) -> Option<&mut GroupDialog> {
        match self.data_ui.dialog.as_mut()? {
            DataDialog::Group(d) => Some(d),
            _ => None,
        }
    }

    fn settings_dialog(&mut self) -> Option<&mut SettingsDialog> {
        match self.data_ui.dialog.as_mut()? {
            DataDialog::OutlineSettings(d) => Some(d),
            _ => None,
        }
    }

    fn confirm_group_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.group_dialog().map(|d| *d) else {
            return;
        };
        self.close_data_dialog(window, cx);
        self.group_lines(d.ungroup, d.axis, cx);
    }

    /// Excel's Group (or Ungroup) dialog: Rows or Columns, Rows chosen.
    pub(super) fn render_group_dialog(
        &self,
        d: GroupDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let title = if d.ungroup { "Ungroup" } else { "Group" };
        let pick = |axis: Axis| {
            move |this: &mut Workbook, _: &mut Window, cx: &mut Context<Workbook>| {
                if let Some(d) = this.group_dialog() {
                    d.axis = axis;
                }
                cx.notify();
            }
        };
        let choices = dialog::group(
            title,
            [
                dialog::choice("&Rows", d.axis == Axis::Rows, cx, pick(Axis::Rows)),
                dialog::choice("&Columns", d.axis == Axis::Cols, cx, pick(Axis::Cols)),
            ],
        )
        .flex_col()
        .items_start()
        .pl_2();
        let panel = dialog::panel(title, GROUP_W, self.bar_height() + 24., window, cx)
            .child(div().mt_1().child(title))
            .child(div().mt_1().child(choices))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_group_dialog),
                dialog::button("Cancel", cx, Self::close_data_dialog),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_group_dialog(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_data_dialog(window, cx);
            }));
        self.data_dialog_layer(panel, cx)
    }

    /// Applies the Settings dialog: the sides, and with `create` an Auto
    /// Outline after them, as its Create button does.
    fn confirm_outline_settings(
        &mut self,
        create: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self.settings_dialog().map(|d| *d) else {
            return;
        };
        self.close_data_dialog(window, cx);
        let mut result = Ok(());
        self.apply(cx, |s| {
            s.set_outline_summary_sides(d.below, d.right);
            if create {
                result = s.auto_outline();
            }
        });
        if let Err(e) = result {
            self.notice = Some(super::document::Notice::error(e.to_string()));
        }
    }

    /// Excel's Settings dialog of the Outline group. Automatic styles and
    /// Apply Styles, which zcel does not have, are shown as they cannot be
    /// used.
    pub(super) fn render_outline_settings(
        &self,
        d: SettingsDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let below = dialog::checkbox("Summary rows &below detail", d.below, cx, |this, _, cx| {
            if let Some(d) = this.settings_dialog() {
                d.below = !d.below;
            }
            cx.notify();
        });
        let right = dialog::checkbox(
            "Summary columns to &right of detail",
            d.right,
            cx,
            |this, _, cx| {
                if let Some(d) = this.settings_dialog() {
                    d.right = !d.right;
                }
                cx.notify();
            },
        );
        let panel = dialog::panel("Settings", SETTINGS_W, self.bar_height() + 24., window, cx)
            .child(div().mt_1().child("Direction"))
            .child(
                div()
                    .mt_1()
                    .pl_2()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_0p5()
                    .child(below)
                    .child(right)
                    .child(
                        div()
                            .mt_2()
                            .child(dialog::disabled_checkbox("&Automatic styles", false)),
                    ),
            )
            .child(dialog::buttons([
                dialog::button("&Create", cx, |this, window, cx| {
                    this.confirm_outline_settings(true, window, cx);
                }),
                dialog::disabled_button("Apply &Styles"),
                dialog::default_button("OK", cx, |this, window, cx| {
                    this.confirm_outline_settings(false, window, cx);
                }),
                dialog::button("Cancel", cx, Self::close_data_dialog),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_outline_settings(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_data_dialog(window, cx);
            }));
        self.data_dialog_layer(panel, cx)
    }
}

#[cfg(test)]
mod tests {
    use gpui::accesskit::Role;
    use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};
    use zcel_core::{Book, CellRef, PaneId};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn open(cx: &mut TestAppContext) -> (gpui::Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    /// Each grouped row as `row:level`, an `h` after the hidden ones.
    fn rows(wb: &Workbook) -> String {
        let s = &wb.state;
        (0..20)
            .filter_map(|row| {
                let level = s.book.outline_level(s.sheet(), Axis::Rows, row);
                let hidden = if s.is_row_hidden(row) { "h" } else { "" };
                (level > 0).then(|| format!("{}:{level}{hidden}", row + 1))
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn named(role: Role, label: &str) -> bool {
        seen::last_frame()
            .iter()
            .any(|a| a.role == role && a.label == label)
    }

    #[gpui::test]
    fn the_keys_group_whole_rows_and_ask_about_cells(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.select_rows(1, false);
                s.select_rows(3, true);
            })
        });
        vcx.simulate_keystrokes("alt-shift-right");
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| rows(wb)), "2:1 3:1 4:1");
        assert!(wb.read_with(vcx, |wb, _| wb.data_ui.dialog.is_none()));
        // With cells selected Excel asks, Rows chosen: Enter groups rows.
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| s.select(CellRef::new(2, 1), false))
        });
        vcx.simulate_keystrokes("alt-shift-right");
        vcx.run_until_parked();
        assert!(named(Role::Dialog, "Group"));
        let frame = seen::last_frame();
        let choice = |label: &str| {
            frame
                .iter()
                .find(|a| a.role == Role::RadioButton && a.label == label)
                .unwrap_or_else(|| panic!("no {label}"))
                .clone()
        };
        assert_eq!(choice("Rows").toggled, Some(gpui::Toggled::True));
        assert_eq!(choice("Rows").shortcut.as_deref(), Some("Alt+R"));
        assert_eq!(choice("Columns").shortcut.as_deref(), Some("Alt+C"));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| rows(wb)), "2:1 3:2 4:1");
        // Ungroup asks the same, and Columns there finds no group.
        vcx.simulate_keystrokes("alt-shift-left");
        vcx.run_until_parked();
        assert!(named(Role::Dialog, "Ungroup"));
        vcx.simulate_keystrokes("alt-c enter");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(wb.data_ui.dialog.is_none());
            assert_eq!(rows(wb), "2:1 3:2 4:1");
            assert!(wb.notice.is_some(), "it says there is no group");
        });
        vcx.simulate_keystrokes("alt-shift-left enter");
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| rows(wb)), "2:1 3:1 4:1");
        // Escape leaves things as they are.
        vcx.simulate_keystrokes("alt-shift-left escape");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(wb.data_ui.dialog.is_none());
            assert_eq!(rows(wb), "2:1 3:1 4:1");
        });
    }

    #[gpui::test]
    fn the_bar_takes_its_room_and_its_buttons_work(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let before = wb.read_with(vcx, |wb, _| (wb.grid_left(), wb.grid_top()));
        assert_eq!(before.0, 0.);
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.select_rows(1, false);
                s.select_rows(3, true);
                s.group_lines(Axis::Rows).unwrap();
                s.select_columns(1, false);
                s.group_lines(Axis::Cols).unwrap();
                s.select(CellRef::new(0, 0), false);
            })
        });
        vcx.run_until_parked();
        let (left, top) = wb.read_with(vcx, |wb, _| (wb.grid_left(), wb.grid_top()));
        // One level: two squares between two margins.
        let bar = wb.read_with(vcx, |wb, _| {
            let hairline = crate::workbook::styling::hairline();
            wb.state.outline_bar(Axis::Rows, hairline).unwrap()
        });
        let (cell, margin) = (bar.cell, bar.margin);
        assert_eq!(bar.levels, 2);
        assert_eq!(left, 2. * cell + 2. * margin);
        assert_eq!(top - before.1, left);
        for name in [
            "Row outline level 1",
            "Row outline level 2",
            "Column outline level 2",
            "Hide detail, row 5",
            "Hide detail, column C",
        ] {
            assert!(named(Role::Button, name), "{name}");
        }
        // A click in a cell lands on that cell, past the bars.
        let at = wb.read_with(vcx, |wb, _| {
            let (header_w, header_h) = wb.header_size();
            let x = left + header_w + wb.col_x(3) + wb.state.col_width(3) / 2.;
            let y = top + header_h + wb.row_y(6) + wb.state.row_height(6) / 2.;
            point(px(x), px(y))
        });
        vcx.simulate_click(at, Modifiers::none());
        vcx.run_until_parked();
        assert_eq!(
            wb.read_with(vcx, |wb, _| wb.state.active()),
            CellRef::new(6, 3)
        );
        // The minus beside row 5, in the first square of the rows' bar.
        let minus = wb.read_with(vcx, |wb, _| {
            let (_, header_h) = wb.header_size();
            let y = top + header_h + wb.row_y(4) + wb.state.row_height(4) / 2.;
            point(px(margin + cell / 2.), px(y))
        });
        vcx.simulate_click(minus, Modifiers::none());
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| rows(wb)), "2:1h 3:1h 4:1h");
        assert!(named(Role::Button, "Show detail, row 5"));
        assert_eq!(
            wb.read_with(vcx, |wb, _| wb.state.active()),
            CellRef::new(6, 3),
            "the selection stays"
        );
        // Numbered button 2 of the rows' bar, beside the corner header.
        let two = wb.read_with(vcx, |wb, _| {
            let (_, header_h) = wb.header_size();
            point(px(margin + cell * 1.5), px(top + header_h / 2.))
        });
        vcx.simulate_click(two, Modifiers::none());
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| rows(wb)), "2:1 3:1 4:1");
        // Ctrl+8 puts the bars away, and back.
        vcx.simulate_keystrokes("ctrl-8");
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| wb.grid_left()), 0.);
        assert!(!named(Role::Button, "Row outline level 1"));
        vcx.simulate_keystrokes("ctrl-8");
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| wb.grid_left()), left);
    }

    #[gpui::test]
    fn a_click_lands_in_the_right_pane_beside_the_bars(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.select_rows(1, false);
                s.select_rows(3, true);
                s.group_lines(Axis::Rows).unwrap();
                s.select_columns(1, false);
                s.group_lines(Axis::Cols).unwrap();
                s.select(CellRef::new(5, 3), false);
                s.split_view();
            })
        });
        vcx.run_until_parked();
        for (pane, target) in [
            (PaneId::BottomRight, CellRef::new(8, 5)),
            (PaneId::TopLeft, CellRef::new(2, 1)),
        ] {
            let at = wb.update(vcx, |wb, _| {
                let active = wb.state.active_pane();
                wb.state.enter_pane(pane);
                let b = wb.state.pane_bounds(pane);
                let (header_w, header_h) = wb.header_size();
                let x = wb.grid_left()
                    + b.left
                    + header_w
                    + wb.col_x(target.col)
                    + wb.state.col_width(target.col) / 2.;
                let y = b.top
                    + wb.grid_top()
                    + header_h
                    + wb.row_y(target.row)
                    + wb.state.row_height(target.row) / 2.;
                wb.state.enter_pane(active);
                point(px(x), px(y))
            });
            vcx.simulate_click(at, Modifiers::none());
            vcx.run_until_parked();
            assert_eq!(
                wb.read_with(vcx, |wb, _| wb.state.active()),
                target,
                "{pane:?}"
            );
        }
        // Both bands of rows have their marks: the group's button shows
        // once, in the band its summary row is in.
        let buttons = seen::last_frame()
            .iter()
            .filter(|a| a.role == Role::Button && a.label == "Hide detail, row 5")
            .count();
        assert_eq!(buttons, 1);
    }

    #[gpui::test]
    fn the_settings_move_the_summary_rows(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(OutlineSettings);
        vcx.run_until_parked();
        assert!(named(Role::Dialog, "Settings"));
        let frame = seen::last_frame();
        let below = frame
            .iter()
            .find(|a| a.role == Role::CheckBox && a.label == "Summary rows below detail")
            .unwrap();
        assert_eq!(below.toggled, Some(gpui::Toggled::True));
        assert_eq!(below.shortcut.as_deref(), Some("Alt+B"));
        assert!(
            frame.iter().any(
                |a| a.role == Role::CheckBox && a.label == "Summary columns to right of detail"
            )
        );
        vcx.simulate_keystrokes("alt-b enter");
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| {
            assert!(wb.data_ui.dialog.is_none());
            assert_eq!(wb.state.outline_summary_sides(), (false, true));
            wb.apply(cx, |s| {
                s.undo();
            });
            assert_eq!(wb.state.outline_summary_sides(), (true, true));
        });
    }
}
