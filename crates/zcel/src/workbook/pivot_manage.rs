//! What the Actions group of PivotTable Analyze does with a pivot table
//! as a whole (Clear, Select, Move PivotTable), and Change Data Source:
//! their commands, menu items and two dialogs, laid out as Excel's.

use gpui::{Action, Context, Div, Menu, MenuItem, Window, actions, prelude::*, px};
use zcel_core::{PivotPart, TextBuffer};

use super::dialog_field::{column, disabled_field, heading, labelled, row};
use super::pivot_dialogs::{FieldDialogs, PivotPanel};
use super::{Workbook, dialog, widgets};
use crate::state::BoxStyle;

actions!(
    zcel,
    [ClearPivot, ClearPivotFilters, MovePivot, ChangePivotSource]
);

/// Selects a part of the pivot table at the active cell.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct SelectPivot {
    pub part: PivotPart,
}

const MOVE_W: f32 = 340.;
const SOURCE_W: f32 = 397.;
/// How far a group's controls are set in from its heading.
const INSET: f32 = 10.;

/// Which of the two dialogs is open.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asks {
    /// Move PivotTable: where to, a new sheet or a cell.
    Place { new_sheet: bool },
    /// Change PivotTable Data Source.
    Source,
}

/// Move PivotTable or Change PivotTable Data Source.
pub(super) struct ManageDialog {
    pub(super) index: usize,
    pub(super) name: String,
    /// Location, or Table/Range.
    pub(super) text: TextBuffer,
    asks: Asks,
    pub(super) error: Option<String>,
}

/// The items of Clear.
pub fn clear_items() -> Vec<MenuItem> {
    vec![
        MenuItem::action("Clear All", ClearPivot),
        MenuItem::action("Clear Filters", ClearPivotFilters),
    ]
}

/// The items of Select.
pub fn select_items() -> Vec<MenuItem> {
    [
        ("Labels and Values", PivotPart::LabelsAndValues),
        ("Values", PivotPart::Values),
        ("Labels", PivotPart::Labels),
        ("Entire PivotTable", PivotPart::Entire),
    ]
    .into_iter()
    .map(|(name, part)| MenuItem::action(name, SelectPivot { part }))
    .collect()
}

/// The items of the menu bar's and the cell menu's PivotTable menus.
pub(super) fn menu_items() -> Vec<MenuItem> {
    let menu = |name: &'static str, items| {
        MenuItem::submenu(Menu {
            disabled: false,
            name: name.into(),
            items,
        })
    };
    vec![
        menu("Clear", clear_items()),
        menu("Select", select_items()),
        MenuItem::action("Move PivotTable\u{2026}", MovePivot),
        MenuItem::action("Change Data Source\u{2026}", ChangePivotSource),
    ]
}

impl Workbook {
    pub(super) fn on_pivot_manage_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ClearPivot, _, cx| {
            let mut result = Ok(());
            this.update(cx, |s| result = s.clear_pivot());
            this.pivot_notice(result.map(|()| None), cx);
        }))
        .on_action(cx.listener(|this, _: &ClearPivotFilters, _, cx| {
            let mut result = Ok(());
            this.update(cx, |s| result = s.clear_pivot_filters());
            this.pivot_notice(result.map(|()| None), cx);
        }))
        .on_action(cx.listener(|this, action: &SelectPivot, _, cx| {
            let mut result = Ok(());
            this.update(cx, |s| result = s.select_pivot_part(action.part));
            this.pivot_notice(result.map(|()| None), cx);
        }))
        .on_action(cx.listener(|this, _: &MovePivot, window, cx| {
            this.open_pivot_manage(Asks::Place { new_sheet: false }, window, cx);
        }))
        .on_action(cx.listener(|this, _: &ChangePivotSource, window, cx| {
            this.open_pivot_manage(Asks::Source, window, cx);
        }))
    }

    fn open_pivot_manage(&mut self, asks: Asks, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let Some(index) = self.state.pivot_in_hand() else {
            let none = "Select a cell in a PivotTable first".to_owned();
            self.pivot_notice(Err(none), cx);
            return;
        };
        let text = match asks {
            Asks::Place { .. } => self.state.pivot_location_text(index),
            Asks::Source => self.state.pivot_data_text(index),
        };
        let mut text = TextBuffer::new(text);
        text.select_all();
        self.pivots.fields = FieldDialogs {
            manage: Some(ManageDialog {
                index,
                name: self.state.book.pivot_tables()[index].name.clone(),
                text,
                asks,
                error: None,
            }),
            ..FieldDialogs::default()
        };
        window.focus(&self.pivots.focus, cx);
        cx.notify();
    }

    fn apply_pivot_manage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.pivots.fields.manage.as_ref() else {
            return;
        };
        let (index, asks, text) = (d.index, d.asks, d.text.text().to_owned());
        let mut result = Ok(());
        self.apply(cx, |s| {
            result = match asks {
                Asks::Place { new_sheet } => {
                    s.move_pivot(index, (!new_sheet).then_some(text.as_str()))
                }
                Asks::Source => s.change_pivot_source(index, &text),
            };
        });
        match result {
            Ok(()) => self.close_field_dialogs(window, cx),
            Err(e) => {
                if let Some(d) = &mut self.pivots.fields.manage {
                    d.error = Some(e);
                }
                cx.notify();
            }
        }
    }

    fn move_to_new_sheet(&mut self, new_sheet: bool, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.pivots.fields.manage {
            d.asks = Asks::Place { new_sheet };
            d.error = None;
            cx.notify();
        }
    }

    pub(super) fn manage_panel(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let d = self.pivots.fields.manage.as_ref()?;
        let inset = || column().pl(px(INSET)).gap_0p5();
        let (title, width, body) = match d.asks {
            Asks::Place { new_sheet } => {
                let mut new = dialog::choice("&New Worksheet", new_sheet, cx, |this, _, cx| {
                    this.move_to_new_sheet(true, cx);
                });
                let mut existing =
                    dialog::choice("&Existing Worksheet", !new_sheet, cx, |this, _, cx| {
                        this.move_to_new_sheet(false, cx);
                    });
                dialog::join([&mut new, &mut existing]);
                let (label, place) = if new_sheet {
                    (
                        widgets::disabled_label("&Location:"),
                        disabled_field("Location", d.text.text().to_owned()),
                    )
                } else {
                    (
                        dialog::label("&Location:"),
                        self.pivot_box("Location", &d.text, 0, BoxStyle::CELLS.named(), window, cx),
                    )
                };
                let place = row().child(labelled(label, 56.)).child(place.flex_1());
                let body = column()
                    .gap_2()
                    .child(heading("Choose where you want the PivotTable to be moved"))
                    .child(inset().child(new).child(existing).child(place));
                ("Move PivotTable", MOVE_W, body)
            }
            Asks::Source => {
                let label = dialog::label("&Table/Range:");
                let source = self.pivot_box(
                    "Table/Range",
                    &d.text,
                    0,
                    BoxStyle::CELLS.named(),
                    window,
                    cx,
                );
                let source = row().child(labelled(label, 77.)).child(source.flex_1());
                let body = column()
                    .gap_2()
                    .child(heading("Choose the data that you want to analyze"))
                    .child(inset().child(source));
                ("Change PivotTable Data Source", SOURCE_W, body)
            }
        };
        let frame = PivotPanel {
            title: title.into(),
            width,
            error: d.error.clone(),
            ok: Self::apply_pivot_manage,
        };
        let buttons = dialog::buttons([
            dialog::default_button("OK", cx, Self::apply_pivot_manage),
            dialog::button("Cancel", cx, Self::close_field_dialogs),
        ]);
        Some(self.pivot_panel(frame, body, buttons, window, cx))
    }
}
