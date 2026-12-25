//! Pivot tables in the window: the PivotTable menu and the cell menu's
//! PivotTable items (among them the layout: Report Layout, Subtotals,
//! Grand Totals, repeated labels and blank lines). The PivotTable Fields
//! pane is in `pivot_fields.rs`, the dialogs in `pivot_dialogs.rs`,
//! `pivot_settings.rs` and `pivot_manage.rs`, a report filter's list in `pivot_filter.rs`.

use gpui::{
    Action, Context, Div, FocusHandle, KeyBinding, Menu, MenuItem, Window, actions, prelude::*,
};
use zcel_core::{PivotLayout, PivotSubtotals};

use super::Workbook;
use super::document::Notice;
use super::pivot_dialogs::{
    FieldDialogs, PivotCalculatedField, PivotCalculatedItem, PivotGroup, PivotUngroup,
    PivotValueSettings,
};
use super::pivot_fields::FieldsPane;
use super::pivot_settings::Makes;
use crate::state::{GridState, PivotDesign};

actions!(
    zcel,
    [
        InsertPivotTable,
        RefreshPivot,
        RefreshAllPivots,
        PivotFields,
        PivotFieldSettings,
        PivotGetPivotData,
        PivotOptions,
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
    let mut items = super::pivot_sort::context_items(state);
    items.extend(super::pivot_drill::context_items(state));
    if !items.is_empty() {
        items.push(MenuItem::separator());
    }
    items.extend([
        MenuItem::action("Refresh", RefreshPivot),
        MenuItem::action("Fields…", PivotFields),
        MenuItem::action("Field Settings…", PivotFieldSettings),
        MenuItem::action("Value Field Settings…", PivotValueSettings),
        MenuItem::action("PivotTable Options…", PivotOptions),
        MenuItem::separator(),
    ]);
    items.extend(super::pivot_manage::menu_items());
    items.extend([
        MenuItem::separator(),
        MenuItem::action("Group…", PivotGroup),
        MenuItem::action("Ungroup", PivotUngroup),
        MenuItem::action("Insert Calculated Field…", PivotCalculatedField),
        MenuItem::action("Insert Calculated Item…", PivotCalculatedItem),
        MenuItem::separator(),
    ]);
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

pub(super) struct PivotUi {
    /// The PivotTable Fields pane (`pivot_fields.rs`).
    pub(super) pane: FieldsPane,
    /// The dialog that is open, if one is.
    pub(super) fields: FieldDialogs,
    pub(super) focus: FocusHandle,
}

impl PivotUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            pane: FieldsPane::new(cx),
            fields: FieldDialogs::default(),
            focus: cx.focus_handle(),
        }
    }
}

pub(super) fn menu() -> Menu {
    let mut items = vec![
        MenuItem::action("Insert PivotTable…", InsertPivotTable),
        MenuItem::action("Fields…", PivotFields),
        MenuItem::action("Field Settings…", PivotFieldSettings),
        MenuItem::action("Value Field Settings…", PivotValueSettings),
        MenuItem::action("PivotTable Options…", PivotOptions),
        MenuItem::action(
            "Show Report Filter Pages…",
            super::pivot_pages::ShowReportFilterPages,
        ),
        MenuItem::action("PivotTable Styles…", super::pivot_styles::PivotStyles),
        MenuItem::separator(),
        MenuItem::action("Group…", PivotGroup),
        MenuItem::action("Ungroup", PivotUngroup),
        MenuItem::action("Insert Calculated Field…", PivotCalculatedField),
        MenuItem::action("Insert Calculated Item…", PivotCalculatedItem),
        MenuItem::separator(),
    ];
    items.extend(design_items(None));
    items.extend([MenuItem::separator()]);
    items.extend(super::pivot_manage::menu_items());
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
        let root = Self::on_pivot_manage_actions(root, cx);
        let root = Self::on_pivot_recommend_actions(root, cx);
        let root = Self::on_pivot_sort_actions(root, cx);
        let root = Self::on_pivot_style_actions(root, cx);
        root.on_action(cx.listener(|this, _: &InsertPivotTable, window, cx| {
            this.open_create_pivot(Makes::Table, window, cx);
        }))
        .on_action(cx.listener(|this, _: &PivotOptions, window, cx| {
            this.open_pivot_options(window, cx);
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
        .on_action(cx.listener(|this, _: &PivotGetPivotData, _, cx| {
            let on = !this.state.pivot_formulas();
            this.state.set_pivot_formulas(on);
            super::settings::set_pivot_formulas(on, cx);
            cx.notify();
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
    pub(super) fn pivot_notice(
        &mut self,
        result: Result<Option<String>, String>,
        cx: &mut Context<Self>,
    ) {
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

    pub(super) fn pivot_dialog_open(&self) -> bool {
        self.pivots.fields.is_open()
    }

    pub(super) fn render_pivot_dialogs(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if self.pivots.fields.is_open() {
            return self.render_field_dialogs(window, cx);
        }
        None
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
