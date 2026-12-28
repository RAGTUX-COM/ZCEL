//! Excel's keys for Windows that no other part of the window binds, and
//! what only they do: the table of keys the tests hold against
//! Microsoft's published list is at the end. On macOS none of these are
//! bound: the keys there are Excel for Mac's.
//!
//! Most work where the grid has the keyboard ([`GRID_CONTEXT`]); where
//! text is typed the same keys go on doing what they do to text.

use gpui::{
    Context, Div, KeyBinding, MouseButton, MouseDownEvent, SharedString, Stateful, Window, actions,
    div, prelude::*,
};
use zcel_core::chart::{ChartChoice, ChartForm};
use zcel_core::{Axis, NumberFormat, SpecialCells};

use super::dialog_field::{column, framed};
use super::document::Notice;
use super::forms::Form;
use super::insert_chart::InsertChart;
use super::ribbon_view::RibbonFullScreen;
use super::special_dialog::SelectSpecial;
use super::text_input::TextTarget;
use super::{
    CONTEXT, Cancel, CloseWindow, Confirm, ContextMenu, Find, FindNext, FindPrevious, GRID_CONTEXT,
    GoTo, InsertSheet, Open, Save, SelectAll, TEXT_CONTEXT, Workbook, arrange, calc, controls,
    dialog, format_cells, notes, print, statistics, status, styling, tables, widgets,
};
use crate::state::{GridState, TraceDirection};

actions!(
    zcel,
    [
        QuickAnalysis,
        ShowObjects,
        CopyFormulaFromAbove,
        CopyValueFromAbove,
        NextCorner,
        SelectActiveCell,
        SelectPrecedents,
        SelectDependents,
        SelectAllPrecedents,
        SelectAllDependents,
        PageLeft,
        PageRight,
        PasteName,
        InsertArgumentNames,
        InsertCells,
        DeleteCells,
        NextWindow,
        PreviousWindow,
        MinimizeWindow,
        MaximizeWindow,
        RestoreWindow,
        DayMonthYearFormat,
        HourMinuteFormat,
        TwoPlaceCurrencyFormat,
    ]
);

const LIST_W: f32 = 260.;
const LIST_H: f32 = 160.;
const CELLS_W: f32 = 200.;

/// What Ctrl+Q says until there is a Quick Analysis.
pub(super) const NO_QUICK_ANALYSIS: &str = "Quick Analysis isn't available in zcel yet";

/// Where Insert or Delete Cells puts the cells beside the selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shift {
    Sideways,
    Vertically,
    Rows,
    Columns,
}

/// The Insert and Delete dialogs.
#[derive(Debug, Clone, Copy)]
pub(super) struct CellsDialog {
    insert: bool,
    shift: Shift,
}

/// The Paste Name dialog.
#[derive(Debug, Clone)]
pub(super) struct PasteNameDialog {
    names: Vec<SharedString>,
    picked: usize,
}

/// A key on a shifted character is reported either as it or as Shift and
/// the key's own character, depending on the platform: both are bound.
macro_rules! shifted {
    ($bindings:ident, $context:expr, { $($plain:literal, $shifted:literal => $action:expr),* $(,)? }) => {
        $(
            $bindings.push(KeyBinding::new(concat!("ctrl-shift-", $plain), $action, Some($context)));
            $bindings.push(KeyBinding::new(concat!("ctrl-", $shifted), $action, Some($context)));
        )*
    };
}

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    if cfg!(target_os = "macos") {
        return Vec::new();
    }
    let ctx = Some(CONTEXT);
    let grid = Some(GRID_CONTEXT);
    let text = Some(TEXT_CONTEXT);
    let special = |what| SelectSpecial { what };
    let font = || format_cells::FormatCellsOn {
        page: format_cells::Tab::Font,
    };
    let chart = InsertChart {
        choice: ChartChoice::Form(ChartForm::ClusteredColumn),
    };
    let mut bindings = vec![
        // Going and finding.
        KeyBinding::new("ctrl-g", GoTo, ctx),
        KeyBinding::new("ctrl-shift-g", statistics::WorkbookStatistics, ctx),
        KeyBinding::new("shift-f5", Find, ctx),
        KeyBinding::new("shift-f4", FindNext, ctx),
        KeyBinding::new("ctrl-shift-f4", FindPrevious, ctx),
        KeyBinding::new("alt-pagedown", PageRight, ctx),
        KeyBinding::new("alt-pageup", PageLeft, ctx),
        KeyBinding::new("ctrl-q", QuickAnalysis, ctx),
        // Selecting.
        KeyBinding::new("ctrl-shift-space", SelectAll, grid),
        KeyBinding::new("shift-backspace", SelectActiveCell, grid),
        KeyBinding::new("shift-backspace", super::Backspace, text),
        KeyBinding::new("ctrl-.", NextCorner, grid),
        KeyBinding::new("ctrl-/", special(SpecialCells::CurrentArray), grid),
        KeyBinding::new("ctrl-\\", special(SpecialCells::RowDifferences), grid),
        KeyBinding::new("alt-;", special(SpecialCells::VisibleOnly), grid),
        KeyBinding::new("ctrl-shift-o", special(SpecialCells::Notes), grid),
        KeyBinding::new("ctrl-[", SelectPrecedents, grid),
        KeyBinding::new("ctrl-]", SelectDependents, grid),
        // Formats.
        KeyBinding::new("ctrl-2", styling::ToggleBold, ctx),
        KeyBinding::new("ctrl-3", styling::ToggleItalic, ctx),
        KeyBinding::new("ctrl-4", styling::ToggleUnderline, ctx),
        KeyBinding::new("ctrl-shift-f", font(), ctx),
        KeyBinding::new("ctrl-shift-p", font(), ctx),
        // Entering, inserting and deleting.
        KeyBinding::new("ctrl-'", CopyFormulaFromAbove, ctx),
        KeyBinding::new("ctrl-f2", super::EditCell, ctx),
        KeyBinding::new("f3", PasteName, ctx),
        KeyBinding::new("ctrl-shift-a", InsertArgumentNames, text),
        KeyBinding::new("ctrl-shift-f2", notes::NewComment, ctx),
        KeyBinding::new("ctrl-l", tables::InsertTable, ctx),
        KeyBinding::new("alt-f1", chart, ctx),
        KeyBinding::new("alt-shift-f1", InsertSheet, ctx),
        KeyBinding::new("ctrl-6", ShowObjects, ctx),
        KeyBinding::new("ctrl--", DeleteCells, ctx),
        // The window and the file.
        KeyBinding::new("ctrl-alt-=", status::ZoomIn, ctx),
        KeyBinding::new("ctrl-alt--", status::ZoomOut, ctx),
        KeyBinding::new("ctrl-alt-shift-f9", calc::CalculateAll, ctx),
        KeyBinding::new("menu", ContextMenu, ctx),
        KeyBinding::new("ctrl-shift-f1", RibbonFullScreen, ctx),
        KeyBinding::new("ctrl-f4", CloseWindow, ctx),
        KeyBinding::new("ctrl-f5", RestoreWindow, ctx),
        KeyBinding::new("ctrl-f6", NextWindow, ctx),
        KeyBinding::new("ctrl-tab", NextWindow, ctx),
        KeyBinding::new("ctrl-shift-f6", PreviousWindow, ctx),
        KeyBinding::new("ctrl-shift-tab", PreviousWindow, ctx),
        KeyBinding::new("ctrl-f9", MinimizeWindow, ctx),
        KeyBinding::new("ctrl-f10", MaximizeWindow, ctx),
        KeyBinding::new("ctrl-f12", Open, ctx),
        KeyBinding::new("shift-f12", Save, ctx),
        KeyBinding::new("ctrl-shift-f12", print::PrintPreview, ctx),
    ];
    shifted!(bindings, GRID_CONTEXT, {
        "8", "*" => special(SpecialCells::CurrentRegion),
        "\\", "|" => special(SpecialCells::ColumnDifferences),
        "[", "{" => SelectAllPrecedents,
        "]", "}" => SelectAllDependents,
    });
    shifted!(bindings, CONTEXT, {
        "=", "+" => InsertCells,
        "'", "\"" => CopyValueFromAbove,
        "7", "&" => styling::OutsideBorders,
        "-", "_" => styling::NoBorders,
        "2", "@" => HourMinuteFormat,
        "3", "#" => DayMonthYearFormat,
        "4", "$" => TwoPlaceCurrencyFormat,
    });
    bindings
}

impl Workbook {
    /// The keys that look about, select, or are for the text of an entry.
    /// They are there while a calculation is under way.
    pub(super) fn on_excel_keys_at_once(root: Div, cx: &mut Context<Self>) -> Div {
        macro_rules! grid {
            ($el:expr, { $($action:ty => $body:expr),* $(,)? }) => {
                $el$(.on_action(cx.listener(|this, _: &$action, _, cx| {
                    this.update_at_once(cx, $body);
                })))*
            };
        }
        macro_rules! related {
            ($el:expr, { $($action:ty => $direction:ident, $all:literal);* $(;)? }) => {
                $el$(.on_action(cx.listener(|this, _: &$action, _, cx| {
                    this.select_related(TraceDirection::$direction, $all, cx);
                })))*
            };
        }
        let root = grid!(root, {
            NextCorner => GridState::next_corner,
            SelectActiveCell => GridState::select_active_only,
            PageLeft => |s| s.page_across(false),
            PageRight => |s| s.page_across(true),
            ShowObjects => GridState::toggle_objects,
            InsertArgumentNames => GridState::insert_argument_names,
        });
        let root = related!(root, {
            SelectPrecedents => Precedents, false;
            SelectDependents => Dependents, false;
            SelectAllPrecedents => Precedents, true;
            SelectAllDependents => Dependents, true;
        });
        root.on_action(cx.listener(|this, _: &CopyFormulaFromAbove, window, cx| {
            this.copy_from_above(false, window, cx);
        }))
        .on_action(cx.listener(|this, _: &CopyValueFromAbove, window, cx| {
            this.copy_from_above(true, window, cx);
        }))
        .on_action(cx.listener(|this, _: &PasteName, window, cx| {
            this.open_paste_name(window, cx);
        }))
        .on_action(cx.listener(|this, _: &NextWindow, window, cx| {
            this.go_to_window(true, window, cx);
        }))
        .on_action(cx.listener(|this, _: &PreviousWindow, window, cx| {
            this.go_to_window(false, window, cx);
        }))
        .on_action(cx.listener(|_, _: &MinimizeWindow, window, _| {
            // A test's window has no such calls.
            if !cfg!(test) {
                window.minimize_window();
            }
        }))
        .on_action(cx.listener(|_, _: &MaximizeWindow, window, _| {
            if window.is_maximized() {
                restore(window);
            } else if !cfg!(test) {
                window.zoom_window();
            }
        }))
        .on_action(cx.listener(|_, _: &RestoreWindow, window, _| {
            if window.is_maximized() {
                restore(window);
            }
        }))
    }

    /// The others, which wait for a calculation.
    pub(super) fn on_excel_key_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &DayMonthYearFormat, _, cx| {
            this.update(cx, |s| {
                s.set_number_format(NumberFormat::new("d-mmm-yy"));
            });
        }))
        .on_action(cx.listener(|this, _: &HourMinuteFormat, _, cx| {
            this.update(cx, |s| {
                s.set_number_format(NumberFormat::new("h:mm AM/PM"));
            });
        }))
        .on_action(cx.listener(|this, _: &TwoPlaceCurrencyFormat, _, cx| {
            this.update(cx, |s| {
                s.set_number_format(NumberFormat::new("$#,##0.00_);[Red]($#,##0.00)"));
            });
        }))
        .on_action(cx.listener(|this, _: &QuickAnalysis, _, cx| {
            this.notice = Some(Notice::info(NO_QUICK_ANALYSIS));
            cx.notify();
        }))
        .on_action(cx.listener(|this, _: &InsertCells, window, cx| {
            this.open_cells_dialog(true, window, cx);
        }))
        .on_action(cx.listener(|this, _: &DeleteCells, window, cx| {
            this.open_cells_dialog(false, window, cx);
        }))
    }

    /// Only where a cell is typed in: in the Name Box or a note the key
    /// would start an entry behind it.
    fn copy_from_above(&mut self, value: bool, window: &Window, cx: &mut Context<Self>) {
        let elsewhere = |t| t != TextTarget::Cell;
        if self.focused_text(window).is_some_and(elsewhere) {
            return;
        }
        self.update_at_once(cx, |s| s.copy_from_above(value));
    }

    fn select_related(&mut self, direction: TraceDirection, all: bool, cx: &mut Context<Self>) {
        self.notice = None;
        let mut result = Ok(());
        self.update_at_once(cx, |s| result = s.select_related(direction, all));
        if let Err(why) = result {
            self.notice = Some(Notice::error(why));
        }
    }

    /// Ctrl+A in the root: right of a function's name in a formula its
    /// Function Arguments, else everything there is to select.
    pub(super) fn select_all_or_arguments(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if cfg!(target_os = "macos") {
            self.update_at_once(cx, GridState::select_all);
        } else if self.is_calculating() && self.state.call_at_caret() {
            // Function Arguments shows values: it waits, and the formula
            // is not selected in its place, to be typed over.
        } else if !self.is_modal() && self.state.enter_call_at_caret() {
            self.open_function(window, cx);
        } else {
            self.update_at_once(cx, GridState::select_region_or_all);
        }
    }

    // ---- Windows -----------------------------------------------------------

    /// Brings the window opened after this one forward (or the one opened
    /// before it), round and round.
    fn go_to_window(&mut self, next: bool, window: &Window, cx: &mut Context<Self>) {
        if self.is_held() {
            return;
        }
        self.with_window(window, cx, move |cx, here| {
            if let Some(other) = arrange::window_beside(cx, here, next) {
                arrange::bring_forward(other, cx);
            }
        });
    }

    // ---- Insert and Delete -------------------------------------------------

    /// Ctrl+Shift+= and Ctrl+-: whole rows or columns are inserted or
    /// deleted at once; for other cells the dialog asks where the cells
    /// beside them go.
    fn open_cells_dialog(&mut self, insert: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let areas = self.state.areas();
        if areas
            .iter()
            .any(|a| a.is_whole_rows() || a.is_whole_columns())
        {
            self.edit_lines(insert, None, cx);
            return;
        }
        // Offered first is what moves the fewest cells, as in Excel.
        let tall = areas.last().is_some_and(|a| a.rows() > a.cols());
        let shift = if tall {
            Shift::Sideways
        } else {
            Shift::Vertically
        };
        self.open_form(Form::Cells(CellsDialog { insert, shift }), window, cx);
    }

    fn apply_cells(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::Cells(CellsDialog { insert, shift })) = self.forms.dialog else {
            return;
        };
        self.close_form(window, cx);
        match shift {
            Shift::Sideways => {
                self.refusable_in_a_moment(cx, |s| s.shift_cells(insert, Axis::Cols))
            }
            Shift::Vertically => {
                self.refusable_in_a_moment(cx, |s| s.shift_cells(insert, Axis::Rows))
            }
            Shift::Rows => self.edit_lines(insert, Some(Axis::Rows), cx),
            Shift::Columns => self.edit_lines(insert, Some(Axis::Cols), cx),
        }
    }

    pub(super) fn cells_panel(
        &self,
        d: CellsDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (title, sideways, vertically) = if d.insert {
            ("Insert", "Shift cells r&ight", "Shift cells &down")
        } else {
            ("Delete", "Shift cells &left", "Shift cells &up")
        };
        let choices = [
            (sideways, Shift::Sideways),
            (vertically, Shift::Vertically),
            ("Entire &row", Shift::Rows),
            ("Entire &column", Shift::Columns),
        ]
        .map(|(label, shift)| {
            dialog::choice(label, d.shift == shift, cx, move |this, _, cx| {
                if let Some(Form::Cells(d)) = &mut this.forms.dialog {
                    d.shift = shift;
                    cx.notify();
                }
            })
        });
        let choices = dialog::group(title, choices)
            .flex_col()
            .items_start()
            .gap_0p5();
        self.form_panel(title, CELLS_W, window, cx)
            .child(framed(title, choices))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_cells),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.apply_cells(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }

    // ---- Paste Name --------------------------------------------------------

    /// F3: the names there are, to put one into the entry. An entry in
    /// progress goes on under the dialog. Without names it does nothing,
    /// as in Excel.
    fn open_paste_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let names: Vec<SharedString> = self
            .state
            .names_to_use()
            .into_iter()
            .map(Into::into)
            .collect();
        if self.is_held() || names.is_empty() {
            return;
        }
        let form = Form::PasteName(PasteNameDialog { names, picked: 0 });
        self.show_form(form, None, window, cx);
    }

    fn apply_paste_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::PasteName(d)) = &self.forms.dialog else {
            return;
        };
        let name = d.names.get(d.picked).cloned();
        self.close_form(window, cx);
        if let Some(name) = name {
            self.update_at_once(cx, |s| s.use_in_formula(&name));
        }
    }

    fn step_paste_name(&mut self, down: bool, cx: &mut Context<Self>) {
        if let Some(Form::PasteName(d)) = &mut self.forms.dialog {
            d.picked = if down {
                (d.picked + 1).min(d.names.len().saturating_sub(1))
            } else {
                d.picked.saturating_sub(1)
            };
            cx.notify();
        }
    }

    pub(super) fn paste_name_panel(
        &self,
        d: &PasteNameDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let rows: Vec<_> = d
            .names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let picked = d.picked == i;
                let pick = move |this: &mut Self, cx: &mut Context<Self>| {
                    if let Some(Form::PasteName(d)) = &mut this.forms.dialog {
                        d.picked = i;
                        cx.notify();
                    }
                };
                let option = dialog::option(
                    div(),
                    i,
                    name.clone(),
                    picked,
                    picked,
                    cx,
                    move |this, _, cx| pick(this, cx),
                );
                controls::list_row(option, picked, false)
                    .truncate()
                    .child(name.clone())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            pick(this, cx);
                            if event.click_count >= 2 {
                                this.apply_paste_name(window, cx);
                            }
                        }),
                    )
            })
            .collect();
        let list = widgets::list_box("Names", LIST_H).children(rows);
        self.form_panel("Paste Name", LIST_W, window, cx)
            .child(
                column()
                    .gap_1()
                    .child(dialog::label("Paste &name"))
                    .child(list),
            )
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_paste_name),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &super::MoveUp, _, cx| {
                this.step_paste_name(false, cx);
            }))
            .on_action(cx.listener(|this, _: &super::MoveDown, _, cx| {
                this.step_paste_name(true, cx);
            }))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.apply_paste_name(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

/// Puts a maximized window back to the size it had.
fn restore(window: &Window) {
    #[cfg(target_os = "windows")]
    super::system_menu::restore(window);
    #[cfg(not(target_os = "windows"))]
    window.zoom_window();
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests;
