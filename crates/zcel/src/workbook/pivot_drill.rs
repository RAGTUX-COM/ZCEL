//! Expanding and collapsing a pivot table's items and Show Details in
//! the window: the + and - buttons beside the labels, what a double-click
//! in a table does, and the commands of the ribbon and the cell menu. The
//! grid does the work (`state/pivot_drill.rs`).

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    Action, Context, Div, Menu, MenuItem, MouseButton, MouseDownEvent, actions, div, prelude::*, px,
};
use zcel_core::CellRef;

use super::a11y_shell::{Access, Press, on_expand};
use super::{Workbook, sheet_look};
use crate::state::GridState;

actions!(
    zcel,
    [
        PivotShowDetails,
        PivotExpand,
        PivotCollapse,
        PivotExpandField,
        PivotCollapseField,
        TogglePivotButtons,
        TogglePivotHeaders
    ]
);

/// Collapse to and Expand to: shows the item at the active cell up or down
/// to `field`.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct PivotShowTo {
    pub field: usize,
}

/// The cell menu's items for a cell of a pivot table: Show Details on a
/// value (disabled where the table's options forbid it), Expand/Collapse
/// on a label whose field has another under it or around it.
pub(super) fn context_items(state: &GridState) -> Vec<MenuItem> {
    if state.at_pivot_value() {
        let table = state.active_pivot().map(|i| &state.book.pivot_tables()[i]);
        return vec![MenuItem::Action {
            checked: false,
            disabled: !table.is_some_and(|p| p.options.show_details),
            name: "Show Details".into(),
            action: Box::new(PivotShowDetails),
            os_action: None,
        }];
    }
    let to: Vec<MenuItem> = state
        .pivot_drill_targets()
        .into_iter()
        .map(|(field, name, inside)| {
            let how = if inside { "Expand" } else { "Collapse" };
            let name = format!("{how} to \u{201c}{name}\u{201d}");
            MenuItem::action(name, PivotShowTo { field })
        })
        .collect();
    let whole = state.active_pivot_field_can_collapse();
    if !whole && to.is_empty() {
        return Vec::new();
    }
    let mut items = Vec::new();
    if state.active_pivot_drill().is_some() {
        items.push(MenuItem::action("Expand", PivotExpand));
        items.push(MenuItem::action("Collapse", PivotCollapse));
        items.push(MenuItem::separator());
    }
    if whole {
        items.push(MenuItem::action("Expand Entire Field", PivotExpandField));
        items.push(MenuItem::action(
            "Collapse Entire Field",
            PivotCollapseField,
        ));
    }
    if whole && !to.is_empty() {
        items.push(MenuItem::separator());
    }
    items.extend(to);
    vec![MenuItem::submenu(Menu {
        disabled: false,
        name: "Expand/Collapse".into(),
        items,
    })]
}

impl Workbook {
    pub(super) fn on_pivot_drill_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &PivotShowDetails, _, cx| {
            this.refusable(cx, GridState::show_pivot_details);
        }))
        .on_action(cx.listener(|this, _: &PivotExpand, _, cx| {
            this.refusable(cx, |s| s.expand_pivot_item(true));
        }))
        .on_action(cx.listener(|this, _: &PivotCollapse, _, cx| {
            this.refusable(cx, |s| s.expand_pivot_item(false));
        }))
        .on_action(cx.listener(|this, _: &PivotExpandField, _, cx| {
            this.refusable(cx, |s| s.expand_pivot_field(true));
        }))
        .on_action(cx.listener(|this, _: &PivotCollapseField, _, cx| {
            this.refusable(cx, |s| s.expand_pivot_field(false));
        }))
        .on_action(cx.listener(|this, action: &PivotShowTo, _, cx| {
            let field = action.field;
            this.refusable(cx, |s| s.show_pivot_to(field));
        }))
        .on_action(cx.listener(|this, _: &TogglePivotButtons, _, cx| {
            this.refusable(cx, GridState::toggle_pivot_buttons);
        }))
        .on_action(cx.listener(|this, _: &TogglePivotHeaders, _, cx| {
            this.refusable(cx, GridState::toggle_pivot_headers);
        }))
    }

    /// A double-click on the active cell of a pivot table: the records
    /// behind a value, or an item expanded or collapsed. Says whether it
    /// was one of those; elsewhere the cell is edited.
    pub(super) fn double_click_pivot(&mut self, cx: &mut Context<Self>) -> bool {
        if self.state.at_pivot_value() {
            self.refusable(cx, GridState::show_pivot_details);
        } else if self.state.active_pivot_drill().is_some() {
            self.refusable(cx, GridState::toggle_pivot_item);
        } else {
            return false;
        }
        true
    }

    /// The buttons that expand and collapse the items `row` labels.
    pub(super) fn pivot_drill_buttons(
        &self,
        row: u32,
        cols: &[u32],
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let drills = self.state.pivot_drills();
        let tables = self.state.book.pivot_tables();
        drills
            .iter()
            .filter(|(index, d)| {
                d.at.row == row && cols.contains(&d.at.col) && tables[*index].show_buttons
            })
            .map(|(index, d)| {
                let (index, cell, expanded) = (*index, d.at, d.expanded);
                let style = self.state.style_at(cell);
                let (left, top, side) = sheet_look::drill_place(
                    self.state.col_offset(cell.col),
                    (style.indent, style.lead),
                    self.state.row_height(row),
                    self.state.zoom(),
                );
                let left = self.state.header_width() + self.state.view_x(left, side);
                let item = tables[index].fields[d.field].item_caption(&d.item);
                let name = if expanded {
                    format!("Collapse {item}")
                } else {
                    format!("Expand {item}")
                };
                let press: Press = Rc::new(move |this, _, cx| this.press_drill(cell, cx));
                let id = (
                    "pivot-drill",
                    u64::from(cell.row) << 32 | u64::from(cell.col),
                );
                let button = Access::new(Role::Button, name)
                    .expanded(expanded)
                    .apply(div().id(id))
                    .cursor_pointer()
                    .child(sheet_look::drill_button(side, expanded));
                let button = on_expand(button, expanded, cx, press.clone()).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        press(this, window, cx);
                    }),
                );
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .occlude()
                    .child(button)
            })
            .collect()
    }

    /// Presses the button beside the label at `cell`.
    fn press_drill(&mut self, cell: CellRef, cx: &mut Context<Self>) {
        self.refusable(cx, |s| {
            if !s.commit() {
                return Ok(());
            }
            s.select(cell, false);
            s.toggle_pivot_item()
        });
    }
}

#[cfg(test)]
mod tests {
    use gpui::accesskit::Role;
    use gpui::{Modifiers, TestAppContext, point, px};
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;

    #[gpui::test]
    fn the_buttons_and_a_double_click_work(cx: &mut TestAppContext) {
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                let rows = [
                    ["Region", "City", "Amount"],
                    ["North", "Oslo", "10"],
                    ["South", "Rome", "20"],
                ];
                for (r, row) in rows.iter().enumerate() {
                    for (c, text) in row.iter().enumerate() {
                        s.select(CellRef::new(r as u32, c as u32), false);
                        s.type_text(text);
                        s.commit();
                    }
                }
                s.select(CellRef::new(0, 0), false);
                s.insert_pivot_table().unwrap();
                s.arrange_pivot(0, |p| p.rows = vec![0, 1]).unwrap();
            })
        });
        vcx.run_until_parked();
        let state_of = |name: &str| {
            seen::last_frame()
                .iter()
                .find(|a| a.role == Role::Button && a.label == name)
                .map(|a| a.expanded)
        };
        assert_eq!(state_of("Collapse North"), Some(Some(true)));
        assert_eq!(state_of("Collapse South"), Some(Some(true)));
        // The button beside North, in A4.
        let (x, y) = wb.read_with(vcx, |wb, _| {
            let s = &wb.state;
            (
                wb.grid_left() + s.header_width() + 9.,
                wb.grid_top() + s.header_height() + wb.row_y(3) + s.row_height(3) / 2.,
            )
        });
        vcx.simulate_click(point(px(x), px(y)), Modifiers::default());
        vcx.run_until_parked();
        assert_eq!(state_of("Expand North"), Some(Some(false)));
        assert_eq!(state_of("Collapse South"), Some(Some(true)));

        // A double-click on the label expands it, on a value shows its
        // records, and anywhere else is left to edit the cell.
        wb.update(vcx, |wb, cx| {
            assert!(wb.double_click_pivot(cx));
            assert!(wb.state.pivot_drills()[0].1.expanded);
            wb.update(cx, |s| s.select(CellRef::new(2, 0), false));
            assert!(!wb.double_click_pivot(cx));
            wb.update(cx, |s| s.select(CellRef::new(3, 1), false));
            assert!(wb.double_click_pivot(cx));
            assert_eq!(wb.state.book.tables().len(), 1);
        });
        vcx.run_until_parked();
    }
}
