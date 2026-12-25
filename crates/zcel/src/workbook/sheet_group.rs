//! Sheets grouped from the window: the tabs' Select All Sheets and
//! Ungroup Sheets, and Home > Fill > Across Worksheets with Excel's
//! dialog of three choices. What a group is and does is in
//! `state/group.rs`; the tabs group by Ctrl+click and Shift+click
//! (`tabs.rs`) and the title bar says "Group" (`title_bar.rs`).

use gpui::{Context, Div, Stateful, Window, actions, prelude::*};

use super::dialog_field::framed;
use super::document::Notice;
use super::forms::Form;
use super::{Cancel, Confirm, Workbook, dialog};
use crate::state::FillAcross;

actions!(
    zcel,
    [
        SelectAllSheets,
        UngroupSheets,
        FillAcrossWorksheets,
        GroupNextSheet,
        GroupPreviousSheet,
    ]
);

pub(super) fn key_bindings(ctx: Option<&str>) -> [gpui::KeyBinding; 2] {
    [
        gpui::KeyBinding::new("ctrl-shift-pagedown", GroupNextSheet, ctx),
        gpui::KeyBinding::new("ctrl-shift-pageup", GroupPreviousSheet, ctx),
    ]
}

/// What the title bar and the window's title add to the book's name
/// while sheets are grouped, as Excel 365 words it ("Book1  -  Group").
pub(super) const GROUP_TITLE: &str = "  -  Group";

const FILL_ACROSS_W: f32 = 220.;

/// What is said of a command Excel greys while sheets are grouped, when
/// a shortcut or a menu asks for it all the same.
pub(super) const NOT_IN_GROUP: &str =
    "This command is not available while sheets are grouped. Ungroup the sheets first.";

thread_local! {
    /// One action of each kind refused in a group
    /// (`ribbon::group_off`), worked out once.
    static REFUSED: Vec<Box<dyn gpui::Action>> = crate::ribbon::group_off::refused_in_group(
        vec![
            Box::new(super::ribbon_actions::FillJustify),
            // What Protect Sheet is on a protected sheet.
            Box::new(super::ribbon_actions::UnprotectSheet),
            // The cell menu's own commands on a PivotTable's label.
            Box::new(super::pivot_sort::PivotFieldCommand {
                command: super::pivot_sort::FieldCommand::Clear,
            }),
            Box::new(super::pivot_drill::PivotShowTo { field: 0 }),
            // Insert and Remove Page Break stay on.
            Box::new(super::print::ResetPageBreaks),
        ],
    );
}

impl Workbook {
    /// Keeps the commands Excel greys in a group from running while
    /// sheets are grouped, whatever asks for them: the ribbon shows them
    /// disabled, and their shortcuts and menu items are answered with a
    /// notice. Put on the root before its other handlers, which an
    /// action reaches only when this lets it by.
    pub(super) fn group_refusals(mut root: Div, cx: &mut Context<Self>) -> Div {
        let this = cx.weak_entity();
        REFUSED.with(|refused| {
            for action in refused {
                let this = this.clone();
                root.interactivity()
                    .on_boxed_action(action.as_ref(), move |_, _, cx| {
                        let refused = this.update(cx, |wb, cx| {
                            let grouped = wb.state.is_grouped();
                            if grouped {
                                wb.notice = Some(Notice::error(NOT_IN_GROUP));
                                cx.notify();
                            }
                            grouped
                        });
                        if !refused.unwrap_or(false) {
                            cx.propagate();
                        }
                    });
            }
        });
        root
    }

    pub(super) fn group_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &SelectAllSheets, _, cx| {
            this.update(cx, |s| s.group_all_sheets());
        }))
        .on_action(cx.listener(|this, _: &UngroupSheets, _, cx| {
            this.update(cx, |s| s.ungroup_sheets());
        }))
        .on_action(cx.listener(|this, _: &GroupNextSheet, _, cx| {
            this.update(cx, |s| s.group_toward(1));
        }))
        .on_action(cx.listener(|this, _: &GroupPreviousSheet, _, cx| {
            this.update(cx, |s| s.group_toward(-1));
        }))
        .on_action(cx.listener(|this, _: &FillAcrossWorksheets, window, cx| {
            if this.is_modal() || !this.state.is_grouped() {
                return;
            }
            this.open_form(Form::FillAcross(FillAcross::All), window, cx);
        }))
    }

    fn apply_fill_across(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::FillAcross(what)) = &self.forms.dialog else {
            return;
        };
        let what = *what;
        self.close_form(window, cx);
        self.update(cx, |s| {
            s.fill_across_sheets(what);
        });
    }

    pub(super) fn fill_across_panel(
        &self,
        chosen: FillAcross,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let choices = [
            ("&All", FillAcross::All),
            ("&Contents", FillAcross::Contents),
            ("&Formats", FillAcross::Formats),
        ]
        .map(|(label, what)| {
            dialog::choice(label, chosen == what, cx, move |this, _, cx| {
                if let Some(Form::FillAcross(chosen)) = &mut this.forms.dialog {
                    *chosen = what;
                    cx.notify();
                }
            })
        });
        let choices = dialog::group("Fill", choices)
            .flex_col()
            .items_start()
            .gap_0p5();
        self.form_panel("Fill Across Worksheets", FILL_ACROSS_W, window, cx)
            .child(framed("Fill", choices))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_fill_across),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.apply_fill_across(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use gpui::accesskit::{Role, Toggled};
    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.add_sheet();
                s.add_sheet();
                let first = s.book.sheet_ids()[0];
                s.switch_sheet(first);
            });
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn tab(name: &str) -> crate::workbook::a11y_shell::Access {
        seen::last_frame()
            .into_iter()
            .find(|a| a.role == Role::Tab && a.label == name)
            .unwrap_or_else(|| panic!("no tab {name}"))
    }

    #[gpui::test]
    fn tabs_group_by_ctrl_and_shift_click_and_the_title_says_so(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let click = |vcx: &mut VisualTestContext, index: usize, modifiers: Modifiers| {
            let tab = vcx.debug_bounds(format!("sheet-tab-{index}").leak());
            vcx.simulate_click(tab.expect("the tab is drawn").center(), modifiers);
            vcx.run_until_parked();
        };
        let grouped = |vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let book = &wb.state.book;
                let sheets = wb.state.grouped_sheets();
                let names = sheets.iter().map(|s| book.sheet_name(*s).to_owned());
                names.collect::<Vec<_>>()
            })
        };
        assert!(!wb.read_with(vcx, |wb, _| wb.window_title().contains("Group")));
        click(vcx, 2, Modifiers::control());
        assert_eq!(grouped(vcx), ["Sheet1", "Sheet3"]);
        assert_eq!(tab("Sheet3").selected, Some(true));
        assert_eq!(tab("Sheet2").selected, Some(false));
        let title = wb.read_with(vcx, |wb, _| wb.window_title());
        assert!(title.starts_with("Untitled  -  Group"), "{title}");
        click(vcx, 1, Modifiers::none());
        assert!(grouped(vcx).is_empty(), "a tab outside the group ungroups");
        click(vcx, 0, Modifiers::none());
        click(vcx, 2, Modifiers::shift());
        assert_eq!(grouped(vcx), ["Sheet1", "Sheet2", "Sheet3"]);
        vcx.dispatch_action(UngroupSheets);
        assert!(grouped(vcx).is_empty());
        vcx.simulate_keystrokes("ctrl-shift-pagedown");
        assert_eq!(grouped(vcx), ["Sheet1", "Sheet2"]);
        vcx.simulate_keystrokes("ctrl-pagedown ctrl-shift-pageup");
        assert_eq!(grouped(vcx), ["Sheet2", "Sheet3"]);
        vcx.dispatch_action(SelectAllSheets);
        assert_eq!(grouped(vcx).len(), 3);
    }

    /// Every command Excel greys in a group is refused while sheets are
    /// grouped, however it is asked for, and runs again once they are
    /// not.
    #[gpui::test]
    fn the_commands_excel_greys_in_a_group_are_refused(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                for (row, text) in ["h", "2", "1"].iter().enumerate() {
                    s.select(CellRef::new(row as u32, 0), false);
                    s.type_text(text);
                    s.commit();
                }
                s.select(CellRef::new(1, 0), false);
                s.group_all_sheets();
            });
        });
        vcx.run_until_parked();
        let count = REFUSED.with(Vec::len);
        assert!(count > 30, "{count} kinds of command");
        for i in 0..count {
            let action = REFUSED.with(|r| r[i].boxed_clone());
            let name = action.name();
            let before = wb.read_with(vcx, |wb, _| wb.state.revision());
            wb.update(vcx, |wb, _| wb.notice = None);
            vcx.update(|window, cx| window.dispatch_action(action, cx));
            vcx.run_until_parked();
            let (after, said, modal) = wb.read_with(vcx, |wb, _| {
                let said = wb.notice.as_ref().map(|n| n.text.clone());
                (wb.state.revision(), said, wb.is_modal())
            });
            assert_eq!(after, before, "{name} changed the book");
            assert_eq!(said.as_deref(), Some(NOT_IN_GROUP), "{name}");
            assert!(!modal, "{name} opened a dialog");
        }
        // Their shortcuts too, and not once the sheets are ungrouped.
        let a2 = |vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let sheet = wb.state.sheet();
                wb.state
                    .book
                    .input(sheet, CellRef::new(1, 0))
                    .map(String::from)
            })
        };
        vcx.simulate_keystrokes("ctrl-shift-l ctrl-t ctrl-k");
        assert!(!wb.read_with(vcx, |wb, _| wb.is_modal()));
        vcx.dispatch_action(crate::workbook::SortAscending);
        assert_eq!(a2(vcx).as_deref(), Some("2"));
        vcx.dispatch_action(UngroupSheets);
        vcx.dispatch_action(crate::workbook::SortAscending);
        assert_eq!(a2(vcx).as_deref(), Some("1"), "ungrouped, it sorts");
    }

    #[gpui::test]
    fn fill_across_worksheets_asks_what_and_fills(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        // Nothing to fill across with one sheet selected.
        vcx.dispatch_action(FillAcrossWorksheets);
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.forms.dialog.is_none()));
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.type_text("here");
                s.commit();
                s.select(CellRef::new(0, 0), false);
                s.group_all_sheets();
            });
        });
        vcx.dispatch_action(FillAcrossWorksheets);
        vcx.run_until_parked();
        let frame = seen::last_frame();
        assert!(
            frame
                .iter()
                .any(|a| a.role == Role::Dialog && a.label == "Fill Across Worksheets")
        );
        let radios: Vec<(String, Option<Toggled>, Option<String>)> = frame
            .iter()
            .filter(|a| a.role == Role::RadioButton)
            .map(|a| {
                let key = a.shortcut.as_ref().map(ToString::to_string);
                (a.label.to_string(), a.toggled, key)
            })
            .collect();
        let on = Some(Toggled::True);
        let off = Some(Toggled::False);
        assert_eq!(
            radios,
            [
                ("All".to_owned(), on, Some("Alt+A".to_owned())),
                ("Contents".to_owned(), off, Some("Alt+C".to_owned())),
                ("Formats".to_owned(), off, Some("Alt+F".to_owned())),
            ]
        );
        vcx.simulate_keystrokes("alt-c enter");
        vcx.run_until_parked();
        let filled = wb.read_with(vcx, |wb, _| {
            let book = &wb.state.book;
            let ids = book.sheet_ids();
            let inputs = ids
                .iter()
                .map(|s| book.input(*s, CellRef::new(0, 0)).map(String::from));
            inputs.collect::<Vec<_>>()
        });
        assert_eq!(filled, vec![Some("here".to_owned()); 3]);
    }
}
