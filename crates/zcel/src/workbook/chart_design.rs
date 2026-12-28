//! Chart Design's commands on the selected chart: Add Chart Element's
//! menu, as Excel has it, Quick Layout's, the Chart Elements button beside
//! the chart, Switch Row/Column, and the Move Chart and Add Trendline
//! dialogs.
//! The grid makes the changes (`state/chart_design.rs`).

use std::rc::Rc;

use gpui::accesskit::{HasPopup, Role};
use gpui::{
    Action, Context, Div, Menu, MenuItem, MouseButton, MouseDownEvent, Pixels, Point, SharedString,
    Stateful, Window, actions, canvas, div, point, prelude::*, px,
};
use zcel_core::chart::{
    AxisPart, ChartElement, ChartPart, DataTable, ErrorChoice, LabelChoice, LabelPos, LegendPos,
    PlotLine, TitlePlace, TrendChoice,
};
use zcel_core::{SheetId, TextBuffer};

use super::a11y_shell::{Access, on_press};
use super::chrome::icon;
use super::dialog_field::{error_line, row};
use super::forms::Form;
use super::ribbon_actions::missing_item;
use super::text_input::TextTarget;
use super::theme::colors;
use super::tokens::{self, TokenStyle as _};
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

/// Arranges the selected chart as one of Quick Layout's, from 1.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct QuickLayout {
    pub layout: usize,
}

/// Shows or takes away a part of the selected chart, from the menu of the
/// Chart Elements button, which stays open.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct ToggleChartPart {
    pub part: ChartPart,
}

/// The side of the Chart Elements button, and how far it is from the
/// chart.
pub(super) const ELEMENTS_BUTTON: f32 = 26.;
pub(super) const ELEMENTS_GAP: f32 = 8.;

const DIALOG_W: f32 = 380.;
const CHOICE_W: f32 = 100.;
const FIELD_W: f32 = 230.;

/// The Chart Elements button, as the owner of its menu.
const ELEMENTS_OWNER: &str = "chart_elements_button";

/// Excel's Add Chart Element menu for a chart of `facts`: what zcel lacks
/// is listed and disabled, and an element the chart's kind cannot have
/// has its submenu disabled.
pub fn element_menu(facts: Option<&ChartFacts>) -> Vec<MenuItem> {
    use ChartElement::{
        Axis, AxisTitle, DataLabels, ErrorBars, Gridlines, Legend, Lines, MinorGridlines, Title,
        Trendline, UpDownBars,
    };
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
    // Those of the plots on the secondary axes, listed when there are any.
    let far = |first: Vec<MenuItem>, second: Vec<MenuItem>| {
        let second = facts.is_some_and(|f| f.secondary).then_some(second);
        first
            .into_iter()
            .chain(second.into_iter().flatten())
            .collect()
    };
    let (far_across, far_up) = if facts.is_some_and(|f| f.sideways) {
        (AxisPart::SecondaryValue, AxisPart::SecondaryCategory)
    } else {
        (AxisPart::SecondaryCategory, AxisPart::SecondaryValue)
    };
    // Only the places the kind has are listed.
    let places = [
        ("Center", LabelPos::Center),
        ("Left", LabelPos::Left),
        ("Right", LabelPos::Right),
        ("Above", LabelPos::Above),
        ("Below", LabelPos::Below),
        ("Inside End", LabelPos::InsideEnd),
        ("Inside Base", LabelPos::InsideBase),
        ("Outside End", LabelPos::OutsideEnd),
        ("Best Fit", LabelPos::BestFit),
    ]
    .map(|(name, pos)| (name, DataLabels(Some(LabelChoice::At(pos)))));
    let mut labels = vec![item("None", DataLabels(None))];
    if places.iter().any(|(_, e)| takes(*e)) {
        let there = places.into_iter().filter(|(_, e)| takes(*e));
        labels.extend(there.map(|(name, e)| item(name, e)));
    } else {
        labels.push(item("Show", DataLabels(Some(LabelChoice::Shown))));
    }
    let callout = DataLabels(Some(LabelChoice::Callout));
    labels.push(match takes(callout) {
        true => item("Data Callout", callout),
        false => missing_item("Data Callout"),
    });
    let axes = takes(Axis(AxisPart::Value));
    let table = |keys: bool| ChartElement::DataTable(Some(DataTable { keys }));
    vec![
        menu(
            "Axes",
            axes,
            far(
                vec![
                    item("Primary Horizontal", Axis(across)),
                    item("Primary Vertical", Axis(up)),
                ],
                vec![
                    item("Secondary Horizontal", Axis(far_across)),
                    item("Secondary Vertical", Axis(far_up)),
                ],
            ),
        ),
        menu(
            "Axis Titles",
            axes,
            far(
                vec![
                    item("Primary Horizontal", AxisTitle(across)),
                    item("Primary Vertical", AxisTitle(up)),
                ],
                vec![
                    item("Secondary Horizontal", AxisTitle(far_across)),
                    item("Secondary Vertical", AxisTitle(far_up)),
                ],
            ),
        ),
        menu(
            "Chart Title",
            true,
            vec![
                item("None", Title(None)),
                item("Above Chart", Title(Some(TitlePlace::Above))),
                item("Centered Overlay", Title(Some(TitlePlace::Overlay))),
            ],
        ),
        menu("Data Labels", takes(DataLabels(None)), labels),
        menu(
            "Data Table",
            takes(table(true)),
            vec![
                item("None", ChartElement::DataTable(None)),
                item("With Legend Keys", table(true)),
                item("No Legend Keys", table(false)),
            ],
        ),
        menu(
            "Error Bars",
            takes(ErrorBars(None)),
            vec![
                item("None", ErrorBars(None)),
                item(
                    "Standard Error",
                    ErrorBars(Some(ErrorChoice::StandardError)),
                ),
                item("Percentage", ErrorBars(Some(ErrorChoice::Percentage))),
                item(
                    "Standard Deviation",
                    ErrorBars(Some(ErrorChoice::StandardDeviation)),
                ),
            ],
        ),
        menu(
            "Gridlines",
            axes,
            far(
                vec![
                    // Horizontal lines are the upright axis'.
                    item("Primary Major Horizontal", Gridlines(up)),
                    item("Primary Major Vertical", Gridlines(across)),
                    item("Primary Minor Horizontal", MinorGridlines(up)),
                    item("Primary Minor Vertical", MinorGridlines(across)),
                ],
                vec![
                    item("Secondary Major Horizontal", Gridlines(far_up)),
                    item("Secondary Major Vertical", Gridlines(far_across)),
                    item("Secondary Minor Horizontal", MinorGridlines(far_up)),
                    item("Secondary Minor Vertical", MinorGridlines(far_across)),
                ],
            ),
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
            takes(Lines(PlotLine::None)),
            vec![
                item("None", Lines(PlotLine::None)),
                item("Drop Lines", Lines(PlotLine::Drop)),
                item("High-Low Lines", Lines(PlotLine::HighLow)),
                item("Series Lines", Lines(PlotLine::Series)),
            ],
        ),
        menu(
            "Trendline",
            takes(Trendline(None)),
            vec![
                item("None", Trendline(None)),
                item("Linear", Trendline(Some(TrendChoice::Linear))),
                item("Exponential", Trendline(Some(TrendChoice::Exponential))),
                item(
                    "Linear Forecast",
                    Trendline(Some(TrendChoice::LinearForecast)),
                ),
                item(
                    "Moving Average",
                    Trendline(Some(TrendChoice::MovingAverage)),
                ),
            ],
        ),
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

/// Quick Layout's menu for a chart of `facts`: Excel's layouts for its
/// kind, each with what it shows.
pub fn layout_menu(facts: Option<&ChartFacts>) -> Vec<MenuItem> {
    // With no chart to list them for, as the columns' without what they
    // show.
    let unsaid = vec![SharedString::default(); 11];
    let layouts = facts.map(|f| &f.layouts).filter(|l| !l.is_empty());
    layouts
        .unwrap_or(&unsaid)
        .iter()
        .enumerate()
        .map(|(i, shows)| {
            let layout = i + 1;
            let name = if shows.is_empty() {
                format!("Layout {layout}")
            } else {
                format!("Layout {layout}: {shows}")
            };
            MenuItem::action(name, QuickLayout { layout })
        })
        .collect()
}

/// The Add Trendline dialog: which of the chart's series it is of.
pub(super) struct AddTrendlineDialog {
    choice: TrendChoice,
    /// The series that can have one: their places in the chart and names.
    series: Vec<(usize, SharedString)>,
    at: usize,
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
        root.on_action(cx.listener(|this, action: &PickChartElement, window, cx| {
            let several = |wb: &Self| {
                let chart = wb.state.selected_chart();
                chart.is_some_and(|(_, c)| c.all_series().count() > 1)
            };
            match action.element {
                ChartElement::Trendline(Some(choice)) if several(this) => {
                    this.open_add_trendline(choice, window, cx);
                }
                element => this.make_chart(|s| s.pick_chart_element(element), cx),
            }
        }))
        .on_action(cx.listener(|this, action: &QuickLayout, _, cx| {
            this.make_chart(|s| s.lay_out_chart(action.layout), cx);
        }))
        .on_action(cx.listener(|this, action: &ToggleChartPart, window, cx| {
            this.toggle_chart_part(action.part, window, cx);
        }))
        .on_action(cx.listener(|this, _: &SwitchRowColumn, _, cx| {
            this.make_chart(|s| s.switch_chart(), cx);
        }))
        .on_action(cx.listener(|this, _: &MoveChart, window, cx| {
            this.open_move_chart(window, cx);
        }))
    }

    /// The Chart Elements button, at the right of the selected chart's top
    /// corner (or inside it, where there is no room beside it).
    pub(super) fn chart_elements_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = self.menu_from(ELEMENTS_OWNER);
        let press: super::a11y_shell::Press = Rc::new(|this, window, cx| {
            let at = this.drawings.elements_at;
            this.open_chart_elements(at, window, cx);
        });
        let entity = cx.entity().downgrade();
        let place = canvas(
            |_, _, _| {},
            move |bounds, (), _, cx| {
                let at = bounds.origin + point(bounds.size.width + px(4.), px(0.));
                entity.update(cx, |wb, _| wb.drawings.elements_at = at).ok();
            },
        )
        .absolute()
        .size_full();
        let button = Access::new(Role::Button, "Chart Elements")
            .description("Add, remove, or change chart elements such as the title, legend, gridlines, and data labels.")
            .popup(HasPopup::Menu)
            .expanded(open)
            .apply(div().id("chart-elements"));
        on_press(button, cx, press.clone())
            .w(px(ELEMENTS_BUTTON))
            .h(px(ELEMENTS_BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .radius_medium()
            .bg(colors::cell_bg())
            .border_1()
            .border_color(colors::grid_selection())
            .cursor_pointer()
            .occlude()
            .child(icon("add", tokens::ICON, colors::grid_selection()))
            .child(place)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    press(this, window, cx);
                }),
            )
    }

    /// Opens the button's menu at `at`: the chart's elements, those it
    /// shows ticked, and Add Chart Element's menu for the rest.
    fn open_chart_elements(&mut self, at: Point<Pixels>, _: &mut Window, cx: &mut Context<Self>) {
        let Some((_, chart)) = self.state.selected_chart().filter(|_| !self.is_modal()) else {
            return;
        };
        let mut items: Vec<MenuItem> = ChartPart::ALL
            .into_iter()
            .filter(|part| chart.takes_part(*part))
            .map(|part| {
                MenuItem::action(part.name(), ToggleChartPart { part })
                    .checked(chart.shows_part(part))
            })
            .collect();
        items.push(MenuItem::separator());
        items.push(MenuItem::submenu(Menu {
            name: "More Options".into(),
            items: element_menu(Some(&ChartFacts::read(&chart))),
            disabled: false,
        }));
        self.open_menu_from(ELEMENTS_OWNER, items, at, cx);
    }

    /// One of the button's ticks: the part shown or taken away, with the
    /// menu open again for the next.
    fn toggle_chart_part(&mut self, part: ChartPart, window: &mut Window, cx: &mut Context<Self>) {
        let chart = self.state.selected_chart().map(|(_, c)| c);
        let asks = part == ChartPart::Trendline
            && chart.is_some_and(|c| c.all_series().count() > 1 && !c.shows_part(part));
        if asks {
            self.open_add_trendline(TrendChoice::Linear, window, cx);
            return;
        }
        self.make_chart(|s| s.toggle_chart_part(part), cx);
        if !self.state.on_chart_sheet() {
            self.open_chart_elements(self.drawings.elements_at, window, cx);
        }
    }

    fn open_add_trendline(
        &mut self,
        choice: TrendChoice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, chart)) = self.state.selected_chart().filter(|_| !self.is_modal()) else {
            return;
        };
        let data = self.state.book.chart_data(self.state.sheet(), &chart);
        let names: Vec<SharedString> = data
            .plots
            .iter()
            .flatten()
            .map(|s| s.name.clone().into())
            .collect();
        let series: Vec<(usize, SharedString)> = chart
            .trend_series()
            .into_iter()
            .filter_map(|n| Some((n, names.get(n)?.clone())))
            .collect();
        if series.is_empty() {
            return;
        }
        let form = Form::AddTrendline(AddTrendlineDialog {
            choice,
            series,
            at: 0,
        });
        self.open_form(form, window, cx);
    }

    fn apply_add_trendline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::AddTrendline(d)) = &self.forms.dialog else {
            return;
        };
        let (n, choice) = (d.series[d.at].0, d.choice);
        self.close_form(window, cx);
        self.make_chart(|s| s.add_chart_trendline(n, choice), cx);
    }

    pub(super) fn add_trendline_panel(
        &self,
        d: &AddTrendlineDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let names: Vec<SharedString> = d.series.iter().map(|(_, n)| n.clone()).collect();
        let series = widgets::combo(
            "Add a Trendline based on Series",
            &names,
            Some(d.at),
            &[],
            FIELD_W,
            cx,
            |this, at, _, cx| {
                if let Some(Form::AddTrendline(d)) = &mut this.forms.dialog {
                    d.at = at;
                    cx.notify();
                }
            },
        );
        self.form_panel("Add Trendline", DIALOG_W, window, cx)
            .child("Add a Trendline based on Series:")
            .child(row().mt_2().child(series))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_add_trendline),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(
                cx.listener(|this, _: &Confirm, window, cx| this.apply_add_trendline(window, cx)),
            )
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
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
    use gpui::accesskit::Toggled;
    use zcel_core::chart::ChartType;
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    /// A window with three values in each of two columns charted.
    fn charted(cx: &mut TestAppContext) -> (gpui::Entity<Workbook>, &mut gpui::VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                for (r, row) in ["North South", "4 5", "7 6", "3 2"].iter().enumerate() {
                    for (c, text) in row.split(' ').enumerate() {
                        s.set_cell(CellRef::new(r as u32, c as u32), text).unwrap();
                    }
                }
                s.insert_chart(ChartType::Column).unwrap();
            });
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    #[gpui::test]
    fn data_callouts_are_picked_and_undone_in_one_step(cx: &mut TestAppContext) {
        let (wb, vcx) = charted(cx);
        let callouts = |wb: &Workbook| {
            let (_, chart) = wb.state.selected_chart().unwrap();
            let of = |s: &zcel_core::chart::Series| s.labels().is_some_and(|l| l.callout);
            chart.all_series().map(of).collect::<Vec<_>>()
        };
        let element = ChartElement::DataLabels(Some(LabelChoice::Callout));
        vcx.dispatch_action(PickChartElement { element });
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| assert_eq!(callouts(wb), [true, true]));
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.undo()));
        wb.read_with(vcx, |wb, _| assert_eq!(callouts(wb), [false, false]));
    }

    #[gpui::test]
    fn a_trendline_of_several_series_asks_which(cx: &mut TestAppContext) {
        let (wb, vcx) = charted(cx);
        let element = ChartElement::Trendline(Some(TrendChoice::LinearForecast));
        vcx.dispatch_action(PickChartElement { element });
        vcx.run_until_parked();
        let frame = seen::last_frame();
        let dialog = |a: &&Access| a.role == Role::Dialog && a.label == "Add Trendline";
        assert!(frame.iter().any(|a| dialog(&a)));
        wb.update(vcx, |wb, _| {
            if let Some(Form::AddTrendline(d)) = &mut wb.forms.dialog {
                assert_eq!(d.series.len(), 2);
                assert_eq!(d.series[1].1, "South");
                d.at = 1;
            }
        });
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(wb.forms.dialog.is_none());
            let (_, chart) = wb.state.selected_chart().unwrap();
            let trends: Vec<usize> = chart.all_series().map(|s| s.trendlines().len()).collect();
            assert_eq!(trends, [0, 1]);
        });
    }

    #[gpui::test]
    fn the_chart_elements_button_ticks_parts_and_stays_open(cx: &mut TestAppContext) {
        let (wb, vcx) = charted(cx);
        let frame = seen::last_frame();
        let button = |a: &&Access| a.role == Role::Button && a.label == "Chart Elements";
        assert!(frame.iter().any(|a| button(&a)));
        // The chart itself is named too.
        let chart = frame.iter().find(|a| a.label == "Chart 1").unwrap();
        assert_eq!((chart.role, chart.selected), (Role::Image, Some(true)));
        // It is away while the chart is pressed, and back once let go.
        let (id, _) = wb.read_with(vcx, |wb, _| wb.state.selected_chart().unwrap());
        vcx.update(|window, cx| {
            wb.update(cx, |wb, cx| {
                let event = MouseDownEvent::default();
                wb.drawing_mouse_down(id, None, &event, window, cx);
                cx.notify();
            });
        });
        vcx.run_until_parked();
        assert!(!seen::last_frame().iter().any(|a| button(&a)));
        wb.update(vcx, |wb, cx| wb.end_drag((false, false), cx));
        vcx.run_until_parked();
        assert!(seen::last_frame().iter().any(|a| button(&a)));
        vcx.update(|window, cx| {
            wb.update(cx, |wb, cx| {
                let at = wb.drawings.elements_at;
                wb.open_chart_elements(at, window, cx);
            });
        });
        let part = ChartPart::DataLabels;
        vcx.dispatch_action(ToggleChartPart { part });
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(wb.state.selected_chart().unwrap().1.shows_part(part));
            assert!(wb.menu_from(ELEMENTS_OWNER));
        });
        let frame = seen::last_frame();
        let ticked = |name: &str| {
            let on = |a: &&Access| a.role == Role::MenuItemCheckBox && a.label == name;
            frame.iter().any(|a| on(&a))
        };
        assert!(ticked("Data Labels") && ticked("Legend"));
        assert!(!ticked("Data Table"));
        vcx.dispatch_action(QuickLayout { layout: 7 });
        wb.read_with(vcx, |wb, _| {
            let (_, chart) = wb.state.selected_chart().unwrap();
            assert!(chart.value_axis.minor_gridlines && !chart.shows_part(part));
        });
    }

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
