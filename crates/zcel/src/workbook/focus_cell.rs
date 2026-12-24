//! View > Focus Cell: the active cell's row and column shaded, in every
//! window, until it is switched off or zcel closes; and, with Show
//! Auto-Highlight, while Find goes from match to match. As in Excel
//! nothing of it is saved with a workbook.

use gpui::{Action, App, Context, Div, Global, Menu, MenuItem, actions, div, prelude::*, px};
use zcel_core::{CellRange, CellRef, Color};

use super::format_cells::{BASE_NAMES, BASES, STANDARD, STANDARD_NAMES};
use super::{Workbook, styling};

actions!(zcel, [ToggleFocusCell, ToggleAutoHighlight]);

/// Shades the active cell's row and column in another colour.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct SetFocusCellColor {
    pub color: Color,
}

/// How much of the colour lies over the cells: Excel's green (00B050)
/// makes white C6EDD8, yellow C7EE11 and black text 002711.
const STRENGTH: f32 = 0.22;

/// What the Focus Cell button's menu sets, for all windows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FocusCell {
    pub on: bool,
    pub color: Color,
    /// Show it while Find moves, though it is off.
    pub with_find: bool,
}

impl Default for FocusCell {
    fn default() -> Self {
        Self {
            on: false,
            color: Color::rgb(0x00B050),
            with_find: true,
        }
    }
}

/// What the windows open have, for the next one to open.
struct Shared(FocusCell);
impl Global for Shared {}

impl FocusCell {
    pub(super) fn shared(cx: &App) -> Self {
        cx.try_global::<Shared>().map(|s| s.0).unwrap_or_default()
    }
}

/// The Focus Cell button's menu.
pub fn focus_cell_menu(focus: FocusCell) -> Vec<MenuItem> {
    let color = |(name, rgb): (&&'static str, u32)| {
        let color = Color::rgb(rgb);
        MenuItem::action(*name, SetFocusCellColor { color }).checked(color == focus.color)
    };
    let mut colors: Vec<_> = BASE_NAMES.iter().zip(BASES).map(color).collect();
    colors.push(MenuItem::separator());
    colors.extend(STANDARD_NAMES.iter().zip(STANDARD).map(color));
    vec![
        MenuItem::action("Focus Cell", ToggleFocusCell).checked(focus.on),
        MenuItem::submenu(Menu {
            disabled: false,
            name: "Focus Cell Color".into(),
            items: colors,
        }),
        MenuItem::action("Show Auto-Highlight", ToggleAutoHighlight).checked(focus.with_find),
    ]
}

/// The stretches, as start and end, of the `lines` (start, size) that
/// `wanted` picks by number, those that touch joined.
fn stretches(lines: &[(u32, f32, f32)], wanted: impl Fn(u32) -> bool) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::new();
    for (_, start, size) in lines.iter().filter(|(line, ..)| wanted(*line)) {
        match out.last_mut() {
            Some((_, end)) if (*end - start).abs() < 0.01 => *end = start + size,
            _ => out.push((*start, start + size)),
        }
    }
    out
}

impl Workbook {
    pub(super) fn focus_cell_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ToggleFocusCell, _, cx| {
            this.set_focus_cell(cx, |f| f.on ^= true);
        }))
        .on_action(cx.listener(|this, _: &ToggleAutoHighlight, _, cx| {
            this.set_focus_cell(cx, |f| f.with_find ^= true);
        }))
        .on_action(cx.listener(|this, set: &SetFocusCellColor, _, cx| {
            let color = set.color;
            this.set_focus_cell(cx, |f| f.color = color);
        }))
    }

    /// Changes what every window has.
    fn set_focus_cell(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut FocusCell)) {
        change(&mut self.focus_cell);
        let focus = self.focus_cell;
        cx.set_global(Shared(focus));
        for handle in cx.windows() {
            if let Some(handle) = handle.downcast::<Workbook>() {
                // This window is being updated already and is passed over.
                let _ = handle.update(cx, |wb, _, cx| {
                    wb.focus_cell = focus;
                    cx.notify();
                });
            }
        }
        cx.notify();
    }

    /// The bars, as left, top, width and height in the cell area, over
    /// the active cell's column and row where the selection is not.
    /// `rows` and `cols` are those on screen.
    fn focus_bars(&self, rows: &[u32], cols: &[u32]) -> Vec<[f32; 4]> {
        let state = &self.state;
        let rows: Vec<_> = rows
            .iter()
            .map(|&r| (r, state.row_offset(r), state.shown_row_height(r)))
            .collect();
        let mut cols: Vec<_> = cols
            .iter()
            .map(|&c| (c, state.col_left(c), state.shown_col_width(c)))
            .collect();
        // From left to right, whichever way the sheet runs.
        cols.sort_by(|a, b| a.1.total_cmp(&b.1));
        let active = state.active();
        let cell = state
            .merge_at(active)
            .unwrap_or_else(|| CellRange::single(active));
        let selection = state.selection();
        let in_cell = |r: u32, c: u32| cell.contains(CellRef::new(r, c));
        let selected_row = |r| selection.contains_row(r);
        let selected_col = |c| selection.contains_col(c);
        let mut bars = Vec::new();
        for (left, right) in stretches(&cols, |c| in_cell(cell.start.row, c)) {
            for (top, bottom) in stretches(&rows, |r| !selected_row(r)) {
                bars.push([left, top, right - left, bottom - top]);
            }
        }
        for (top, bottom) in stretches(&rows, |r| in_cell(r, cell.start.col)) {
            for (left, right) in stretches(&cols, |c| !selected_col(c)) {
                bars.push([left, top, right - left, bottom - top]);
            }
        }
        bars
    }

    /// The shading over the cells, their text and gridlines too, as in
    /// Excel.
    pub(super) fn focus_layer(&self, rows: &[u32], cols: &[u32]) -> Vec<Div> {
        let found = self.focus_cell.with_find && self.find_is_on(self.state.here());
        if !self.focus_cell.on && !found {
            return Vec::new();
        }
        let mut color = styling::color(self.focus_cell.color);
        color.a = STRENGTH;
        self.focus_bars(rows, cols)
            .into_iter()
            .map(|[left, top, width, height]| {
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(width))
                    .h(px(height))
                    .bg(color)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use zcel_core::Book;

    use super::*;
    use crate::workbook::key_bindings;
    use crate::workbook::{Find, FindNext};

    #[gpui::test]
    fn the_active_cells_row_and_column_are_shaded_but_not_the_selection(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, "B3".parse().unwrap(), "needle")
            .unwrap();
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        let (rows, cols) = ([0, 1, 2, 3, 4], [0, 1, 2, 3]);
        let bars = |wb: &Workbook| wb.focus_layer(&rows, &cols).len();
        wb.update(vcx, |wb, cx| {
            assert_eq!(bars(wb), 0, "off when zcel starts");
            wb.update(cx, |s| {
                s.select("B2".parse().unwrap(), false);
                s.select("C3".parse().unwrap(), true);
            });
        });
        vcx.dispatch_action(ToggleFocusCell);
        wb.read_with(vcx, |wb, _| {
            let (w, h) = (wb.state.col_width(0), wb.state.row_height(0));
            assert_eq!(
                wb.focus_bars(&rows, &cols),
                [
                    // Column B above and below the selection, then row 2
                    // to its left and right.
                    [w, 0., w, h],
                    [w, 3. * h, w, 2. * h],
                    [0., h, w, h],
                    [3. * w, h, w, h],
                ]
            );
            assert_eq!(bars(wb), 4);
        });
        // The next window has it too.
        let second = vcx.update(|_, cx| FocusCell::shared(cx));
        assert!(second.on);
        vcx.dispatch_action(ToggleFocusCell);
        assert_eq!(wb.read_with(vcx, |wb, _| bars(wb)), 0);

        // Off, it shows where Find has gone, until the selection moves.
        vcx.dispatch_action(Find);
        vcx.simulate_input("needle");
        vcx.dispatch_action(FindNext);
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| bars(wb)), 4);
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| s.select("D4".parse().unwrap(), false));
            assert_eq!(bars(wb), 0);
        });
        vcx.dispatch_action(FindNext);
        vcx.dispatch_action(ToggleAutoHighlight);
        assert_eq!(wb.read_with(vcx, |wb, _| bars(wb)), 0);
    }

    #[gpui::test]
    fn a_merged_active_cell_shades_all_its_rows_and_columns(cx: &mut TestAppContext) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let merged = CellRange::new("B2".parse().unwrap(), "C3".parse().unwrap());
        book.merge(sheet, merged).unwrap();
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| s.select("B2".parse().unwrap(), false));
            let (w, h) = (wb.state.col_width(0), wb.state.row_height(0));
            assert_eq!(
                wb.focus_bars(&[0, 1, 2, 3], &[0, 1, 2]),
                [
                    [w, 0., 2. * w, h],
                    [w, 3. * h, 2. * w, h],
                    [0., h, w, 2. * h],
                ]
            );
        });
    }
}
