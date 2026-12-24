//! Data > What-If Analysis > Scenario Manager: the list of the sheet's
//! scenarios and the dialogs its buttons open, each in the list's place
//! until it is done. The grid does the work (`state/scenarios.rs`).
//! Boxes that take cells take them pointed at on the grid.

use gpui::{
    Context, Div, ScrollHandle, SharedString, Stateful, Window, actions, div, prelude::*, px,
};
use zcel_core::{CellRef, Scenario, Scenarios, SheetId, TextBuffer};

use super::data_tools::DataDialog;
use super::dialog_field::{
    column, disabled_choice, disabled_field, error_line, framed, labelled, row,
};
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, dialog, styling, widgets};
use crate::state::{cells_reference, comment_author};

actions!(zcel, [ScenarioManager]);

const WIDTH: f32 = 400.;
const VALUES_W: f32 = 330.;
const FIELD_W: f32 = 280.;
const VALUE_W: f32 = 150.;
const LIST_H: f32 = 140.;
const COMMENT_H: f32 = 56.;
/// As high as five values, which Excel shows at a time.
const VALUES_H: f32 = 150.;

/// The boxes of Add Scenario and Edit Scenario.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Name,
    Cells,
    Comment,
}

/// Add Scenario, or Edit Scenario with a place in the list.
#[derive(Debug, Clone)]
struct Editing {
    at: Option<usize>,
    name: TextBuffer,
    cells: TextBuffer,
    comment: TextBuffer,
    locked: bool,
    hidden: bool,
    field: Field,
}

impl Editing {
    fn text_of(&self, field: Field) -> &TextBuffer {
        match field {
            Field::Name => &self.name,
            Field::Cells => &self.cells,
            Field::Comment => &self.comment,
        }
    }

    fn buffer_mut(&mut self) -> &mut TextBuffer {
        match self.field {
            Field::Name => &mut self.name,
            Field::Cells => &mut self.cells,
            Field::Comment => &mut self.comment,
        }
    }

    fn enter(&mut self, field: Field) {
        self.field = field;
        self.buffer_mut().select_all();
    }
}

/// Scenario Values: a box for each changing cell.
struct Values {
    /// What the page before was confirmed with, to go back to.
    editing: Editing,
    /// Each cell, what it is called, and its value.
    cells: Vec<(CellRef, SharedString, TextBuffer)>,
    field: usize,
    scroll: ScrollHandle,
}

enum Page {
    List,
    Edit(Editing),
    Values(Values),
    /// Merge Scenarios, with the sheet chosen.
    Merge(Option<SheetId>),
    /// Scenario Summary, with its result cells.
    Summary(TextBuffer),
}

pub(super) struct ScenarioForm {
    page: Page,
    /// The scenario chosen in the list, by its place among the sheet's.
    picked: Option<usize>,
    error: Option<String>,
}

impl ScenarioForm {
    pub(super) fn takes_cells(&self) -> bool {
        match &self.page {
            Page::Edit(d) => d.field == Field::Cells,
            Page::Summary(_) => true,
            _ => false,
        }
    }

    pub(super) fn buffer_mut(&mut self) -> Option<&mut TextBuffer> {
        match &mut self.page {
            Page::Edit(d) => Some(d.buffer_mut()),
            Page::Values(d) => d.cells.get_mut(d.field).map(|(.., b)| b),
            Page::Summary(results) => Some(results),
            Page::List | Page::Merge(_) => None,
        }
    }

    pub(super) fn buffer(&self) -> Option<&TextBuffer> {
        match &self.page {
            Page::Edit(d) => Some(d.text_of(d.field)),
            Page::Values(d) => d.cells.get(d.field).map(|(.., b)| b),
            Page::Summary(results) => Some(results),
            Page::List | Page::Merge(_) => None,
        }
    }
}

/// Today as Excel writes it in names and comments.
fn today() -> String {
    let now = zcel_core::format::local_now();
    format!("{}/{}/{}", now.month, now.day, now.year)
}

impl Workbook {
    pub(super) fn on_scenario_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ScenarioManager, window, cx| {
            let form = ScenarioForm {
                page: Page::List,
                picked: this.scenario_to_pick(this.state.scenarios().current),
                error: None,
            };
            this.open_data_dialog(DataDialog::Scenarios(Box::new(form)), window, cx);
        }))
    }

    /// `index` when it is listed, else the first that is.
    fn scenario_to_pick(&self, index: Option<usize>) -> Option<usize> {
        let listed = self.state.listed_scenarios();
        index
            .filter(|i| listed.contains(i))
            .or_else(|| listed.first().copied())
    }

    fn scenario_form(&mut self) -> Option<&mut ScenarioForm> {
        match self.data_ui.dialog.as_mut()? {
            DataDialog::Scenarios(d) => Some(d),
            _ => None,
        }
    }

    fn change_scenarios(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut ScenarioForm)) {
        if let Some(d) = self.scenario_form() {
            d.error = None;
            change(d);
        }
        cx.notify();
    }

    /// Opens `page` in place of the one shown, its first box ready.
    fn scenario_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.data_dialog_home(cx);
        self.change_scenarios(cx, |d| d.page = page);
        self.dialog_keys.enter_field();
        window.focus(&self.data_ui.focus, cx);
    }

    /// Back to the list, with the scenario at `pick` chosen.
    fn scenario_list(&mut self, pick: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let picked = self.scenario_to_pick(pick);
        self.change_scenarios(cx, |d| d.picked = picked);
        self.scenario_page(Page::List, window, cx);
    }

    /// Runs `work` on the grid; whether it was done. What it refuses is
    /// said in the dialog.
    fn scenario_work(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce(&mut crate::state::GridState) -> Result<(), String>,
    ) -> bool {
        self.data_dialog_home(cx);
        let mut result = Ok(());
        self.apply(cx, |s| result = work(s));
        let done = result.is_ok();
        self.change_scenarios(cx, |d| d.error = result.err());
        done
    }

    fn add_scenario(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selection = self.state.selection();
        let cells = if selection.rows().saturating_mul(selection.cols()) <= 32 {
            self.absolute_reference(selection, false)
        } else {
            self.absolute_reference(zcel_core::CellRange::single(self.state.active()), false)
        };
        let comment = format!("Created by {} on {}", comment_author(), today());
        let page = Page::Edit(Editing {
            at: None,
            name: TextBuffer::default(),
            cells: TextBuffer::new(cells),
            comment: TextBuffer::new(comment),
            locked: true,
            hidden: false,
            field: Field::Name,
        });
        self.scenario_page(page, window, cx);
    }

    fn picked_scenario(&mut self) -> Option<(usize, Scenario)> {
        let at = self.scenario_form()?.picked?;
        let scenario = self.state.scenarios().list.get(at)?.clone();
        Some((at, scenario))
    }

    fn edit_scenario(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((at, scenario)) = self.picked_scenario() else {
            return;
        };
        let modified = format!("Modified by {} on {}", comment_author(), today());
        let comment = match scenario.comment.as_str() {
            "" => modified,
            comment if comment.ends_with(&modified) => comment.to_owned(),
            comment => format!("{comment}\n{modified}"),
        };
        let mut editing = Editing {
            at: Some(at),
            name: TextBuffer::new(scenario.name),
            cells: TextBuffer::new(cells_reference(scenario.cells.iter().map(|(at, _)| *at))),
            comment: TextBuffer::new(comment),
            locked: scenario.locked,
            hidden: scenario.hidden,
            field: Field::Name,
        };
        editing.enter(Field::Name);
        self.scenario_page(Page::Edit(editing), window, cx);
    }

    fn delete_picked_scenario(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((at, _)) = self.picked_scenario() else {
            return;
        };
        if self.scenario_work(cx, |s| s.delete_scenario(at)) {
            let next = self.state.scenarios().current;
            self.scenario_list(next, window, cx);
        }
    }

    fn show_picked_scenario(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some((at, _)) = self.picked_scenario() {
            self.scenario_work(cx, |s| s.show_scenario(at));
        }
    }

    /// OK in Add Scenario and Edit Scenario: on to the values.
    fn confirm_scenario(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.data_dialog_home(cx);
        let Some(ScenarioForm {
            page: Page::Edit(d),
            ..
        }) = self.scenario_form()
        else {
            return;
        };
        let editing = d.clone();
        let refuse = |this: &mut Self, field, error, cx: &mut Context<Self>| {
            this.change_scenarios(cx, |d| {
                if let Page::Edit(e) = &mut d.page {
                    e.enter(field);
                }
                d.error = Some(error);
            });
        };
        let name = editing.name.text();
        if let Err(e) = self.state.check_scenario_name(editing.at, name) {
            return refuse(self, Field::Name, e, cx);
        }
        let cells = match self.state.scenario_cells(editing.cells.text()) {
            Ok(cells) => cells,
            Err(e) => return refuse(self, Field::Cells, e, cx),
        };
        // A cell the scenario has already starts with its value there.
        let had = editing
            .at
            .and_then(|at| self.state.scenarios().list.get(at).cloned())
            .unwrap_or_default();
        let cells = cells
            .into_iter()
            .map(|at| {
                let value = match had.cells.iter().find(|(cell, _)| *cell == at) {
                    Some((_, value)) => value.clone(),
                    None => self.state.scenario_value(at),
                };
                (
                    at,
                    self.state.scenario_label(at).into(),
                    TextBuffer::new(value),
                )
            })
            .collect();
        let mut values = Values {
            editing,
            cells,
            field: 0,
            scroll: ScrollHandle::new(),
        };
        if let Some((.., b)) = values.cells.first_mut() {
            b.select_all();
        }
        self.scenario_page(Page::Values(values), window, cx);
    }

    /// OK, or with `more` Add, in Scenario Values: the scenario is kept.
    fn confirm_scenario_values(&mut self, more: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ScenarioForm {
            page: Page::Values(d),
            ..
        }) = self.scenario_form()
        else {
            return;
        };
        let editing = d.editing.clone();
        let cells = d
            .cells
            .iter()
            .map(|(at, _, value)| (*at, value.text().to_owned()))
            .collect();
        let before = editing
            .at
            .and_then(|at| self.state.scenarios().list.get(at).cloned());
        let scenario = Scenario {
            name: editing.name.text().trim().to_owned(),
            cells,
            comment: editing.comment.text().to_owned(),
            user: before.map_or_else(comment_author, |s| s.user),
            locked: editing.locked,
            hidden: editing.hidden,
        };
        if self.scenario_work(cx, |s| s.put_scenario(editing.at, scenario)) {
            if more {
                self.add_scenario(window, cx);
            } else {
                let current = self.state.scenarios().current;
                self.scenario_list(current, window, cx);
            }
        }
    }

    fn merge_scenarios(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = self.state.sheets_with_scenarios();
        let first = first
            .iter()
            .find(|(.., count)| *count > 0)
            .or(first.first())
            .map(|(id, ..)| *id);
        self.scenario_page(Page::Merge(first), window, cx);
    }

    fn confirm_scenario_merge(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ScenarioForm {
            page: Page::Merge(Some(from)),
            picked,
            ..
        }) = self.scenario_form()
        else {
            return;
        };
        let (from, picked) = (*from, *picked);
        if self.scenario_work(cx, |s| s.merge_scenarios(from, &today())) {
            self.scenario_list(picked, window, cx);
        }
    }

    fn summarize_scenarios(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut results = TextBuffer::new(self.state.scenario_results());
        results.select_all();
        self.scenario_page(Page::Summary(results), window, cx);
    }

    fn confirm_scenario_summary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ScenarioForm {
            page: Page::Summary(results),
            ..
        }) = self.scenario_form()
        else {
            return;
        };
        let results = results.text().to_owned();
        self.data_dialog_home(cx);
        let mut made = Ok(());
        self.apply(cx, |s| {
            made = s.scenario_summary(&results, |text, style| {
                styling::styled_text_width(window, text, style)
            });
        });
        match made {
            Ok(()) => {
                // Its sheet is shown, not the one the dialog was for.
                self.data_ui.dialog = None;
                window.focus(&self.focus, cx);
                cx.notify();
            }
            Err(e) => self.change_scenarios(cx, |d| d.error = Some(e)),
        }
    }

    /// Cancel: a page goes back to the list, and the list closes.
    fn cancel_scenarios(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.scenario_form() else {
            return;
        };
        let picked = form.picked;
        if matches!(form.page, Page::List) {
            self.close_data_dialog(window, cx);
        } else {
            self.scenario_list(picked, window, cx);
        }
    }

    /// Enter: what the page's default button does.
    fn confirm_scenarios(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.scenario_form() else {
            return;
        };
        match &form.page {
            Page::List if form.picked.is_some() => self.show_picked_scenario(window, cx),
            Page::List => self.add_scenario(window, cx),
            Page::Edit(_) => self.confirm_scenario(window, cx),
            Page::Values(_) => self.confirm_scenario_values(false, window, cx),
            Page::Merge(_) => self.confirm_scenario_merge(window, cx),
            Page::Summary(_) => self.confirm_scenario_summary(window, cx),
        }
    }

    pub(super) fn render_scenarios(
        &self,
        d: &ScenarioForm,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let (title, width) = match &d.page {
            Page::List => ("Scenario Manager", WIDTH),
            Page::Edit(e) if e.at.is_some() => ("Edit Scenario", WIDTH),
            Page::Edit(_) => ("Add Scenario", WIDTH),
            Page::Values(_) => ("Scenario Values", VALUES_W),
            Page::Merge(_) => ("Merge Scenarios", VALUES_W),
            Page::Summary(_) => ("Scenario Summary", VALUES_W),
        };
        let panel = dialog::panel(title, width, self.bar_height() + 24., window, cx);
        let error = error_line(d.error.as_deref());
        let panel = match &d.page {
            Page::List => self.scenario_list_page(panel, d.picked, error, cx),
            Page::Edit(e) => self.scenario_edit_page(panel, e, error, window, cx),
            Page::Values(v) => self.scenario_values_page(panel, v, error, window, cx),
            Page::Merge(from) => self.scenario_merge_page(panel, *from, error, cx),
            Page::Summary(results) => self.scenario_summary_page(panel, results, error, window, cx),
        };
        let panel = panel
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_scenarios(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.cancel_scenarios(window, cx);
            }));
        self.data_dialog_layer(panel, cx)
    }

    fn scenario_list_page(
        &self,
        panel: Stateful<Div>,
        picked: Option<usize>,
        error: Option<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Scenarios { list, .. } = self.state.scenarios();
        let listed = self.state.listed_scenarios();
        let label = dialog::label("S&cenarios:");
        let rows = listed.iter().enumerate().map(|(row, &at)| {
            let name = SharedString::from(list[at].name.clone());
            widgets::row(
                row,
                name,
                picked == Some(at),
                false,
                cx,
                move |this, _, cx| {
                    this.change_scenarios(cx, |d| d.picked = Some(at));
                },
            )
        });
        let rows: Vec<_> = rows.collect();
        let none = rows.is_empty().then(|| {
            div()
                .p_1()
                .child("No scenarios defined. Choose Add to add scenarios.")
        });
        let names = widgets::list_box("Scenarios", LIST_H)
            .w(px(FIELD_W))
            .children(rows)
            .children(none);
        let chosen = picked.and_then(|at| list.get(at));
        let free = picked.is_some_and(|at| !self.state.scenario_locked(at));
        let button = |label: &'static str,
                      on: bool,
                      cx: &mut Context<Self>,
                      press: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            if on {
                dialog::button(label, cx, press)
            } else {
                dialog::disabled_button(label)
            }
        };
        let buttons = div()
            .mt_4()
            .flex()
            .flex_col()
            .gap_1()
            .child(button("&Add...", true, cx, Self::add_scenario))
            .child(button("&Delete", free, cx, Self::delete_picked_scenario))
            .child(button("&Edit...", free, cx, Self::edit_scenario))
            .child(button("&Merge...", true, cx, Self::merge_scenarios))
            .child(button(
                "S&ummary...",
                chosen.is_some(),
                cx,
                Self::summarize_scenarios,
            ));
        let cells = chosen.map_or_else(String::new, |s| {
            cells_reference(s.cells.iter().map(|(at, _)| *at))
        });
        let comment = chosen.map_or_else(String::new, |s| s.comment.replace('\n', " "));
        let show = if chosen.is_some() {
            dialog::default_button("&Show", cx, Self::show_picked_scenario)
        } else {
            dialog::disabled_button("&Show")
        };
        panel
            .child(
                div()
                    .mt_1()
                    .flex()
                    .justify_between()
                    .child(column().child(label).child(names))
                    .child(buttons),
            )
            .child(
                column()
                    .mt_2()
                    .child("Changing cells:")
                    .child(disabled_field("Changing cells", cells)),
            )
            .child(
                column()
                    .mt_2()
                    .child("Comment:")
                    .child(disabled_field("Comment", comment)),
            )
            .children(error)
            .child(dialog::buttons([
                show,
                dialog::button("Close", cx, Self::close_data_dialog),
            ]))
    }

    fn scenario_edit_page(
        &self,
        panel: Stateful<Div>,
        d: &Editing,
        error: Option<Div>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let enter = |field: Field| {
            move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                this.change_scenarios(cx, |d| {
                    if let Page::Edit(e) = &mut d.page {
                        e.enter(field);
                    }
                });
            }
        };
        let field = |name: &str, field: Field, cx: &mut Context<Self>| {
            self.dialog_field(
                TextTarget::DataTool,
                name,
                d.text_of(field).text(),
                d.field == field,
                false,
                window,
                cx,
                enter(field),
            )
        };
        let name = dialog::label("Scenario &name:");
        let name = column()
            .child(name)
            .child(field("Scenario name", Field::Name, cx));
        let cells = dialog::label("Changing &cells:");
        let cells = column()
            .child(cells)
            .child(field("Changing cells", Field::Cells, cx));
        let comment = dialog::label("C&omment:");
        let comment = column().child(comment).child(self.dialog_text_box(
            TextTarget::DataTool,
            "Comment",
            d.comment.text(),
            d.field == Field::Comment,
            COMMENT_H,
            window,
            cx,
            enter(Field::Comment),
        ));
        let toggle = |change: fn(&mut Editing)| {
            move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                this.change_scenarios(cx, |d| {
                    if let Page::Edit(e) = &mut d.page {
                        change(e);
                    }
                });
            }
        };
        let locked = dialog::checkbox(
            "&Prevent changes",
            d.locked,
            cx,
            toggle(|e| e.locked = !e.locked),
        );
        let hidden = dialog::checkbox("Hi&de", d.hidden, cx, toggle(|e| e.hidden = !e.hidden));
        panel
            .child(name.mt_1())
            .child(cells.mt_2())
            .child("Cells apart from each other are listed with commas between them.")
            .child(comment.mt_2())
            .child(framed("Protection", column().child(locked).child(hidden)).mt_2())
            .children(error)
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_scenario),
                dialog::button("Cancel", cx, Self::cancel_scenarios),
            ]))
    }

    fn scenario_values_page(
        &self,
        panel: Stateful<Div>,
        d: &Values,
        error: Option<Div>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let boxes = dialog::scrolled(&d.scroll, || {
            d.cells
                .iter()
                .enumerate()
                .map(|(i, (_, label, value))| {
                    let field = self.dialog_field(
                        TextTarget::DataTool,
                        label,
                        value.text(),
                        d.field == i,
                        false,
                        window,
                        cx,
                        move |this, _, cx| {
                            this.change_scenarios(cx, |d| {
                                if let Page::Values(v) = &mut d.page {
                                    v.field = i;
                                    if let Some((.., b)) = v.cells.get_mut(i) {
                                        b.select_all();
                                    }
                                }
                            });
                        },
                    );
                    let label = SharedString::from(format!("{}:  {label}", i + 1));
                    row()
                        .child(labelled(div().child(label), VALUES_W - VALUE_W - 56.))
                        .child(field.w(px(VALUE_W)))
                })
                .collect::<Vec<_>>()
        });
        let mut buttons = vec![
            dialog::default_button("OK", cx, |this, window, cx| {
                this.confirm_scenario_values(false, window, cx);
            }),
            dialog::button("Cancel", cx, Self::cancel_scenarios),
        ];
        if d.editing.at.is_none() {
            buttons.push(dialog::button("&Add", cx, |this, window, cx| {
                this.confirm_scenario_values(true, window, cx);
            }));
        }
        panel
            .child("Enter values for each of the changing cells.")
            .child(
                div()
                    .id("scenario-values")
                    .mt_2()
                    .max_h(px(VALUES_H))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .overflow_y_scroll()
                    .track_scroll(&d.scroll)
                    .children(boxes),
            )
            .children(error)
            .child(dialog::buttons(buttons))
    }

    fn scenario_merge_page(
        &self,
        panel: Stateful<Div>,
        from: Option<SheetId>,
        error: Option<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let sheets = self.state.sheets_with_scenarios();
        let count = sheets.iter().find(|(id, ..)| Some(*id) == from);
        let count = count.map_or(0, |(.., count)| *count);
        let label = dialog::label("&Sheet:");
        let rows = sheets.into_iter().enumerate().map(|(i, (id, name, _))| {
            widgets::row(i, name, from == Some(id), false, cx, move |this, _, cx| {
                this.change_scenarios(cx, |d| d.page = Page::Merge(Some(id)));
            })
        });
        let list = widgets::list_box("Sheet", LIST_H).children(rows);
        let said = match count {
            1 => "There is 1 scenario on source sheet.".to_owned(),
            n => format!("There are {n} scenarios on source sheet."),
        };
        let ok = if count > 0 {
            dialog::default_button("OK", cx, Self::confirm_scenario_merge)
        } else {
            dialog::disabled_button("OK")
        };
        panel
            .child("Merge scenarios from")
            .child(column().mt_2().child(label).child(list))
            .child(div().mt_2().child(SharedString::from(said)))
            .children(error)
            .child(dialog::buttons([
                ok,
                dialog::button("Cancel", cx, Self::cancel_scenarios),
            ]))
    }

    fn scenario_summary_page(
        &self,
        panel: Stateful<Div>,
        results: &TextBuffer,
        error: Option<Div>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let summary = dialog::choice("Scenario &summary", true, cx, |_, _, _| {});
        let pivot = disabled_choice("Scenario &PivotTable report", false);
        let label = dialog::label("&Result cells:");
        let field = self.dialog_field(
            TextTarget::DataTool,
            "Result cells",
            results.text(),
            true,
            false,
            window,
            cx,
            |_, _, _| {},
        );
        panel
            .child(framed("Report type", column().child(summary).child(pivot)).mt_1())
            .child(column().mt_2().child(label).child(field))
            .children(error)
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_scenario_summary),
                dialog::button("Cancel", cx, Self::cancel_scenarios),
            ]))
    }
}

#[cfg(test)]
#[path = "scenarios_tests.rs"]
mod tests;
