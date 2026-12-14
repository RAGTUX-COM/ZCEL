//! Pivot tables in the window: the PivotTable menu and the cell menu's
//! PivotTable items (among them the layout: Report Layout, Subtotals,
//! Grand Totals, repeated labels and blank lines), and Field Settings,
//! which lays out one field. The PivotTable Fields pane is in
//! `pivot_fields.rs`.

use gpui::{
    Action, Context, Div, FocusHandle, KeyBinding, Menu, MenuItem, SharedString, Stateful, Window,
    actions, div, prelude::*, px,
};
use zcel_core::{FieldLayout, PivotLayout, PivotSubtotals};

use super::document::Notice;
use super::pivot_dialogs::{
    FieldDialogs, PivotCalculatedField, PivotCalculatedItem, PivotGroup, PivotUngroup,
    PivotValueSettings,
};
use super::pivot_fields::FieldsPane;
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
/// Field Settings: how one field of a table is laid out.
pub(super) struct FieldDialog {
    index: usize,
    name: String,
    field: usize,
    layout: FieldLayout,
    error: Option<String>,
}

pub(super) struct PivotUi {
    /// The PivotTable Fields pane (`pivot_fields.rs`).
    pub(super) pane: FieldsPane,
    pub(super) field_dialog: Option<FieldDialog>,
    /// Value Field Settings, Grouping, Insert Calculated Field and Item.
    pub(super) fields: FieldDialogs,
    pub(super) focus: FocusHandle,
}

impl PivotUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            pane: FieldsPane::new(cx),
            field_dialog: None,
            fields: FieldDialogs::default(),
            focus: cx.focus_handle(),
        }
    }
}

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

impl Workbook {
    pub(super) fn on_pivot_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &InsertPivotTable, _, cx| {
            let mut result = Ok(());
            this.update(cx, |s| result = s.insert_pivot_table());
            match result {
                // A new table is arranged straight away: its fields show.
                Ok(()) => this.show_field_list(cx),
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
            this.toggle_field_list(window, cx);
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
        self.open_field_settings_for(index, field, window, cx);
    }

    /// Field Settings for field `field` of pivot table `index`.
    pub(super) fn open_field_settings_for(
        &mut self,
        index: usize,
        field: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let Some(pivot) = self.state.book.pivot_tables().get(index) else {
            return;
        };
        if pivot.fields.get(field).is_none() {
            return;
        }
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

    pub(super) fn pivot_dialog_open(&self) -> bool {
        self.pivots.field_dialog.is_some() || self.pivots.fields.is_open()
    }

    pub(super) fn render_pivot_dialogs(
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
        None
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
                .child(dialog::modal_backdrop(cx))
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
