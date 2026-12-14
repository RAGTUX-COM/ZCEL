//! Pivot tables in the window: the PivotTable menu and the cell menu's
//! PivotTable items (among them the layout: Report Layout, Subtotals,
//! Grand Totals, repeated labels and blank lines), the dialog that says
//! which fields go down the side, across the top, into the values and
//! into the filters (with the item each filter lets through, and where
//! several values go), and Field Settings, which lays out one field.

use gpui::{
    Action, Context, Div, FocusHandle, KeyBinding, Menu, MenuItem, SharedString, Stateful, Window,
    actions, div, prelude::*, px,
};
use zcel_core::{Aggregate, DataField, FieldLayout, PivotLayout, PivotSubtotals, PivotTable};

use super::document::Notice;
use super::pivot_dialogs::{
    FieldDialogs, PivotCalculatedField, PivotCalculatedItem, PivotGroup, PivotUngroup,
    PivotValueSettings,
};
use super::task_pane::{self, PaneId};
use super::{Cancel, Confirm, Workbook, colors, dialog};
use crate::state::{GridState, PivotDesign};

actions!(
    zcel,
    [
        InsertPivotTable,
        RefreshPivot,
        RefreshAllPivots,
        PivotFields,
        PivotFieldSettings,
        RemovePivot
    ]
);

/// Lays the pivot table at the active cell out as `design` says.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct DesignPivot {
    pub design: PivotDesign,
}

/// The layout commands, by submenu, as Excel's Design tab has them.
pub(super) fn design_menus() -> [(&'static str, Vec<(&'static str, PivotDesign)>); 3] {
    use PivotDesign::{BlankRows, GrandTotals, Layout, RepeatLabels, Subtotals};
    [
        (
            "Report Layout",
            vec![
                ("Show in Compact Form", Layout(PivotLayout::Compact)),
                ("Show in Outline Form", Layout(PivotLayout::Outline)),
                ("Show in Tabular Form", Layout(PivotLayout::Tabular)),
                ("Repeat All Item Labels", RepeatLabels(true)),
                ("Do Not Repeat Item Labels", RepeatLabels(false)),
                ("Insert Blank Line after Each Item", BlankRows(true)),
                ("Remove Blank Line after Each Item", BlankRows(false)),
            ],
        ),
        (
            "Subtotals",
            vec![
                ("Do Not Show Subtotals", Subtotals(PivotSubtotals::Hidden)),
                (
                    "Show All Subtotals at Bottom of Group",
                    Subtotals(PivotSubtotals::Bottom),
                ),
                (
                    "Show All Subtotals at Top of Group",
                    Subtotals(PivotSubtotals::Top),
                ),
            ],
        ),
        (
            "Grand Totals",
            vec![
                (
                    "Off for Rows and Columns",
                    GrandTotals {
                        rows: false,
                        cols: false,
                    },
                ),
                (
                    "On for Rows and Columns",
                    GrandTotals {
                        rows: true,
                        cols: true,
                    },
                ),
                (
                    "On for Rows Only",
                    GrandTotals {
                        rows: true,
                        cols: false,
                    },
                ),
                (
                    "On for Columns Only",
                    GrandTotals {
                        rows: false,
                        cols: true,
                    },
                ),
            ],
        ),
    ]
}

/// The layout submenus, each command ticked where the table at the
/// active cell is laid out so (none when there is no `state`).
fn design_items(state: Option<&GridState>) -> Vec<MenuItem> {
    design_menus()
        .into_iter()
        .map(|(name, commands)| {
            MenuItem::submenu(Menu {
                disabled: false,
                name: name.into(),
                items: commands
                    .into_iter()
                    .map(|(label, design)| {
                        let on = state.and_then(|s| s.pivot_design_is(design)) == Some(true);
                        MenuItem::Action {
                            checked: false,
                            disabled: false,
                            name: if on {
                                format!("\u{2713} {label}")
                            } else {
                                format!("    {label}")
                            }
                            .into(),
                            action: Box::new(DesignPivot { design }),
                            os_action: None,
                        }
                    })
                    .collect(),
            })
        })
        .collect()
}

/// The cell menu's PivotTable items, for a cell in a pivot table.
pub(super) fn context_items(state: &GridState) -> Vec<MenuItem> {
    if state.active_pivot().is_none() {
        return Vec::new();
    }
    let mut items = vec![
        MenuItem::action("Refresh", RefreshPivot),
        MenuItem::action("Fields…", PivotFields),
        MenuItem::action("Field Settings…", PivotFieldSettings),
        MenuItem::action("Value Field Settings…", PivotValueSettings),
        MenuItem::separator(),
        MenuItem::action("Group…", PivotGroup),
        MenuItem::action("Ungroup", PivotUngroup),
        MenuItem::action("Insert Calculated Field…", PivotCalculatedField),
        MenuItem::action("Insert Calculated Item…", PivotCalculatedItem),
        MenuItem::separator(),
    ];
    items.extend(design_items(Some(state)));
    // Excel has no such command, so the ribbon has no place for it.
    items.push(MenuItem::separator());
    items.push(MenuItem::action("Convert to Values", RemovePivot));
    vec![
        MenuItem::separator(),
        MenuItem::submenu(Menu {
            disabled: false,
            name: "PivotTable".into(),
            items,
        }),
    ]
}

const DIALOG_W: f32 = 720.;
const DIALOG_CONTEXT: &str = "PivotFields";
/// The functions the dialog offers; a file's others are kept as they are.
const OFFERED: [Aggregate; 5] = [
    Aggregate::Sum,
    Aggregate::Count,
    Aggregate::Average,
    Aggregate::Max,
    Aggregate::Min,
];

/// Where a field goes in the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    None,
    Rows,
    Columns,
    Values,
    Filter,
}

impl Place {
    const ALL: [(Self, &'static str); 5] = [
        (Self::None, "Not used"),
        (Self::Rows, "Rows"),
        (Self::Columns, "Columns"),
        (Self::Values, "Values"),
        (Self::Filter, "Filter"),
    ];
}

pub(super) struct PivotDialog {
    /// Which pivot table, and its name, to notice if it goes.
    index: usize,
    name: String,
    fields: Vec<(String, Place, Aggregate)>,
    /// Each field's items, and the one its filter lets through (`None`
    /// for all of them).
    items: Vec<Vec<String>>,
    filter_items: Vec<Option<String>>,
    /// A filter lets through several items: those not hidden.
    filter_multi: Vec<bool>,
    filter_hidden: Vec<Vec<String>>,
    /// Several values go down the side rather than across the top, at
    /// this place among the fields there (`None` after them).
    values_on_rows: bool,
    values_at: Option<usize>,
    /// The table's rows and columns as they were, which the fields placed
    /// there keep the order of.
    had_rows: Vec<usize>,
    had_cols: Vec<usize>,
    row_totals: bool,
    col_totals: bool,
    error: Option<String>,
}

/// Field Settings: how one field of a table is laid out.
pub(super) struct FieldDialog {
    index: usize,
    name: String,
    field: usize,
    layout: FieldLayout,
    error: Option<String>,
}

pub(super) struct PivotUi {
    pub(super) dialog: Option<PivotDialog>,
    pub(super) field_dialog: Option<FieldDialog>,
    /// Value Field Settings, Grouping, Insert Calculated Field and Item.
    pub(super) fields: FieldDialogs,
    pub(super) focus: FocusHandle,
}

impl PivotUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            field_dialog: None,
            fields: FieldDialogs::default(),
            focus: cx.focus_handle(),
        }
    }
}

/// The most items a filter's choice lists; a field with more is set in
/// the file or in Excel.
const MOST_ITEMS: usize = 40;

pub(super) fn menu() -> Menu {
    let mut items = vec![
        MenuItem::action("Insert PivotTable", InsertPivotTable),
        MenuItem::action("Fields…", PivotFields),
        MenuItem::action("Field Settings…", PivotFieldSettings),
        MenuItem::action("Value Field Settings…", PivotValueSettings),
        MenuItem::separator(),
        MenuItem::action("Group…", PivotGroup),
        MenuItem::action("Ungroup", PivotUngroup),
        MenuItem::action("Insert Calculated Field…", PivotCalculatedField),
        MenuItem::action("Insert Calculated Item…", PivotCalculatedItem),
        MenuItem::separator(),
    ];
    items.extend(design_items(None));
    items.extend([
        MenuItem::separator(),
        MenuItem::action("Refresh", RefreshPivot),
        MenuItem::action("Refresh All", RefreshAllPivots),
        MenuItem::separator(),
        MenuItem::action("Convert to Values", RemovePivot),
    ]);
    Menu {
        disabled: false,
        name: "PivotTable".into(),
        items,
    }
}

pub(super) fn key_bindings(ctx: Option<&'static str>) -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("alt-f5", RefreshPivot, ctx),
        KeyBinding::new("ctrl-alt-f5", RefreshAllPivots, ctx),
        // Excel's Group and Ungroup, on the grid alone: where text is
        // typed the keys select by word.
        KeyBinding::new("alt-shift-right", PivotGroup, Some(super::GRID_CONTEXT)),
        KeyBinding::new("alt-shift-left", PivotUngroup, Some(super::GRID_CONTEXT)),
    ]
}

/// What a value field is called: "Sum of Amount".
fn data_name(function: Aggregate, field: &str) -> String {
    format!("{} of {field}", function.label())
}

/// The fields the dialog puts in `place`: in the order they had there
/// (`had`), then ones newly placed.
fn placed(d: &PivotDialog, place: Place, had: &[usize]) -> Vec<usize> {
    let wanted = |f: &usize| d.fields.get(*f).is_some_and(|(_, p, _)| *p == place);
    let mut out: Vec<usize> = had.iter().copied().filter(wanted).collect();
    out.extend((0..d.fields.len()).filter(|f| wanted(f) && !had.contains(f)));
    out
}

/// The table laid out as the dialog has it: fields keep the order they
/// had within rows, columns and values, and ones newly placed follow.
fn arranged(pivot: &mut PivotTable, d: &PivotDialog) {
    let placed = |place: Place, had: &[usize]| placed(d, place, had);
    let had_data: Vec<usize> = pivot.data.iter().map(|d| d.field).collect();
    let had_filters: Vec<usize> = pivot.filters.iter().map(|(f, _)| *f).collect();
    pivot.rows = placed(Place::Rows, &pivot.rows);
    pivot.cols = placed(Place::Columns, &pivot.cols);
    pivot.filters = placed(Place::Filter, &had_filters)
        .into_iter()
        .map(|f| {
            let multi = d.filter_multi.get(f).copied().unwrap_or(false);
            if let Some(field) = pivot.fields.get_mut(f) {
                // Several items: those not hidden; one: no others hidden.
                field.multiple = multi;
                field.hidden = if multi {
                    d.filter_hidden.get(f).cloned().unwrap_or_default()
                } else {
                    Vec::new()
                };
            }
            let item = if multi {
                None
            } else {
                d.filter_items.get(f).cloned().flatten()
            };
            (f, item)
        })
        .collect();
    pivot.data_on_rows = d.values_on_rows;
    pivot.data_position = d.values_at;
    pivot.data = placed(Place::Values, &had_data)
        .into_iter()
        .map(|f| {
            let function = d.fields[f].2;
            // A value field keeps the name it had while its function is
            // the one it had.
            match pivot
                .data
                .iter()
                .find(|d| d.field == f && d.function == function)
            {
                Some(had) => had.clone(),
                None => DataField {
                    field: f,
                    name: data_name(function, &d.fields[f].0),
                    function,
                    num_fmt: None,
                    ..Default::default()
                },
            }
        })
        .collect();
    pivot.row_grand_totals = d.row_totals;
    pivot.col_grand_totals = d.col_totals;
}

impl Workbook {
    pub(super) fn on_pivot_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &InsertPivotTable, window, cx| {
            let mut result = Ok(());
            this.update(cx, |s| result = s.insert_pivot_table());
            match result {
                // A new table is arranged straight away.
                Ok(()) => this.open_pivot_fields(window, cx),
                Err(e) => this.pivot_notice(Err(e), cx),
            }
        }))
        .on_action(cx.listener(|this, _: &RefreshPivot, _, cx| {
            let mut result = Ok(0);
            this.update(cx, |s| result = s.refresh_pivot());
            this.pivot_notice(result.map(refreshed), cx);
        }))
        .on_action(cx.listener(|this, _: &RefreshAllPivots, _, cx| {
            let mut result = Ok(0);
            this.update(cx, |s| result = s.refresh_all_pivots());
            this.pivot_notice(result.map(refreshed), cx);
        }))
        .on_action(cx.listener(|this, _: &PivotFields, window, cx| {
            this.open_pivot_fields(window, cx);
        }))
        .on_action(cx.listener(|this, _: &PivotFieldSettings, window, cx| {
            this.open_field_settings(window, cx);
        }))
        .on_action(cx.listener(|this, action: &DesignPivot, _, cx| {
            let mut result = Ok(());
            this.update(cx, |s| result = s.design_pivot(action.design));
            this.pivot_notice(result.map(|()| None), cx);
        }))
        .on_action(cx.listener(|this, _: &RemovePivot, _, cx| {
            let mut result = Ok(());
            this.update(cx, |s| result = s.remove_pivot());
            this.pivot_notice(result.map(|()| None), cx);
        }))
    }

    /// Says how a pivot command went, when there is something to say.
    fn pivot_notice(&mut self, result: Result<Option<String>, String>, cx: &mut Context<Self>) {
        match result {
            Ok(Some(text)) => self.notice = Some(Notice::info(text)),
            Ok(None) => {}
            Err(e) => self.notice = Some(Notice::error(e)),
        }
        cx.notify();
    }

    pub(super) fn open_pivot_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let Some(index) = self.state.active_pivot() else {
            self.pivot_notice(
                Err("Select a cell in a PivotTable to arrange its fields".to_owned()),
                cx,
            );
            return;
        };
        let pivot = &self.state.book.pivot_tables()[index];
        let fields = pivot
            .fields
            .iter()
            .enumerate()
            .map(|(f, field)| {
                let data = pivot.data.iter().find(|d| d.field == f);
                let place = if pivot.rows.contains(&f) {
                    Place::Rows
                } else if pivot.cols.contains(&f) {
                    Place::Columns
                } else if data.is_some() {
                    Place::Values
                } else if pivot.filters.iter().any(|(p, _)| *p == f) {
                    Place::Filter
                } else {
                    Place::None
                };
                (
                    field.name.clone(),
                    place,
                    data.map_or(Aggregate::Sum, |d| d.function),
                )
            })
            .collect();
        self.pivots.dialog = Some(PivotDialog {
            index,
            name: pivot.name.clone(),
            fields,
            items: pivot.fields.iter().map(|f| f.items.clone()).collect(),
            filter_items: (0..pivot.fields.len())
                .map(|f| {
                    pivot
                        .filters
                        .iter()
                        .find(|(p, _)| *p == f)
                        .and_then(|(_, item)| item.clone())
                })
                .collect(),
            filter_multi: pivot.fields.iter().map(|f| f.multiple).collect(),
            filter_hidden: pivot.fields.iter().map(|f| f.hidden.clone()).collect(),
            values_on_rows: pivot.data_on_rows,
            values_at: pivot.data_position,
            had_rows: pivot.rows.clone(),
            had_cols: pivot.cols.clone(),
            row_totals: pivot.row_grand_totals,
            col_totals: pivot.col_grand_totals,
            error: None,
        });
        window.focus(&self.pivots.focus, cx);
        cx.notify();
    }

    fn open_field_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let Some((index, field)) = self.state.active_pivot_field() else {
            self.pivot_notice(
                Err("Select a field’s label in a PivotTable to lay it out".to_owned()),
                cx,
            );
            return;
        };
        let pivot = &self.state.book.pivot_tables()[index];
        self.pivots.field_dialog = Some(FieldDialog {
            index,
            name: pivot.name.clone(),
            field,
            layout: pivot.fields[field].field_layout(),
            error: None,
        });
        window.focus(&self.pivots.focus, cx);
        cx.notify();
    }

    fn close_field_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pivots.field_dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn edit_field_settings(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut FieldDialog)) {
        if let Some(d) = &mut self.pivots.field_dialog {
            f(d);
            d.error = None;
            cx.notify();
        }
    }

    /// Shows another field of the table in Field Settings.
    fn pick_settings_field(&mut self, field: usize, cx: &mut Context<Self>) {
        let layout = self.pivots.field_dialog.as_ref().and_then(|d| {
            let pivot = self.state.book.pivot_tables().get(d.index)?;
            Some(pivot.fields.get(field)?.field_layout())
        });
        if let Some(layout) = layout {
            self.edit_field_settings(cx, |d| {
                d.field = field;
                d.layout = layout;
            });
        }
    }

    fn apply_field_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.pivots.field_dialog.take() else {
            return;
        };
        let mut result = Ok(());
        self.apply(cx, |s| {
            result = s.set_pivot_field_layout(d.index, d.field, d.layout);
        });
        match result {
            Ok(()) => self.close_field_settings(window, cx),
            Err(e) => {
                self.pivots.field_dialog = Some(FieldDialog {
                    error: Some(e),
                    ..d
                });
                cx.notify();
            }
        }
    }

    pub(super) fn close_pivot_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pivots.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn edit_pivot_fields(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut PivotDialog)) {
        if let Some(d) = &mut self.pivots.dialog {
            f(d);
            d.error = None;
            cx.notify();
        }
    }

    fn apply_pivot_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.pivots.dialog.take() else {
            return;
        };
        let mut result = Ok(());
        self.apply(cx, |s| {
            result = s.arrange_pivot(d.index, |pivot| arranged(pivot, &d));
        });
        match result {
            Ok(()) => self.close_pivot_fields(window, cx),
            Err(e) => {
                self.pivots.dialog = Some(PivotDialog {
                    error: Some(e),
                    ..d
                });
                cx.notify();
            }
        }
    }

    pub(super) fn pivot_dialog_open(&self) -> bool {
        self.pivots.dialog.is_some()
            || self.pivots.field_dialog.is_some()
            || self.pivots.fields.is_open()
    }

    pub(super) fn render_pivot_fields(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if self.pivots.field_dialog.is_some() {
            return self.render_field_settings(window, cx);
        }
        if self.pivots.fields.is_open() {
            return self.render_field_dialogs(window, cx);
        }
        // The table may have gone (an undo in another window).
        let still_there = self.pivots.dialog.as_ref().is_some_and(|d| {
            self.state
                .book
                .pivot_tables()
                .get(d.index)
                .is_some_and(|p| p.name == d.name)
        });
        if !still_there {
            self.pivots.dialog = None;
            return None;
        }
        let d = self.pivots.dialog.as_ref()?;
        let mut rows = div().flex().flex_col().gap_1();
        for (f, (name, place, function)) in d.fields.iter().enumerate() {
            let places = dialog::group(
                name.clone(),
                Place::ALL.map(|(p, label)| {
                    dialog::choice(label, *place == p, cx, move |this, _, cx| {
                        this.edit_pivot_fields(cx, |d| d.fields[f].1 = p);
                    })
                }),
            );
            let functions = (*place == Place::Values).then(|| {
                dialog::group(
                    format!("{name} summarized by"),
                    OFFERED.map(|a| {
                        dialog::choice(a.label(), *function == a, cx, move |this, _, cx| {
                            this.edit_pivot_fields(cx, |d| d.fields[f].2 = a);
                        })
                    }),
                )
            });
            // Each field under an id of its own: their controls are made
            // alike and are told apart by it.
            let mut block = div().id(("pivot-field", f)).flex().flex_col().gap_1();
            block = block.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(110.))
                            .flex_none()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(SharedString::from(name.clone())),
                    )
                    .child(places.flex_wrap())
                    .children(functions.map(|f| f.flex_wrap())),
            );
            // A filter lets through all its items, the one picked, or
            // the several ticked.
            if *place == Place::Filter {
                let chosen = d.filter_items.get(f).cloned().flatten();
                let items = d.items.get(f).cloned().unwrap_or_default();
                let multi = d.filter_multi.get(f).copied().unwrap_or(false);
                let several =
                    dialog::checkbox("Select multiple items", multi, cx, move |this, _, cx| {
                        this.edit_pivot_fields(cx, |d| d.filter_multi[f] ^= true)
                    });
                if multi {
                    let mut choices = vec![several];
                    let hidden = d.filter_hidden.get(f).cloned().unwrap_or_default();
                    for item in items.iter().take(MOST_ITEMS) {
                        let pick = item.clone();
                        choices.push(dialog::checkbox(
                            item.clone(),
                            !hidden.contains(item),
                            cx,
                            move |this, _, cx| {
                                let pick = pick.clone();
                                this.edit_pivot_fields(cx, |d| {
                                    let hidden = &mut d.filter_hidden[f];
                                    match hidden.iter().position(|h| *h == pick) {
                                        Some(at) => {
                                            hidden.remove(at);
                                        }
                                        None => hidden.push(pick),
                                    }
                                });
                            },
                        ));
                    }
                    block = block.child(
                        div()
                            .ml(px(118.))
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .children(choices),
                    );
                    rows = rows.child(block);
                    continue;
                }
                let mut choices = vec![dialog::choice(
                    "(All)",
                    chosen.is_none(),
                    cx,
                    move |this, _, cx| this.edit_pivot_fields(cx, |d| d.filter_items[f] = None),
                )];
                for item in items.iter().take(MOST_ITEMS) {
                    let pick = item.clone();
                    choices.push(dialog::choice(
                        item.clone(),
                        chosen.as_ref() == Some(item),
                        cx,
                        move |this, _, cx| {
                            let pick = pick.clone();
                            this.edit_pivot_fields(cx, |d| d.filter_items[f] = Some(pick));
                        },
                    ));
                }
                block = block.child(
                    div()
                        .ml(px(118.))
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .child(several)
                        .child(dialog::group(format!("{name} shows"), choices).flex_wrap()),
                );
            }
            rows = rows.child(block);
        }
        // Several values are a level of the rows or the columns, at a
        // place among the fields there.
        let values = d.fields.iter().filter(|f| f.1 == Place::Values).count();
        let values_place = (values > 1).then(|| {
            let (place, had) = if d.values_on_rows {
                (Place::Rows, &d.had_rows)
            } else {
                (Place::Columns, &d.had_cols)
            };
            let axis = placed(d, place, had);
            // Made in the order they are drawn, which is the order Tab
            // takes them in.
            let side = dialog::group(
                "Values go",
                [
                    dialog::choice("Across the top", !d.values_on_rows, cx, |this, _, cx| {
                        this.edit_pivot_fields(cx, |d| d.values_on_rows = false)
                    }),
                    dialog::choice("Down the side", d.values_on_rows, cx, |this, _, cx| {
                        this.edit_pivot_fields(cx, |d| d.values_on_rows = true)
                    }),
                ],
            );
            let mut at = vec![dialog::choice(
                "First",
                d.values_at == Some(0) && !axis.is_empty(),
                cx,
                |this, _, cx| this.edit_pivot_fields(cx, |d| d.values_at = Some(0)),
            )];
            for (k, field) in axis.iter().enumerate() {
                let last = k + 1 == axis.len();
                let want = if last { None } else { Some(k + 1) };
                let chosen = d.values_at.map_or(last, |v| v.min(axis.len()) == k + 1);
                at.push(dialog::choice(
                    format!("After {}", d.fields[*field].0),
                    chosen,
                    cx,
                    move |this, _, cx| this.edit_pivot_fields(cx, |d| d.values_at = want),
                ));
            }
            div()
                .mt_2()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_1()
                .child(div().w(px(110.)).flex_none().child("Values go"))
                .child(side)
                .children((!axis.is_empty()).then(|| dialog::group("Values placed", at).ml_2()))
        });
        let options = div()
            .mt_2()
            .flex()
            .flex_wrap()
            .gap_3()
            .child(dialog::checkbox(
                "Grand total column",
                d.row_totals,
                cx,
                |this, _, cx| this.edit_pivot_fields(cx, |d| d.row_totals ^= true),
            ))
            .child(dialog::checkbox(
                "Grand total row",
                d.col_totals,
                cx,
                |this, _, cx| this.edit_pivot_fields(cx, |d| d.col_totals ^= true),
            ));
        let buttons = dialog::buttons([
            dialog::default_button("OK", cx, Self::apply_pivot_fields),
            dialog::button("Cancel", cx, Self::close_pivot_fields),
        ]);
        // The fields are arranged in a task pane docked at the right
        // (`task_pane.rs`), as Excel's are, not in a dialog over the
        // grid.
        let body = task_pane::body("pivot-fields-body")
            .child(
                div()
                    .mt_1()
                    .text_color(colors::fg3())
                    .child(SharedString::from(format!(
                        "Where each column of the data goes in {}",
                        d.name
                    ))),
            )
            .child(div().mt_2().child(rows))
            .children(values_place)
            .child(options)
            .children(d.error.clone().map(|e| {
                div()
                    .mt_1()
                    .text_color(colors::danger_fg())
                    .child(SharedString::from(e))
            }))
            .child(buttons);
        let focus = self.pivots.focus.clone();
        let panel = self
            .task_pane(PaneId::PivotFields, &focus, None, window, cx)
            .key_context(DIALOG_CONTEXT)
            .child(body)
            .on_action(
                cx.listener(|this, _: &Confirm, window, cx| this.apply_pivot_fields(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &Cancel, window, cx| this.close_pivot_fields(window, cx)),
            );
        Some(div().h_full().child(panel))
    }
}

impl Workbook {
    /// Field Settings: one field's subtotals, form, repeated labels, blank
    /// lines and items with no data, as Excel's dialog has them.
    fn render_field_settings(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let still_there = self.pivots.field_dialog.as_ref().is_some_and(|d| {
            self.state
                .book
                .pivot_tables()
                .get(d.index)
                .is_some_and(|p| p.name == d.name && d.field < p.fields.len())
        });
        if !still_there {
            self.pivots.field_dialog = None;
            return None;
        }
        let d = self.pivots.field_dialog.as_ref()?;
        let pivot = &self.state.book.pivot_tables()[d.index];
        let on_rows = pivot.rows.contains(&d.field);
        let layout = d.layout;
        let set = move |change: fn(&mut FieldLayout)| {
            move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                this.edit_field_settings(cx, |d| change(&mut d.layout));
            }
        };
        // The table's fields down the side and across the top, to pick.
        let fields: Vec<Stateful<Div>> = pivot
            .rows
            .iter()
            .chain(&pivot.cols)
            .map(|f| {
                let f = *f;
                dialog::choice(
                    pivot.fields[f].name.clone(),
                    f == d.field,
                    cx,
                    move |this, _, cx| this.pick_settings_field(f, cx),
                )
            })
            .collect();
        let line = |label: &'static str| div().w(px(110.)).flex_none().child(label);
        let subtotals = [
            ("None", PivotSubtotals::Hidden),
            ("At the top of each group", PivotSubtotals::Top),
            ("At the bottom of each group", PivotSubtotals::Bottom),
        ]
        .map(|(label, s)| {
            dialog::choice(label, layout.subtotals == s, cx, move |this, _, cx| {
                this.edit_field_settings(cx, |d| d.layout.subtotals = s);
            })
        });
        // Only a field down the side has a form; one not drawn is not made,
        // or Tab would stop at it.
        let forms = on_rows.then(|| {
            dialog::group(
                "Labels",
                [
                    ("Compact", PivotLayout::Compact),
                    ("Outline", PivotLayout::Outline),
                    ("Tabular", PivotLayout::Tabular),
                ]
                .map(|(label, form)| {
                    dialog::choice(label, layout.form == form, cx, move |this, _, cx| {
                        this.edit_field_settings(cx, |d| d.layout.form = form);
                    })
                }),
            )
        });
        let body = div()
            .mt_2()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(line("Field"))
                    .child(dialog::group("Field", fields)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(line("Subtotals"))
                    .child(dialog::group("Subtotals", subtotals)),
            )
            .children(forms.map(|forms| {
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(line("Labels"))
                    .child(forms)
            }))
            .child(
                div()
                    .flex()
                    .gap_3()
                    .children(on_rows.then(|| {
                        dialog::checkbox(
                            "Repeat item labels",
                            layout.repeat_labels,
                            cx,
                            set(|l| l.repeat_labels ^= true),
                        )
                    }))
                    .children(on_rows.then(|| {
                        dialog::checkbox(
                            "Blank line after each item",
                            layout.blank_row,
                            cx,
                            set(|l| l.blank_row ^= true),
                        )
                    }))
                    .child(dialog::checkbox(
                        "Show items with no data",
                        layout.show_all,
                        cx,
                        set(|l| l.show_all ^= true),
                    )),
            );
        let buttons = dialog::buttons([
            dialog::default_button("OK", cx, Self::apply_field_settings),
            dialog::button("Cancel", cx, Self::close_field_settings),
        ]);
        let panel = dialog::panel(
            "Field Settings",
            DIALOG_W,
            self.bar_height() + 24.,
            window,
            cx,
        )
        .key_context(DIALOG_CONTEXT)
        .track_focus(&self.pivots.focus)
        .child(
            div()
                .mt_1()
                .text_color(colors::fg3())
                .child(SharedString::from(format!(
                    "How {} lays out {}",
                    d.name, pivot.fields[d.field].name
                ))),
        )
        .child(body)
        .children(d.error.clone().map(|e| {
            div()
                .mt_1()
                .text_color(colors::danger_fg())
                .child(SharedString::from(e))
        }))
        .child(buttons)
        .on_action(
            cx.listener(|this, _: &Confirm, window, cx| this.apply_field_settings(window, cx)),
        )
        .on_action(
            cx.listener(|this, _: &Cancel, window, cx| this.close_field_settings(window, cx)),
        );
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::backdrop(cx, Self::close_field_settings))
                .child(panel),
        )
    }
}

/// What to say after a refresh of `count` tables.
fn refreshed(count: usize) -> Option<String> {
    match count {
        0 => Some("There are no PivotTables to refresh".to_owned()),
        1 => Some("Refreshed the PivotTable".to_owned()),
        n => Some(format!("Refreshed {n} PivotTables")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{Book, CellRef, PivotField};

    #[test]
    fn the_dialogs_places_and_filters_become_the_tables_layout() {
        let book = Book::new();
        let mut pivot = PivotTable::new("P", book.first_sheet(), CellRef::new(0, 0));
        pivot.fields = ["Region", "Product", "Quarter", "Amount", "Units"]
            .map(|name| PivotField {
                name: name.to_owned(),
                ..PivotField::default()
            })
            .to_vec();
        pivot.rows = vec![1, 0];
        pivot.cols = vec![2];
        pivot.data = vec![DataField {
            field: 3,
            name: "Takings".to_owned(),
            function: Aggregate::Sum,
            num_fmt: None,
            ..Default::default()
        }];
        pivot.filters = vec![];
        let place = |p: [Place; 5], f: [Aggregate; 5]| PivotDialog {
            index: 0,
            name: "P".to_owned(),
            fields: (0..5)
                .map(|i| (pivot.fields[i].name.clone(), p[i], f[i]))
                .collect(),
            items: vec![Vec::new(); 5],
            filter_items: vec![None; 5],
            filter_multi: vec![false; 5],
            filter_hidden: vec![Vec::new(); 5],
            values_on_rows: false,
            values_at: None,
            had_rows: pivot.rows.clone(),
            had_cols: pivot.cols.clone(),
            row_totals: false,
            col_totals: true,
            error: None,
        };
        use Aggregate::{Average, Sum};
        use Place::{Columns, Filter, None as Unused, Rows, Values};
        // Quarter joins the rows after the two that were there, in their
        // order; Units becomes a second value; Amount keeps its name.
        let d = place(
            [Rows, Rows, Rows, Values, Values],
            [Sum, Sum, Sum, Sum, Average],
        );
        let mut laid = pivot.clone();
        arranged(&mut laid, &d);
        assert_eq!(laid.rows, [1, 0, 2]);
        assert!(laid.cols.is_empty());
        let names: Vec<&str> = laid.data.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["Takings", "Average of Units"]);
        assert!(!laid.row_grand_totals && laid.col_grand_totals);
        // A changed function renames; a filter keeps no item it never had.
        let d = place(
            [Filter, Columns, Unused, Values, Unused],
            [Sum, Sum, Sum, Average, Sum],
        );
        let mut laid = pivot.clone();
        arranged(&mut laid, &d);
        assert!(laid.rows.is_empty());
        assert_eq!(laid.cols, [1]);
        assert_eq!(laid.filters, [(0, None)]);
        assert_eq!(laid.data[0].name, "Average of Amount");

        // A filter set to an item; several values down the side, first.
        let mut d = place(
            [Rows, Filter, Columns, Values, Values],
            [Sum, Sum, Sum, Sum, Sum],
        );
        d.filter_items[1] = Some("Pears".to_owned());
        d.values_on_rows = true;
        d.values_at = Some(0);
        let mut laid = pivot.clone();
        arranged(&mut laid, &d);
        assert_eq!(laid.filters, [(1, Some("Pears".to_owned()))]);
        assert_eq!(
            laid.row_dims(),
            [zcel_core::PivotDim::Values, zcel_core::PivotDim::Field(0)]
        );
        assert_eq!(laid.col_dims(), [zcel_core::PivotDim::Field(2)]);
        // A filter letting several items through: those not ticked off.
        d.filter_multi[1] = true;
        d.filter_hidden[1] = vec!["Figs".to_owned()];
        let mut laid = pivot.clone();
        arranged(&mut laid, &d);
        assert_eq!(laid.filters, [(1, None)]);
        assert!(laid.fields[1].multiple);
        assert_eq!(laid.fields[1].hidden, ["Figs"]);
        // Back to one item, none is hidden.
        d.filter_multi[1] = false;
        arranged(&mut laid, &d);
        assert!(!laid.fields[1].multiple && laid.fields[1].hidden.is_empty());
        assert_eq!(laid.filters, [(1, Some("Pears".to_owned()))]);
        // The places offered for the values follow the fields placed.
        assert_eq!(placed(&d, Rows, &d.had_rows), [0]);
        assert_eq!(placed(&d, Columns, &d.had_cols), [2]);
    }
}
