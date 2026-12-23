//! Chart Design's commands on the selected chart: Add Chart Element's
//! menu, as Excel has it, Switch Row/Column, and the Move Chart dialog.
//! The grid makes the changes (`state/chart_design.rs`).

use gpui::{
    Action, Context, Div, Menu, MenuItem, SharedString, Stateful, Window, actions, div, prelude::*,
    px,
};
use zcel_core::chart::{AxisPart, ChartElement, DataTable, LegendPos, PlotLine};
use zcel_core::{SheetId, TextBuffer};

use super::dialog_field::{error_line, row};
use super::forms::Form;
use super::ribbon_actions::missing_item;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, dialog, widgets};
use crate::ribbon::facts::ChartFacts;
use crate::state::ChartPlace;

actions!(zcel, [SwitchRowColumn, MoveChart]);

/// Picks one of Add Chart Element's elements for the selected chart.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct PickChartElement {
    pub element: ChartElement,
}

const DIALOG_W: f32 = 380.;
const CHOICE_W: f32 = 100.;
const FIELD_W: f32 = 230.;

/// Excel's Add Chart Element menu for a chart of `facts`: what zcel lacks
/// is listed and disabled, and an element the chart's kind cannot have
/// has its submenu disabled.
pub fn element_menu(facts: Option<&ChartFacts>) -> Vec<MenuItem> {
    use ChartElement::{Axis, AxisTitle, Gridlines, Legend, Lines, Title, UpDownBars};
    let takes = |e: ChartElement| facts.is_some_and(|f| f.takes.contains(&e));
    let item = |name: &'static str, element: ChartElement| {
        if !takes(element) {
            return missing_item(name);
        }
        let shown = facts.is_some_and(|f| f.shows.contains(&element));
        MenuItem::action(name, PickChartElement { element }).checked(shown)
    };
    let menu = |name: &'static str, enabled: bool, items: Vec<MenuItem>| {
        MenuItem::submenu(Menu {
            name: name.into(),
            items,
            disabled: !enabled,
        })
    };
    // The horizontal axis of a bar chart is its value axis.
    let (across, up) = if facts.is_some_and(|f| f.sideways) {
        (AxisPart::Value, AxisPart::Category)
    } else {
        (AxisPart::Category, AxisPart::Value)
    };
    let axes = takes(Axis(AxisPart::Value));
    let table = |keys: bool| ChartElement::DataTable(Some(DataTable { keys }));
    vec![
        menu(
            "Axes",
            axes,
            vec![
                item("Primary Horizontal", Axis(across)),
                item("Primary Vertical", Axis(up)),
            ],
        ),
        menu(
            "Axis Titles",
            axes,
            vec![
                item("Primary Horizontal", AxisTitle(across)),
                item("Primary Vertical", AxisTitle(up)),
            ],
        ),
        menu(
            "Chart Title",
            true,
            vec![
                item("None", Title(false)),
                item("Above Chart", Title(true)),
                missing_item("Centered Overlay"),
            ],
        ),
        missing_item("Data Labels"),
        menu(
            "Data Table",
            takes(table(true)),
            vec![
                item("None", ChartElement::DataTable(None)),
                item("With Legend Keys", table(true)),
                item("No Legend Keys", table(false)),
            ],
        ),
        missing_item("Error Bars"),
        menu(
            "Gridlines",
            axes,
            vec![
                // Horizontal lines are the upright axis'.
                item("Primary Major Horizontal", Gridlines(up)),
                item("Primary Major Vertical", Gridlines(across)),
                missing_item("Primary Minor Horizontal"),
                missing_item("Primary Minor Vertical"),
            ],
        ),
        menu(
            "Legend",
            true,
            vec![
                item("None", Legend(None)),
                item("Right", Legend(Some(LegendPos::Right))),
                item("Top", Legend(Some(LegendPos::Top))),
                item("Left", Legend(Some(LegendPos::Left))),
                item("Bottom", Legend(Some(LegendPos::Bottom))),
            ],
        ),
        menu(
            "Lines",
            takes(Lines(PlotLine::Drop)),
            vec![
                item("None", Lines(PlotLine::None)),
                item("Drop Lines", Lines(PlotLine::Drop)),
                item("High-Low Lines", Lines(PlotLine::HighLow)),
            ],
        ),
        missing_item("Trendline"),
        menu(
            "Up/Down Bars",
            takes(UpDownBars(true)),
            vec![
                item("None", UpDownBars(false)),
                item("Up/Down Bars", UpDownBars(true)),
            ],
        ),
        MenuItem::separator(),
        MenuItem::action("Edit Chart\u{2026}", super::charts::EditChart),
    ]
}

/// The Move Chart dialog.
pub(super) struct MoveChartDialog {
    /// To a sheet of its own, named as typed; else to a worksheet.
    new_sheet: bool,
    name: TextBuffer,
    /// The worksheets, and which is chosen.
    sheets: Vec<(SheetId, SharedString)>,
    at: usize,
    error: Option<String>,
}

impl MoveChartDialog {
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        self.new_sheet.then_some(&mut self.name)
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.new_sheet.then_some(&self.name)
    }
}

impl Workbook {
    pub(super) fn chart_design_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, action: &PickChartElement, _, cx| {
            this.make_chart(|s| s.pick_chart_element(action.element), cx);
        }))
        .on_action(cx.listener(|this, _: &SwitchRowColumn, _, cx| {
            this.make_chart(|s| s.switch_chart(), cx);
        }))
        .on_action(cx.listener(|this, _: &MoveChart, window, cx| {
            this.open_move_chart(window, cx);
        }))
    }

    /// Opens on where the chart is: Excel's choices, with a name for a
    /// new sheet ready.
    fn open_move_chart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || self.state.selected_chart().is_none() {
            return;
        }
        let book = &self.state.book;
        let here = self.state.sheet();
        let whole = book.is_chart_sheet(here);
        let sheets: Vec<(SheetId, SharedString)> = book
            .visible_sheet_ids()
            .into_iter()
            .filter(|s| !book.is_chart_sheet(*s))
            .map(|s| (s, book.sheet_name(s).to_owned().into()))
            .collect();
        let mut name = TextBuffer::new(if whole {
            book.sheet_name(here).to_owned()
        } else {
            book.next_chart_sheet_name()
        });
        name.select_all();
        let form = Form::MoveChart(MoveChartDialog {
            new_sheet: whole,
            name,
            at: sheets.iter().position(|(s, _)| *s == here).unwrap_or(0),
            sheets,
            error: None,
        });
        self.open_form(form, window, cx);
    }

    fn edit_move_chart(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut MoveChartDialog)) {
        if let Some(Form::MoveChart(d)) = &mut self.forms.dialog {
            f(d);
            d.error = None;
            cx.notify();
        }
    }

    /// OK: moves the chart, or says why the name will not do and keeps the
    /// dialog.
    fn apply_move_chart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::MoveChart(d)) = &self.forms.dialog else {
            return;
        };
        let place = if d.new_sheet {
            ChartPlace::NewSheet(d.name.text().trim().to_owned())
        } else {
            match d.sheets.get(d.at) {
                Some((sheet, _)) => ChartPlace::ObjectIn(*sheet),
                None => return,
            }
        };
        let mut result = Ok(());
        self.apply(cx, |s| result = s.move_chart(place));
        match result {
            Ok(()) => self.close_form(window, cx),
            Err(why) => {
                if let Some(Form::MoveChart(d)) = &mut self.forms.dialog {
                    d.error = Some(why);
                    d.name.select_all();
                }
                cx.notify();
            }
        }
    }

    pub(super) fn move_chart_panel(
        &self,
        d: &MoveChartDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let choice = |label: &'static str, new: bool, cx: &mut Context<Self>| {
            div().w(px(CHOICE_W)).child(dialog::choice(
                label,
                d.new_sheet == new,
                cx,
                move |this, _, cx| this.edit_move_chart(cx, |d| d.new_sheet = new),
            ))
        };
        let new_sheet = choice("New &sheet:", true, cx);
        let name = self
            .dialog_field(
                TextTarget::Form,
                "New sheet name",
                d.name.text(),
                d.new_sheet,
                false,
                window,
                cx,
                |this, _, cx| {
                    this.edit_move_chart(cx, |d| {
                        d.new_sheet = true;
                        d.name.select_all();
                    });
                },
            )
            .w(px(FIELD_W));
        let object = choice("&Object in:", false, cx);
        let names: Vec<SharedString> = d.sheets.iter().map(|(_, n)| n.clone()).collect();
        let sheets = widgets::combo(
            "Object in sheet",
            &names,
            Some(d.at),
            &[],
            FIELD_W,
            cx,
            |this, at, _, cx| {
                this.edit_move_chart(cx, |d| {
                    d.new_sheet = false;
                    d.at = at;
                });
            },
        );
        self.form_panel("Move Chart", DIALOG_W, window, cx)
            .child("Choose where you want the chart to be placed:")
            .child(row().mt_2().child(new_sheet).child(name))
            .child(row().mt_2().child(object).child(sheets))
            .children(error_line(d.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_move_chart),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(
                cx.listener(|this, _: &Confirm, window, cx| this.apply_move_chart(window, cx)),
            )
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use gpui::accesskit::{Role, Toggled};
    use zcel_core::chart::ChartType;
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    #[gpui::test]
    fn move_chart_opens_on_the_charts_sheet_and_takes_a_name(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                for (r, text) in ["Sales", "4", "7"].iter().enumerate() {
                    s.set_cell(CellRef::new(r as u32, 0), text).unwrap();
                }
                s.insert_chart(ChartType::Column).unwrap();
            });
        });
        let element = ChartElement::Lines(PlotLine::Drop);
        vcx.dispatch_action(PickChartElement { element });
        vcx.dispatch_action(MoveChart);
        vcx.run_until_parked();
        let frame = seen::last_frame();
        let of = |role: Role, name: &str| {
            frame
                .iter()
                .find(|a| a.role == role && a.label == name)
                .unwrap_or_else(|| panic!("no {name}"))
        };
        of(Role::Dialog, "Move Chart");
        assert_eq!(
            of(Role::RadioButton, "Object in:").toggled,
            Some(Toggled::True)
        );
        let sheets = of(Role::ComboBox, "Object in sheet");
        assert_eq!(sheets.value.as_deref(), Some("Sheet1"));
        // Excel's letters: S picks the new sheet, whose name is typed.
        vcx.simulate_keystrokes("alt-s");
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| {
            wb.edit_move_chart(cx, |d| d.name = TextBuffer::new("Sheet1".to_owned()));
        });
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let error = wb.read_with(vcx, |wb, _| match &wb.forms.dialog {
            Some(Form::MoveChart(d)) => d.error.clone(),
            _ => None,
        });
        assert!(error.is_some(), "the name is taken");
        wb.update(vcx, |wb, cx| {
            wb.edit_move_chart(cx, |d| d.name = TextBuffer::new("Chart1".to_owned()));
        });
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(wb.forms.dialog.is_none());
            assert!(wb.state.on_chart_sheet());
        });
    }
}
