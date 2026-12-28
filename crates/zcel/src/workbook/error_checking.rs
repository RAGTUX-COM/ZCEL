//! Formulas > Error Checking: the dialog that goes from one marked cell
//! of the sheet to the next, the green corners of marked cells, and the
//! button beside the active cell when it is marked, whose menu acts on
//! the selection. The grid finds and fixes them
//! (`state/error_checks.rs`).

use gpui::accesskit::{HasPopup, Role};
use gpui::{
    Action, Context, Div, Menu, MenuItem, MouseButton, MouseDownEvent, SharedString, Stateful,
    Window, actions, div, prelude::*, px,
};
use zcel_core::{CellError, CellRange, CellRef, CellValue, ErrorCheck, MAX_COLS, SheetId};

use super::a11y_shell::{Access, Press, on_expand};
use super::document::Notice;
use super::evaluate::EvaluateFormula;
use super::forms::Form;
use super::tokens::TokenStyle;
use super::tracing::TracePrecedents;
use super::{Cancel, Confirm, Workbook, dialog, sheet_look};
use crate::state::{ErrorFix, GridState, TraceDirection};

actions!(zcel, [ErrorChecking, ErrorOptions, ErrorMenu, IgnoreErrors]);

/// Goes to a cell that takes part in a circular reference.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct GoToCircular {
    pub sheet: SheetId,
    pub at: CellRef,
}

/// Puts right the selected cells with the active cell's error.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct FixErrors {
    pub fix: ErrorFix,
}

const DIALOG_W: f32 = 440.;
const BUTTONS_W: f32 = 170.;

/// The button beside a marked cell at 100 %, and its room off the cell.
const BUTTON: f32 = 20.;
const BUTTON_GAP: f32 = 3.;

const DONE: &str = "The error check is complete for the entire sheet.";

pub(super) struct ErrorDialog {
    at: CellRef,
    check: ErrorCheck,
}

/// The Error Checking button's list, with the cells on cycles: those of
/// the sheet shown by themselves, the others with their sheet's name. With
/// none the submenu is off, as Excel's is.
pub(super) fn menu_items(circular: &[(SheetId, CellRef, SharedString)]) -> Vec<MenuItem> {
    vec![
        MenuItem::action("Error Checking\u{2026}", ErrorChecking),
        MenuItem::action("Trace Error", super::tracing::TraceError),
        MenuItem::submenu(Menu {
            name: "Circular References".into(),
            items: circular
                .iter()
                .map(|(sheet, at, name)| {
                    let to = GoToCircular {
                        sheet: *sheet,
                        at: *at,
                    };
                    MenuItem::action(name.clone(), to)
                })
                .collect(),
            disabled: circular.is_empty(),
        }),
    ]
}

/// What the dialog says of an error: a heading and a sentence.
fn described(check: ErrorCheck, value: Option<&CellValue>) -> (&'static str, &'static str) {
    match check {
        ErrorCheck::EvaluatesToError => match value {
            Some(CellValue::Error(error)) => error_described(*error),
            _ => ("Error in Formula", "The formula gives an error."),
        },
        ErrorCheck::TextDate => (
            "Text Date with 2-Digit Year",
            "The cell holds a date written as text, with only two digits for its year.",
        ),
        ErrorCheck::NumberAsText => (
            "Number Stored as Text",
            "The number in this cell is text: it is formatted as Text or has an apostrophe before \
             it, and sums leave it out.",
        ),
        ErrorCheck::InconsistentFormula => (
            "Inconsistent Formula",
            "The formula in this cell differs from the formulas on both sides of it.",
        ),
        ErrorCheck::OmitsCells => (
            "Formula Omits Adjacent Cells",
            "The formula reads a range, and there are more numbers right beside that range.",
        ),
        ErrorCheck::UnlockedFormula => (
            "Unprotected Formula",
            "This cell has a formula and is not locked, so protecting the sheet does not keep it \
             from being changed.",
        ),
        ErrorCheck::EmptyCellReference => (
            "Formula Refers to Empty Cells",
            "The formula reads cells that are empty.",
        ),
        ErrorCheck::TableValidation => (
            "Data Validation Error",
            "The value in this cell is not one its table column allows.",
        ),
        ErrorCheck::InconsistentColumnFormula => (
            "Inconsistent Calculated Column Formula",
            "The other cells of this table column are calculated by a formula, and this one is \
             not.",
        ),
        ErrorCheck::MisleadingFormat => (
            "Misleading Number Format",
            "The number format of this cell differs from that of the cell its formula reads.",
        ),
    }
}

fn error_described(error: CellError) -> (&'static str, &'static str) {
    match error {
        CellError::Div0 => (
            "Divide by Zero Error",
            "The formula divides by zero or by an empty cell.",
        ),
        CellError::Value => (
            "Error in Value",
            "A value the formula uses is of the wrong type.",
        ),
        CellError::Ref => (
            "Invalid Cell Reference Error",
            "The formula refers to a cell that is not there: it was deleted or pasted over.",
        ),
        CellError::Name => (
            "Invalid Name Error",
            "The formula has text that is no function and no defined name.",
        ),
        CellError::Num => (
            "Number Error",
            "The formula uses an invalid number, or its result is too large or too small.",
        ),
        CellError::NA => (
            "Value Not Available Error",
            "A value the formula looks for was not found.",
        ),
        CellError::Null => (
            "Null Error",
            "The formula asks for the cells two ranges share, and they share none.",
        ),
        CellError::Circular => (
            "Circular Reference",
            "The formula depends on its own result.",
        ),
        CellError::Spill => (
            "Spill Error",
            "The results of the formula have no room: cells they need are not empty.",
        ),
        CellError::Calc => ("Calculation Error", "The formula gives an empty array."),
        _ => ("Error in Formula", "The formula gives an error."),
    }
}

impl Workbook {
    pub(super) fn on_error_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ErrorChecking, window, cx| {
            if this.is_modal() || !this.state.commit() {
                cx.notify();
                return;
            }
            let active = this.state.active();
            // From the active cell to the end, else from the start.
            let found = this
                .state
                .error_from(active, false)
                .or_else(|| this.state.error_from(CellRef::new(0, 0), false));
            let under = window.focused(cx);
            match found {
                Some((at, check)) => {
                    this.show_error(at, cx);
                    let form = Form::Error(ErrorDialog { at, check });
                    this.show_form(form, under, window, cx);
                }
                None => {
                    this.notice = Some(Notice::info(DONE.to_owned()));
                    cx.notify();
                }
            }
        }))
        .on_action(cx.listener(|this, to: &GoToCircular, _, cx| {
            let (sheet, at) = (to.sheet, to.at);
            this.update(cx, |s| s.go_to_watch(sheet, at));
        }))
        .on_action(cx.listener(|this, _: &ErrorOptions, window, cx| {
            this.open_options_on("Formulas", window, cx);
        }))
        .on_action(cx.listener(|this, _: &ErrorMenu, _, cx| {
            // The key opens the menu of whichever button there is.
            if !this.helper_menu_by_key(cx) {
                this.error_menu_by_key(cx);
            }
        }))
        .on_action(cx.listener(|this, fix: &FixErrors, _, cx| {
            let fix = fix.fix;
            this.on_selected_errors(cx, |s, cells, _| s.fix_errors(cells, fix));
        }))
        .on_action(cx.listener(|this, _: &IgnoreErrors, _, cx| {
            this.on_selected_errors(cx, GridState::ignore_errors);
        }))
    }

    /// The menu under the active cell, its first item lit.
    fn error_menu_by_key(&mut self, cx: &mut Context<Self>) {
        if self.is_modal() || self.state.editor().is_some() || self.state.active_error().is_none() {
            return;
        }
        if let Some((left, bottom)) = self.below_active_cell() {
            self.open_error_menu(gpui::point(px(left), px(bottom)), cx);
            self.show_menu_cues();
        }
    }

    /// Acts on the selected cells with the active cell's error.
    fn on_selected_errors(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut GridState, &[CellRef], ErrorCheck),
    ) {
        if self.is_modal() {
            return;
        }
        self.apply(cx, |s| {
            if let Some(check) = s.active_error() {
                let cells = s.selected_errors(check);
                f(s, &cells, check);
            }
        });
    }

    /// The menu of the active cell's error at `position`; none when the
    /// cell is not marked.
    fn open_error_menu(&mut self, position: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        let (at, sheet) = (self.state.active(), self.state.sheet());
        let Some(check) = self.state.active_error() else {
            return;
        };
        let (heading, _) = described(check, self.state.book.get(sheet, at));
        let mut items = vec![super::ribbon_actions::missing_item(heading)];
        for (fix, words) in self.state.error_fixes(at, check) {
            items.push(MenuItem::action(words, FixErrors { fix }));
        }
        if check == ErrorCheck::EmptyCellReference {
            items.push(MenuItem::action("Trace Empty Cell", TracePrecedents));
        }
        if check == ErrorCheck::EvaluatesToError && !self.state.formula_hidden(at) {
            items.push(MenuItem::action(
                "Show Calculation Steps\u{2026}",
                EvaluateFormula,
            ));
        }
        items.push(MenuItem::action("Ignore Error", IgnoreErrors));
        items.push(MenuItem::action("Edit in Formula Bar", super::EditCell));
        items.push(MenuItem::separator());
        items.push(MenuItem::action(
            "Error Checking Options\u{2026}",
            ErrorOptions,
        ));
        self.open_menu(items, position, cx);
    }

    /// The button beside the active cell while it is marked: at its left,
    /// or at its right where there is no room.
    pub(super) fn error_button(&self, (w, h): (f32, f32), cx: &mut Context<Self>) -> Option<Div> {
        let active = self.state.active();
        if self.state.editor().is_some() || !self.cell_on_screen(active) {
            return None;
        }
        self.state.active_error()?;
        let (x, y) = (self.col_x(active.col), self.row_y(active.row));
        if x > w || y > h {
            return None;
        }
        let side = BUTTON * self.state.zoom();
        let before = x - side - BUTTON_GAP;
        let after = x + self.state.col_width(active.col) + BUTTON_GAP;
        let left = match before {
            // Before the cell the way the sheet runs.
            _ if self.state.right_to_left() && after + side <= w => after,
            left if left >= 0. => left,
            // Past the arrow of a list, which is there as well.
            _ if self.state.has_list_dropdown() => {
                x + self.state.col_width(active.col) + side + BUTTON_GAP
            }
            _ => x + self.state.col_width(active.col) + BUTTON_GAP,
        };
        let top = y + (self.state.row_height(active.row) - side) / 2.;
        let button = Access::new(Role::Button, "Error Checking Options")
            .popup(HasPopup::Menu)
            .expanded(false)
            .apply(div().id("error-button"))
            .cursor_pointer()
            .child(sheet_look::error_button(side));
        // A screen reader opens it as the key does.
        let open: Press = std::rc::Rc::new(|this, _, cx| this.error_menu_by_key(cx));
        let button = on_expand(button, false, cx, open).on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.open_error_menu(event.position, cx);
            }),
        );
        Some(
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .occlude()
                .child(button),
        )
    }

    /// Selects the cell of an error and brings it into view.
    fn show_error(&mut self, at: CellRef, cx: &mut Context<Self>) {
        self.apply(cx, |s| s.select(at, false));
    }

    /// Goes on to `found`, or closes the dialog when there is no more.
    fn go_to_error(
        &mut self,
        found: Option<(CellRef, ErrorCheck)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match found {
            Some((at, check)) => {
                self.show_error(at, cx);
                if let Some(Form::Error(d)) = &mut self.forms.dialog {
                    *d = ErrorDialog { at, check };
                }
                // The button pressed may be another now: Enter is Next's.
                self.dialog_keys.enter_field();
            }
            None => {
                self.close_form(window, cx);
                self.notice = Some(Notice::info(DONE.to_owned()));
            }
        }
        cx.notify();
    }

    fn next_error(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Form::Error(d)) = &self.forms.dialog {
            let found = self.state.error_beside(d.at, false);
            self.go_to_error(found, window, cx);
        }
    }

    fn previous_error(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Form::Error(d)) = &self.forms.dialog {
            let found = self.state.error_beside(d.at, true);
            self.go_to_error(found, window, cx);
        }
    }

    /// Does something to the error shown, and goes on to what is then
    /// marked at the cell or after it. A change the sheet refuses says
    /// so itself and leaves the dialog where it is.
    fn answer_error(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut GridState, CellRef, ErrorCheck),
    ) {
        let Some(Form::Error(d)) = &self.forms.dialog else {
            return;
        };
        let (at, check) = (d.at, d.check);
        self.apply(cx, |s| f(s, at, check));
        let found = self.state.error_from(at, false);
        if found != Some((at, check)) {
            self.go_to_error(found, window, cx);
        }
    }

    pub(super) fn error_panel(
        &self,
        d: &ErrorDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (at, check) = (d.at, d.check);
        let sheet = self.state.sheet();
        let value = self.state.book.get(sheet, at);
        let (heading, sentence) = described(check, value);
        // A protected sheet keeps a hidden formula out of sight.
        let hidden = self.state.formula_hidden(at);
        let input = (!hidden)
            .then(|| self.state.input(at))
            .flatten()
            .unwrap_or_default()
            .into_owned();
        let is_formula = self.state.book.is_formula(sheet, at);

        let mut buttons: Vec<Stateful<Div>> = Vec::new();
        for (fix, words) in self.state.error_fixes(at, check) {
            buttons.push(dialog::button(words, cx, move |this, window, cx| {
                this.answer_error(window, cx, |s, at, _| s.fix_errors(&[at], fix));
            }));
        }
        if check == ErrorCheck::EmptyCellReference {
            buttons.push(dialog::button("Trace Empty Cell", cx, |this, _, cx| {
                this.refusable(cx, |s| s.trace(TraceDirection::Precedents));
            }));
        }
        if check == ErrorCheck::EvaluatesToError && is_formula && !hidden {
            buttons.push(dialog::button(
                "Show &Calculation Steps...",
                cx,
                |this, window, cx| {
                    this.close_form(window, cx);
                    this.evaluate_formula(window, cx);
                },
            ));
        }
        buttons.push(dialog::button("&Ignore Error", cx, |this, window, cx| {
            this.answer_error(window, cx, |s, at, check| s.ignore_errors(&[at], check));
        }));
        buttons.push(dialog::button(
            "Edit in &Formula Bar",
            cx,
            |this, window, cx| {
                this.close_form(window, cx);
                this.edit_active(GridState::begin_edit, window, cx);
            },
        ));
        let buttons = buttons.into_iter().map(|b| b.w(px(BUTTONS_W)));

        let previous = if self.state.error_beside(at, true).is_some() {
            dialog::button("&Previous", cx, Self::previous_error)
        } else {
            dialog::disabled_button("&Previous")
        };
        self.form_panel("Error Checking", DIALOG_W, window, cx)
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .semibold()
                                    .child(SharedString::from(format!("Error in cell {at}"))),
                            )
                            .child(div().truncate().child(SharedString::from(input)))
                            .child(div().mt_2().semibold().child(heading))
                            .child(sentence),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .children(buttons),
                    ),
            )
            .child(dialog::buttons([
                dialog::button("&Options...", cx, |this, window, cx| {
                    this.close_form(window, cx);
                    this.open_options_on("Formulas", window, cx);
                }),
                previous,
                dialog::default_button("&Next", cx, Self::next_error),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.next_error(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }

    /// The green corners of the cells error checking marks.
    pub(super) fn error_marks(&self, (w, h): (f32, f32)) -> Vec<Div> {
        let origin = self.state.origin();
        let last_row = self
            .state
            .rows_on_screen(h)
            .last()
            .copied()
            .unwrap_or(origin.row);
        let last_col = (origin.col + self.state.visible_cols() + 1).min(MAX_COLS - 1);
        let last = CellRef::new(last_row, last_col);
        // The frozen rows and columns are apart from the rest, with what
        // may be a great many cells between them.
        let frozen = self.state.frozen();
        let mut out = Vec::new();
        let mut part = |from: CellRef, to: CellRef| {
            if from.row > to.row || from.col > to.col {
                return;
            }
            for cell in self.state.marked_cells(CellRange::new(from, to)) {
                let (x, y) = (self.col_x(cell.col), self.row_y(cell.row));
                if self.cell_on_screen(cell) && x <= w && y <= h {
                    // In the corner the cell starts at.
                    let rtl = self.state.right_to_left();
                    let x = if rtl {
                        x + self.state.col_width(cell.col)
                    } else {
                        x
                    };
                    out.push(sheet_look::error_mark((x, y), self.state.zoom(), rtl));
                }
            }
        };
        let (row, col) = (origin.row.max(frozen.rows), origin.col.max(frozen.cols));
        part(CellRef::new(row, col), last);
        if frozen.rows > 0 {
            part(
                CellRef::new(0, col),
                CellRef::new(frozen.rows - 1, last_col),
            );
        }
        if frozen.cols > 0 {
            part(
                CellRef::new(row, 0),
                CellRef::new(last_row, frozen.cols - 1),
            );
        }
        if frozen.rows > 0 && frozen.cols > 0 {
            part(
                CellRef::new(0, 0),
                CellRef::new(frozen.rows - 1, frozen.cols - 1),
            );
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    /// Circular References lists the cells on cycles, those of the sheet
    /// shown first, and goes to the one chosen; with none it is off.
    #[gpui::test]
    fn circular_references_are_listed_and_gone_to(cx: &mut TestAppContext) {
        let list = |wb: &Workbook| {
            let facts = wb.ribbon_facts_for_tests();
            let items = menu_items(&facts.circular);
            let Some(MenuItem::Submenu(menu)) = items.into_iter().last() else {
                panic!("a submenu");
            };
            let names: Vec<String> = menu
                .items
                .iter()
                .map(|i| match i {
                    MenuItem::Action { name, .. } => name.to_string(),
                    _ => panic!("a cell"),
                })
                .collect();
            (menu.disabled, names)
        };
        let mut book = Book::new();
        let first = book.first_sheet();
        let other = book.add_sheet(Some("My data"), None).unwrap();
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        wb.update(vcx, |wb, cx| {
            assert_eq!(list(wb), (true, Vec::new()));
            wb.update(cx, |s| {
                s.book
                    .set_input(first, "B2".parse().unwrap(), "=B2")
                    .unwrap();
                s.book
                    .set_input(other, "C3".parse().unwrap(), "=C3")
                    .unwrap();
            });
            let names = ["$B$2", "'My data'!$C$3"].map(str::to_owned);
            assert_eq!(list(wb), (false, names.to_vec()));
        });
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(GoToCircular {
            sheet: other,
            at: "C3".parse().unwrap(),
        });
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.sheet(), other);
            assert_eq!(wb.state.active().to_string(), "C3");
            assert_eq!(list(wb).1[0], "$C$3");
        });
    }

    #[gpui::test]
    fn the_dialog_goes_through_the_errors_of_the_sheet(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, input) in [("B1", "'12"), ("A2", "=1/0"), ("C3", "'13")] {
            book.set_input(sheet, cell.parse().unwrap(), input).unwrap();
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        let marks = |vcx: &mut gpui::VisualTestContext| {
            wb.read_with(vcx, |wb, _| wb.error_marks((800., 600.)).len())
        };
        assert_eq!(marks(vcx), 3);
        let shown = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            wb.read_with(vcx, |wb, _| match &wb.forms.dialog {
                Some(Form::Error(d)) => {
                    assert_eq!(wb.state.active(), d.at);
                    d.at.to_string()
                }
                _ => "closed".to_owned(),
            })
        };
        vcx.dispatch_action(ErrorChecking);
        assert_eq!(shown(vcx), "B1");
        vcx.simulate_keystrokes("enter");
        assert_eq!(shown(vcx), "A2");
        vcx.simulate_keystrokes("alt-p");
        assert_eq!(shown(vcx), "B1");
        // Ignored, it is not met again; what is fixed is not either.
        vcx.simulate_keystrokes("alt-i");
        assert_eq!(shown(vcx), "A2");
        vcx.simulate_keystrokes("enter");
        assert_eq!(shown(vcx), "C3");
        vcx.simulate_keystrokes("enter");
        assert_eq!(shown(vcx), "closed");
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.notice.as_ref().unwrap().text, DONE);
        });
        assert_eq!(marks(vcx), 2);
        // From the calculation steps of the one that is a formula.
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| s.select("A2".parse().unwrap(), false));
        });
        vcx.dispatch_action(ErrorChecking);
        vcx.run_until_parked();
        vcx.simulate_keystrokes("alt-c");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(matches!(wb.forms.dialog, Some(Form::Evaluate(_))));
        });
    }

    #[gpui::test]
    fn the_menu_beside_the_cell_acts_on_the_selection(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, input) in [("A1", "'1"), ("A2", "'2"), ("C2", "=SUM(A1:A2)")] {
            book.set_input(sheet, cell.parse().unwrap(), input).unwrap();
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        let total = |vcx: &mut gpui::VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                wb.state.display("C2".parse().unwrap()).unwrap_or_default()
            })
        };
        let button = || {
            seen::last_frame()
                .iter()
                .any(|n| n.role == Role::Button && n.label == "Error Checking Options")
        };
        vcx.simulate_keystrokes("shift-down");
        vcx.run_until_parked();
        assert!(button());
        vcx.simulate_keystrokes("alt-shift-f10");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.menu_open()));
        // The heading is passed over: the first item is the fix.
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(total(vcx), "3");
        assert!(!button());
        // Where nothing is marked the key opens nothing.
        vcx.simulate_keystrokes("alt-shift-f10");
        vcx.run_until_parked();
        assert!(!wb.read_with(vcx, |wb, _| wb.menu_open()));
        vcx.simulate_keystrokes(crate::workbook::primary("z"));
        vcx.run_until_parked();
        assert_eq!(total(vcx), "0");
        vcx.dispatch_action(IgnoreErrors);
        vcx.run_until_parked();
        assert!(!button());
        assert!(wb.read_with(vcx, |wb, _| wb.error_marks((800., 600.)).is_empty()));
    }
}
