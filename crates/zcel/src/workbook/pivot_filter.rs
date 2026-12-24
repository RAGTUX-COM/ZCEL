//! A report filter's drop-down: the button beside each filter above a
//! pivot table, and the list it opens, as Excel's: a search box, the
//! field's items, Select Multiple Items, OK and Cancel.

use std::rc::Rc;

use gpui::accesskit::{HasPopup, Role};
use gpui::{Context, Div, MouseButton, MouseDownEvent, SharedString, Window, div, prelude::*, px};
use zcel_core::{CellRef, FieldKind, PivotTable, TextBuffer};

use super::a11y_shell::{Access, Press, on_expand};
use super::dialog_field::column;
use super::document::Notice;
use super::pivot_dialogs::FieldDialogs;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, controls, dialog, flyout, sheet_look, widgets};
use crate::state::FilterChoice;

const MENU_W: f32 = 240.;
const LIST_H: f32 = 180.;
/// The most items the list shows at once; the search finds the others.
const MOST_ITEMS: usize = 500;

/// The open drop-down of one report filter.
pub(super) struct FilterDialog {
    pub(super) index: usize,
    pub(super) name: String,
    field: usize,
    /// The cell whose button opened it.
    cell: CellRef,
    pub(super) search: TextBuffer,
    /// Each item, as the table knows it and as it is shown, and whether
    /// it is ticked.
    items: Vec<(String, SharedString, bool)>,
    multiple: bool,
    /// The one item let through, or all of them (`None`), when not
    /// `multiple`.
    chosen: Option<String>,
}

impl FilterDialog {
    /// The places of the items the search leaves.
    fn found(&self) -> Vec<usize> {
        let search = self.search.text().trim().to_lowercase();
        (0..self.items.len())
            .filter(|i| self.items[*i].1.to_lowercase().contains(&search))
            .collect()
    }

    /// What OK would let through; `None` with nothing ticked, when there
    /// is no OK to press, as in Excel.
    fn choice(&self) -> Option<FilterChoice> {
        if !self.multiple {
            return Some(match &self.chosen {
                Some(item) => FilterChoice::One(item.clone()),
                None => FilterChoice::All,
            });
        }
        let hidden: Vec<String> = self
            .items
            .iter()
            .filter(|(_, _, on)| !on)
            .map(|(item, _, _)| item.clone())
            .collect();
        (hidden.len() < self.items.len()).then_some(FilterChoice::Several { hidden })
    }

    /// Select Multiple Items turned on or off: what is let through stays
    /// as near as it can.
    fn set_multiple(&mut self, multiple: bool) {
        self.multiple = multiple;
        if multiple {
            for (item, _, on) in &mut self.items {
                *on = self.chosen.as_ref().is_none_or(|c| c == item);
            }
        } else {
            let mut on = self.items.iter().filter(|(_, _, on)| *on);
            self.chosen = match (on.next(), on.next()) {
                (Some((item, _, _)), None) => Some(item.clone()),
                _ => None,
            };
        }
    }
}

/// `item` as a list shows it: its own name, and a date as a date.
pub(super) fn item_shown(
    pivot: &PivotTable,
    field: usize,
    kind: FieldKind,
    item: &str,
) -> SharedString {
    let caption = pivot.fields[field].item_caption(item);
    if caption == item
        && kind == FieldKind::Dates
        && let Ok(serial) = item.parse::<f64>()
        && let Some(d) = zcel_core::format::serial_to_datetime(serial)
    {
        return format!("{}/{}/{}", d.month, d.day, d.year).into();
    }
    caption.to_owned().into()
}

impl Workbook {
    /// The drop-down buttons of the report filters `row` holds.
    pub(super) fn pivot_filter_buttons(
        &self,
        row: u32,
        cols: &[u32],
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let sheet = self.state.sheet();
        let row_h = self.state.row_height(row);
        let mut buttons = Vec::new();
        for (index, pivot) in self.state.book.pivot_tables().iter().enumerate() {
            if pivot.sheet != sheet {
                continue;
            }
            for (cell, field) in pivot.filter_cells() {
                if cell.row != row || !cols.contains(&cell.col) {
                    continue;
                }
                let filtered = pivot.filters_out(field);
                let right = self.state.col_offset(cell.col) + self.state.col_width(cell.col);
                let (left, top, side) = sheet_look::dropdown_place(
                    self.state.header_width() + right,
                    row_h,
                    self.state.zoom(),
                    false,
                );
                let look = if filtered {
                    sheet_look::Dropdown::Filtered
                } else {
                    sheet_look::Dropdown::Arrow
                };
                let name = format!("Filter {}", pivot.fields[field].shown_name());
                let button = Access::new(Role::Button, name)
                    .description(if filtered { "Filtered" } else { "" })
                    .popup(HasPopup::Dialog)
                    .expanded(false)
                    .apply(div().id(("pivot-filter", cell.row as usize)))
                    .cursor_pointer()
                    .child(sheet_look::dropdown_button(side, look));
                let open: Press = Rc::new(move |this, window, cx| {
                    this.open_pivot_filter(index, field, cell, window, cx);
                });
                let button = on_expand(button, false, cx, open.clone()).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        open(this, window, cx);
                    }),
                );
                buttons.push(
                    div()
                        .absolute()
                        .left(px(left))
                        .top(px(top))
                        .occlude()
                        .child(button),
                );
            }
        }
        buttons
    }

    /// Alt+Down on a report filter's cell: opens its list.
    pub(super) fn open_pivot_filter_at_active(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (sheet, active) = (self.state.sheet(), self.state.active());
        let tables = self.state.book.pivot_tables().iter().enumerate();
        let found = tables
            .filter(|(_, p)| p.sheet == sheet)
            .flat_map(|(i, p)| p.filter_cells().into_iter().map(move |(c, f)| (i, c, f)))
            .find(|(_, cell, _)| *cell == active);
        if let Some((index, cell, field)) = found {
            self.open_pivot_filter(index, field, cell, window, cx);
        }
        found.is_some()
    }

    fn open_pivot_filter(
        &mut self,
        index: usize,
        field: usize,
        cell: CellRef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.state.is_grouped() {
            self.notice = Some(Notice::error(super::sheet_group::NOT_IN_GROUP));
            cx.notify();
            return;
        }
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let kind = self.state.book.pivot_field_kind(index, field);
        let Some(pivot) = self.state.book.pivot_tables().get(index) else {
            return;
        };
        let f = &pivot.fields[field];
        let chosen = pivot
            .filters
            .iter()
            .find(|(i, _)| *i == field)
            .and_then(|(_, item)| item.clone());
        let items = f
            .items
            .iter()
            .map(|item| {
                let on = match &chosen {
                    Some(only) => only == item,
                    None => !f.hidden.contains(item),
                };
                (item.clone(), item_shown(pivot, field, kind, item), on)
            })
            .collect();
        self.pivots.fields = FieldDialogs {
            filter: Some(FilterDialog {
                index,
                name: pivot.name.clone(),
                field,
                cell,
                search: TextBuffer::default(),
                items,
                multiple: f.multiple || !f.hidden.is_empty(),
                chosen,
            }),
            ..FieldDialogs::default()
        };
        self.state.select(cell, false);
        window.focus(&self.pivots.focus, cx);
        cx.notify();
    }

    fn apply_pivot_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.pivots.fields.filter.as_ref() else {
            return;
        };
        let Some(choice) = d.choice() else {
            return;
        };
        let (index, field) = (d.index, d.field);
        let mut result = Ok(());
        self.apply(cx, |s| result = s.set_pivot_filter(index, field, choice));
        self.close_field_dialogs(window, cx);
        if let Err(e) = result {
            self.field_notice(&e, cx);
        }
    }

    fn edit_pivot_filter(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut FilterDialog)) {
        if let Some(d) = &mut self.pivots.fields.filter {
            f(d);
            cx.notify();
        }
    }

    /// The open list, under its button.
    pub(super) fn filter_panel(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let d = self.pivots.fields.filter.as_ref()?;
        let pivot = self.state.book.pivot_tables().get(d.index)?;
        let title = format!("Filter {}", pivot.fields.get(d.field)?.shown_name());
        let viewport = window.viewport_size();
        let most = |size: gpui::Pixels, taken: f32| (f32::from(size) - taken).max(0.);
        let left = (self.state.header_width() + self.state.col_offset(d.cell.col))
            .clamp(0., most(viewport.width, MENU_W));
        let top = (self.grid_top() + self.state.header_height() + self.row_y(d.cell.row + 1))
            .clamp(0., most(viewport.height, LIST_H + 130.));
        let search = self.pivot_text("Search", &d.search, 0, window, cx);
        let found = d.found();
        let searching = !d.search.text().trim().is_empty();
        let list = if d.multiple {
            let all = found.iter().all(|i| d.items[*i].2);
            let name = if searching {
                "(Select All Search Results)"
            } else {
                "(All)"
            };
            let places = found.clone();
            let every = dialog::checkbox(name, all, cx, move |this, _, cx| {
                let places = places.clone();
                this.edit_pivot_filter(cx, |d| {
                    for i in places {
                        d.items[i].2 = !all;
                    }
                });
            });
            let rows: Vec<_> = found
                .iter()
                .take(MOST_ITEMS)
                .map(|i| {
                    let (i, (_, shown, on)) = (*i, &d.items[*i]);
                    dialog::checkbox(shown.clone(), *on, cx, move |this, _, cx| {
                        this.edit_pivot_filter(cx, |d| d.items[i].2 ^= true);
                    })
                })
                .collect();
            controls::list_box(dialog::list("Items"))
                .h(px(LIST_H))
                .px_1()
                .overflow_y_scroll()
                .child(every)
                .children(rows)
        } else {
            let all = (!searching).then(|| {
                let on = d.chosen.is_none();
                widgets::row(0, "(All)", on, on, cx, |this, _, cx| {
                    this.edit_pivot_filter(cx, |d| d.chosen = None);
                })
            });
            let rows: Vec<_> = found
                .iter()
                .take(MOST_ITEMS)
                .map(|i| {
                    let (item, shown, _) = &d.items[*i];
                    let on = d.chosen.as_ref() == Some(item);
                    let item = item.clone();
                    widgets::row(i + 1, shown.clone(), on, on, cx, move |this, _, cx| {
                        let item = item.clone();
                        this.edit_pivot_filter(cx, |d| d.chosen = Some(item));
                    })
                })
                .collect();
            widgets::list_box("Items", LIST_H)
                .children(all)
                .children(rows)
        };
        let several = dialog::checkbox("Select Multiple Items", d.multiple, cx, |this, _, cx| {
            this.edit_pivot_filter(cx, |d| d.set_multiple(!d.multiple))
        });
        let ok = if d.choice().is_some() {
            dialog::default_button("OK", cx, Self::apply_pivot_filter)
        } else {
            dialog::disabled_button("OK")
        };
        let buttons =
            dialog::buttons([ok, dialog::button("Cancel", cx, Self::close_field_dialogs)]);
        let panel = Access::new(Role::Dialog, title)
            .modal()
            .apply(dialog::surface("pivot-filter-menu", cx))
            .key_context("PivotFields")
            .track_focus(&self.pivots.focus);
        let panel = flyout::menu_box(panel)
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(MENU_W))
            .px_2()
            .occlude()
            .child(
                column()
                    .gap_1()
                    .child(search)
                    .child(list)
                    .child(div().flex().child(several))
                    .child(buttons),
            )
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.apply_pivot_filter(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_field_dialogs(window, cx);
            }));
        let panel = self.text_keys(panel, TextTarget::Pivot, cx);
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::backdrop(cx, Self::close_field_dialogs))
                .child(panel),
        )
    }
}
