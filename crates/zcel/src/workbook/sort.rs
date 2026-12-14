//! The Sort dialog, laid out as Excel's: a row of buttons that add,
//! delete, copy and move levels, the list of levels with a combo box each
//! for the column, what to sort on and the order, and Options for the
//! case of letters.

use std::rc::Rc;

use gpui::{
    Context, Div, FocusHandle, MenuItem, MouseButton, MouseDownEvent, SharedString, Stateful,
    Window, actions, div, prelude::*, px,
};
use zcel_core::{CellRange, Color, SheetId, SortKey};

use super::controls::Glyph;
use super::dialog_field::{self, error_line, glyph_button};
use super::{Cancel, Confirm, Workbook, colors, controls, dialog, widgets};
use crate::workbook::tokens::TokenStyle;

actions!(zcel, [SortDialog]);

/// Excel's Sort dialog is 600 wide with its frame. Its list has three
/// columns of 190: what the level is called (46) with the column's
/// combo box, then a combo box each for what to sort on and the order.
const DIALOG_W: f32 = 600.;
const LEAD_W: f32 = 46.;
const COLUMN_W: f32 = 136.;
const SORT_ON_W: f32 = 182.;
const ORDER_W: f32 = 182.;
/// The list of levels with its heading row: 166 in Excel.
const LEVELS_H: f32 = 166.;
const LEVEL_H: f32 = 26.;
const OPTIONS_W: f32 = 194.;
const DIALOG_CONTEXT: &str = "SortDialog";
/// As many levels as Excel takes.
const MAX_KEYS: usize = 64;

/// What Excel sorts on, in its order. zcel sorts on the first two.
const SORT_ON: [&str; 4] = [
    "Cell Values",
    "Cell Color",
    "Font Color",
    "Conditional Formatting Icon",
];

/// One level of the sort.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Level {
    col: u32,
    descending: bool,
    /// Sort on the cells' fill colour, not their values.
    by_color: bool,
    /// The colour that goes on top or on the bottom; `None` is Excel's
    /// "No Cell Color", which zcel cannot sort on, so the level waits.
    color: Option<Color>,
}

impl Level {
    const fn on(col: u32) -> Self {
        Self {
            col,
            descending: false,
            by_color: false,
            color: None,
        }
    }

    /// The level as the sort takes it, or `None` when it sorts nothing.
    fn key(&self, case_sensitive: bool) -> Option<SortKey> {
        let key = if self.descending {
            SortKey::descending(self.col)
        } else {
            SortKey::ascending(self.col)
        }
        .with_case(case_sensitive);
        match (self.by_color, self.color) {
            (false, _) => Some(key),
            (true, Some(color)) => Some(key.by_color(color)),
            (true, None) => None,
        }
    }
}

pub(super) struct SortDialogState {
    sheet: SheetId,
    range: CellRange,
    header: bool,
    case_sensitive: bool,
    levels: Vec<Level>,
    /// The level Delete, Copy and the two Move buttons act on.
    selected: usize,
    /// The Sort Options dialog over this one, with its Case sensitive box
    /// as it stands there.
    options: Option<bool>,
    error: Option<String>,
}

impl SortDialogState {
    /// Moves the selected level one place up or down.
    fn move_selected(&mut self, up: bool) {
        let at = self.selected;
        let to = if up { at.checked_sub(1) } else { Some(at + 1) };
        if let Some(to) = to.filter(|to| *to < self.levels.len() && at < self.levels.len()) {
            self.levels.swap(at, to);
            self.selected = to;
        }
    }

    fn delete_selected(&mut self) {
        if self.selected < self.levels.len() {
            self.levels.remove(self.selected);
            self.selected = self.selected.min(self.levels.len().saturating_sub(1));
        }
    }

    fn copy_selected(&mut self) {
        if let Some(level) = self.levels.get(self.selected).copied()
            && self.levels.len() < MAX_KEYS
        {
            self.levels.insert(self.selected + 1, level);
            self.selected += 1;
        }
    }

    fn add(&mut self) {
        if self.levels.len() < MAX_KEYS {
            self.levels.push(Level::on(self.range.start.col));
            self.selected = self.levels.len() - 1;
        }
    }
}

pub(super) struct SortUi {
    pub(super) dialog: Option<SortDialogState>,
    pub(super) focus: FocusHandle,
}

impl SortUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
        }
    }
}

pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![MenuItem::action("Sort…", SortDialog)]
}

impl Workbook {
    pub(super) fn open_sort_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.commit() {
            cx.notify();
            return;
        }
        let Some((range, header)) = self.state.sort_scope() else {
            self.notice = Some(super::document::Notice::error(
                "Select a cell in the data to sort",
            ));
            cx.notify();
            return;
        };
        self.sort_ui.dialog = Some(SortDialogState {
            sheet: self.state.sheet(),
            range,
            header,
            case_sensitive: false,
            levels: vec![Level::on(self.state.active().col)],
            selected: 0,
            options: None,
            error: None,
        });
        window.focus(&self.sort_ui.focus, cx);
        cx.notify();
    }

    fn close_sort_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sort_ui.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn edit_sort_dialog(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut SortDialogState)) {
        if let Some(d) = &mut self.sort_ui.dialog {
            f(d);
            cx.notify();
        }
    }

    /// Changes the level `i`, which becomes the selected one.
    fn edit_sort_level(&mut self, i: usize, cx: &mut Context<Self>, f: impl FnOnce(&mut Level)) {
        self.edit_sort_dialog(cx, |d| {
            if let Some(level) = d.levels.get_mut(i) {
                f(level);
                d.selected = i;
                d.error = None;
            }
        });
    }

    fn apply_sort_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.sort_ui.dialog.as_ref() else {
            return;
        };
        let keys: Vec<SortKey> = d
            .levels
            .iter()
            .filter_map(|l| l.key(d.case_sensitive))
            .collect();
        // With no level there is nothing to sort, as in Excel.
        if keys.is_empty() {
            self.close_sort_dialog(window, cx);
            return;
        }
        let (range, header) = (d.range, d.header);
        let mut result = Ok(());
        self.apply(cx, |s| result = s.sort_with_keys(range, header, keys));
        match result {
            Ok(()) => self.close_sort_dialog(window, cx),
            Err(e) => self.edit_sort_dialog(cx, |d| d.error = Some(e.to_owned())),
        }
    }

    /// The row of the level `i`: what it is called, then its three
    /// combo boxes. A press on it selects it.
    fn sort_level_row(
        &self,
        i: usize,
        d: &SortDialogState,
        columns: &[(u32, SharedString)],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let level = d.levels[i];
        let (range, header) = (d.range, d.header);
        let lead = if i == 0 { "Sort by" } else { "Then by" };
        let labels: Vec<SharedString> = columns.iter().map(|(_, label)| label.clone()).collect();
        let cols: Rc<[u32]> = columns.iter().map(|(col, _)| *col).collect();
        let column = widgets::combo(
            lead,
            &labels,
            cols.iter().position(|col| *col == level.col),
            &[],
            COLUMN_W,
            cx,
            move |this, at, _, cx| {
                let col = cols[at];
                this.edit_sort_level(i, cx, |l| {
                    if l.col != col {
                        *l = Level::on(col);
                    }
                });
            },
        );
        let colors_here = self.state.sort_colors(range, level.col, header);
        let first_color = colors_here.first().copied();
        // Without a filled cell in the column there is no colour to sort
        // on; the font's colour and icons zcel does not sort on.
        let unavailable: &[usize] = if colors_here.is_empty() {
            &[1, 2, 3]
        } else {
            &[2, 3]
        };
        let on = SORT_ON.map(SharedString::new_static);
        let sort_on = widgets::combo(
            "Sort On",
            &on,
            Some(usize::from(level.by_color)),
            unavailable,
            SORT_ON_W,
            cx,
            move |this, at, _, cx| {
                this.edit_sort_level(i, cx, |l| {
                    l.by_color = at == 1;
                    l.color = if l.by_color { first_color } else { None };
                    l.descending = false;
                });
            },
        );
        let order = if level.by_color {
            let swatches: Vec<widgets::Swatch> = colors_here
                .iter()
                .map(|c| {
                    let name = SharedString::from(format!("#{:06X}", c.to_rgb()));
                    (name, super::styling::color(*c))
                })
                .collect();
            let selected = match level.color {
                None => Some(0),
                Some(c) => colors_here
                    .iter()
                    .position(|h| h.to_rgb() == c.to_rgb())
                    .map(|at| at + 1),
            };
            let other = level.color.map(|c| {
                let name = SharedString::from(format!("#{:06X}", c.to_rgb()));
                (name, super::styling::color(c))
            });
            let color = widgets::color_combo(
                "Order",
                "No Cell Color",
                &swatches,
                selected,
                other,
                8,
                false,
                ORDER_W - POSITION_W - 6.,
                cx,
                move |this, at, _, cx| {
                    let color = at
                        .checked_sub(1)
                        .and_then(|at| colors_here.get(at).copied());
                    this.edit_sort_level(i, cx, |l| l.color = color);
                },
            );
            let places = ["On Top", "On Bottom"].map(SharedString::new_static);
            let place = widgets::combo(
                "Position",
                &places,
                Some(usize::from(level.descending)),
                &[],
                POSITION_W,
                cx,
                move |this, at, _, cx| this.edit_sort_level(i, cx, |l| l.descending = at == 1),
            );
            div().flex().gap_1p5().child(color).child(place)
        } else {
            let numeric = self.state.sort_column_is_numeric(range, level.col, header);
            let orders = if numeric {
                ["Smallest to Largest", "Largest to Smallest", CUSTOM_LIST]
            } else {
                ["A to Z", "Z to A", CUSTOM_LIST]
            }
            .map(SharedString::new_static);
            div().child(widgets::combo(
                "Order",
                &orders,
                Some(usize::from(level.descending)),
                &[2],
                ORDER_W,
                cx,
                move |this, at, _, cx| this.edit_sort_level(i, cx, |l| l.descending = at == 1),
            ))
        };
        // An id of its own, so that the levels' controls, made alike, are
        // told apart.
        div()
            .id(("sort-level", i))
            .h(px(LEVEL_H))
            .pl_0p5()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(COLUMN_GAP))
            .when(d.selected == i, |row| row.bg(colors::bg1_selected()))
            .child(div().w(px(LEAD_W)).flex_none().child(lead))
            .child(column)
            .child(sort_on)
            .child(order)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    this.edit_sort_dialog(cx, |d| d.selected = i);
                }),
            )
    }

    /// Sort Options, over the Sort dialog: whether case counts, and the
    /// orientation, of which zcel has Excel's first.
    fn render_sort_options(&self, case: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let orientation = dialog::group(
            "Orientation",
            [
                dialog::choice("Sort &top to bottom", true, cx, |_, _, _| {}),
                dialog_field::disabled_choice("Sort &left to right", false),
            ],
        )
        .flex_col()
        .items_start();
        let panel = dialog::panel(
            "Sort Options",
            OPTIONS_W,
            self.bar_height() + 64.,
            window,
            cx,
        )
        .key_context(DIALOG_CONTEXT)
        .track_focus(&self.sort_ui.focus)
        .child(
            dialog::checkbox("&Case sensitive", case, cx, |this, _, cx| {
                this.edit_sort_dialog(cx, |d| d.options = d.options.map(|case| !case));
            })
            .mt_1(),
        )
        .child(div().mt_3().child("Orientation"))
        .child(orientation.mt_1().pl_3())
        .child(dialog::buttons([
            dialog::default_button("OK", cx, Self::apply_sort_options),
            dialog::button("Cancel", cx, |this, _, cx| {
                this.edit_sort_dialog(cx, |d| d.options = None);
            }),
        ]))
        .on_action(cx.listener(|this, _: &Confirm, window, cx| {
            this.apply_sort_options(window, cx);
        }))
        .on_action(cx.listener(|this, _: &Cancel, _, cx| {
            this.edit_sort_dialog(cx, |d| d.options = None);
        }));
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(dialog::modal_backdrop(cx))
            .child(panel)
    }

    fn apply_sort_options(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.edit_sort_dialog(cx, |d| {
            if let Some(case) = d.options.take() {
                d.case_sensitive = case;
            }
        });
    }

    pub(super) fn render_sort_dialog(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let still_open = self
            .sort_ui
            .dialog
            .as_ref()
            .is_some_and(|d| d.sheet == self.state.sheet());
        if !still_open {
            self.sort_ui.dialog = None;
            return None;
        }
        let d = self.sort_ui.dialog.as_ref()?;
        let (range, header) = (d.range, d.header);
        let columns: Vec<(u32, SharedString)> = (range.start.col..=range.end.col)
            .take(256)
            .map(|col| {
                let label = self.state.sort_column_label(range, col, header);
                (col, SharedString::from(label))
            })
            .collect();
        let count = d.levels.len();
        let at = d.selected;

        // The controls are made in the order they are drawn, which is the
        // order Tab takes them in.
        let edit = |f: fn(&mut SortDialogState)| -> super::a11y_shell::Press {
            Rc::new(
                move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                    this.edit_sort_dialog(cx, f);
                },
            )
        };
        let level_button =
            |label: &'static str, on: bool, f: fn(&mut SortDialogState), cx: &mut Context<Self>| {
                if on {
                    dialog::button(label, cx, move |this, _, cx| this.edit_sort_dialog(cx, f))
                } else {
                    dialog::disabled_button(label)
                }
            };
        let add = level_button("&Add Level", count < MAX_KEYS, SortDialogState::add, cx);
        let delete = level_button(
            "&Delete Level",
            count > 0,
            SortDialogState::delete_selected,
            cx,
        );
        let copy = level_button(
            "&Copy Level",
            count > 0 && count < MAX_KEYS,
            SortDialogState::copy_selected,
            cx,
        );
        let up = (count > 0 && at > 0).then(|| edit(|d| d.move_selected(true)));
        let down = (at + 1 < count).then(|| edit(|d| d.move_selected(false)));
        let bar = div()
            .mt_1()
            .flex()
            .items_center()
            .gap_1()
            .child(add)
            .child(delete)
            .child(copy)
            .child(glyph_button("Move Up", Glyph::ChevronUp, cx, up))
            .child(glyph_button("Move Down", Glyph::ChevronDown, cx, down))
            .child(dialog::button("&Options\u{2026}", cx, |this, _, cx| {
                this.edit_sort_dialog(cx, |d| d.options = Some(d.case_sensitive));
            }))
            .child(div().flex_1())
            .child(dialog::checkbox(
                "My data has &headers",
                d.header,
                cx,
                |this, _, cx| this.edit_sort_dialog(cx, |d| d.header ^= true),
            ));
        let heading = div()
            .h(px(controls::LIST_ROW_H + 4.))
            .pl_0p5()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(COLUMN_GAP))
            .border_b_1()
            .border_color(colors::stroke1())
            .child(
                div()
                    .pl_1()
                    .w(px(LEAD_W + COLUMN_GAP + COLUMN_W))
                    .child("Column"),
            )
            .child(div().pl_1().w(px(SORT_ON_W)).child("Sort On"))
            .child(div().pl_1().child("Order"));
        let rows: Vec<Stateful<Div>> = (0..count)
            .map(|i| self.sort_level_row(i, d, &columns, cx))
            .collect();
        let levels = div()
            .id("sort-levels")
            .mt_2()
            .h(px(LEVELS_H))
            .flex()
            .flex_col()
            .bg(colors::bg1())
            .border_1()
            .border_color(colors::stroke_control())
            .radius_medium()
            .overflow_y_scroll()
            .child(heading)
            .children(rows);
        let options = d.options;
        let panel = dialog::panel("Sort", DIALOG_W, self.bar_height() + 24., window, cx)
            .child(bar)
            .child(levels)
            .children(error_line(d.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_sort_dialog),
                dialog::button("Cancel", cx, Self::close_sort_dialog),
            ]));
        // Under Sort Options the dialog waits: the keys are the other's.
        let panel = if options.is_some() {
            panel
        } else {
            panel
                .key_context(DIALOG_CONTEXT)
                .track_focus(&self.sort_ui.focus)
                .on_action(
                    cx.listener(|this, _: &Confirm, window, cx| this.apply_sort_dialog(window, cx)),
                )
                .on_action(
                    cx.listener(|this, _: &Cancel, window, cx| this.close_sort_dialog(window, cx)),
                )
        };
        let over = options.map(|case| dialog::scope(|| self.render_sort_options(case, window, cx)));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::modal_backdrop(cx))
                .child(panel)
                .children(over),
        )
    }
}

/// The space between two columns of a level's row.
const COLUMN_GAP: f32 = 8.;
/// The width of the combo box that says where a colour goes.
const POSITION_W: f32 = 84.;
/// Excel's third order, which opens its Custom Lists; zcel has none.
const CUSTOM_LIST: &str = "Custom List\u{2026}";

#[cfg(test)]
mod tests {
    use gpui::accesskit::Role;
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::{Access, seen};
    use crate::workbook::key_bindings;

    /// A workbook with a small table (a heading row, names and sizes)
    /// and the Sort dialog open on it.
    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let cells = [
            ("A1", "Item"),
            ("B1", "Size"),
            ("A2", "pear"),
            ("B2", "3"),
            ("A3", "Apple"),
            ("B3", "1"),
            ("A4", "apple"),
            ("B4", "2"),
        ];
        for (at, text) in cells {
            book.set_input(sheet, at.parse().unwrap(), text).unwrap();
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(SortDialog);
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn of(role: Role, name: &str) -> Access {
        seen::last_frame()
            .into_iter()
            .find(|a| a.role == role && a.label == name)
            .unwrap_or_else(|| panic!("no {name}"))
    }

    fn current() -> String {
        seen::last_frame()
            .into_iter()
            .find(|a| a.current)
            .map(|a| a.label.to_string())
            .unwrap_or_default()
    }

    fn column(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, col: &str) -> Vec<String> {
        wb.read_with(vcx, |wb, _| {
            (1..=4)
                .map(|row| {
                    let at = format!("{col}{row}").parse().unwrap();
                    wb.state.display(at).unwrap_or_default()
                })
                .collect()
        })
    }

    #[gpui::test]
    fn the_dialog_has_excels_controls_in_excels_order(cx: &mut TestAppContext) {
        let (_wb, vcx) = open(cx);
        // Tab goes round as in Excel: the buttons over the list (the
        // two that move a level wait for a second one), the heading box,
        // the level's three combo boxes, OK and Cancel.
        let mut round = Vec::new();
        for _ in 0..10 {
            vcx.simulate_keystrokes("tab");
            round.push(current());
        }
        assert_eq!(
            round,
            [
                "Add Level",
                "Delete Level",
                "Copy Level",
                "Options\u{2026}",
                "My data has headers",
                "Sort by",
                "Sort On",
                "Order",
                "OK",
                "Cancel"
            ]
        );
        assert!(of(Role::Button, "Move Up").disabled);
        assert!(of(Role::Button, "Move Down").disabled);
        // Excel's access keys.
        for (name, key) in [
            ("Add Level", "Alt+A"),
            ("Delete Level", "Alt+D"),
            ("Copy Level", "Alt+C"),
            ("Options\u{2026}", "Alt+O"),
        ] {
            assert_eq!(of(Role::Button, name).shortcut.as_deref(), Some(key));
        }
        let headers = of(Role::CheckBox, "My data has headers");
        assert_eq!(headers.shortcut.as_deref(), Some("Alt+H"));
        // The combo boxes show the active cell's column, values, A to Z.
        assert_eq!(
            of(Role::ComboBox, "Sort by").value.as_deref(),
            Some("Item (A)")
        );
        assert_eq!(
            of(Role::ComboBox, "Sort On").value.as_deref(),
            Some("Cell Values")
        );
        assert_eq!(of(Role::ComboBox, "Order").value.as_deref(), Some("A to Z"));
    }

    #[gpui::test]
    fn levels_are_added_copied_moved_and_deleted(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let levels = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let d = wb.sort_ui.dialog.as_ref().unwrap();
                let cols: Vec<(u32, bool)> =
                    d.levels.iter().map(|l| (l.col, l.descending)).collect();
                (cols, d.selected)
            })
        };
        // The second level's column is the second one, descending: a
        // number column, whose orders Excel names by size.
        vcx.simulate_keystrokes("alt-a");
        vcx.run_until_parked();
        assert_eq!(
            of(Role::ComboBox, "Then by").value.as_deref(),
            Some("Item (A)")
        );
        wb.update(vcx, |wb, cx| {
            wb.edit_sort_level(1, cx, |l| {
                l.col = 1;
                l.descending = true;
            });
        });
        vcx.run_until_parked();
        let orders: Vec<_> = seen::last_frame()
            .into_iter()
            .filter(|a| a.role == Role::ComboBox && a.label == "Order")
            .map(|a| a.value.unwrap_or_default().to_string())
            .collect();
        assert_eq!(orders, ["A to Z", "Largest to Smallest"]);
        assert_eq!(levels(&wb, vcx), (vec![(0, false), (1, true)], 1));
        // Move Up takes the selected level first; Copy doubles it;
        // Delete takes the copy away again.
        assert!(!of(Role::Button, "Move Up").disabled);
        wb.update(vcx, |wb, cx| {
            wb.edit_sort_dialog(cx, |d| d.move_selected(true))
        });
        assert_eq!(levels(&wb, vcx), (vec![(1, true), (0, false)], 0));
        vcx.simulate_keystrokes("alt-c");
        assert_eq!(levels(&wb, vcx).0.len(), 3);
        vcx.simulate_keystrokes("alt-d");
        assert_eq!(levels(&wb, vcx), (vec![(1, true), (0, false)], 1));
        // OK sorts by size, largest first.
        wb.update_in(vcx, |wb, window, cx| wb.apply_sort_dialog(window, cx));
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.sort_ui.dialog.is_none()));
        assert_eq!(column(&wb, vcx, "A"), ["Item", "pear", "apple", "Apple"]);
    }

    #[gpui::test]
    fn options_holds_the_case_and_shows_what_zcel_lacks_disabled(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.simulate_keystrokes("alt-o");
        vcx.run_until_parked();
        let frame = seen::last_frame();
        assert!(
            frame
                .iter()
                .any(|a| a.role == Role::Dialog && a.label == "Sort Options")
        );
        assert!(of(Role::RadioButton, "Sort left to right").disabled);
        assert_eq!(
            of(Role::RadioButton, "Sort top to bottom")
                .shortcut
                .as_deref(),
            Some("Alt+T")
        );
        // Alt+C ticks the box; Escape leaves Options without it, and the
        // Sort dialog stays.
        vcx.simulate_keystrokes("alt-c escape");
        vcx.run_until_parked();
        let case = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                wb.sort_ui.dialog.as_ref().map(|d| d.case_sensitive)
            })
        };
        assert_eq!(case(&wb, vcx), Some(false));
        // Again, with OK: the sort tells a from A, lower case first.
        vcx.simulate_keystrokes("alt-o");
        vcx.run_until_parked();
        vcx.simulate_keystrokes("alt-c enter");
        vcx.run_until_parked();
        assert_eq!(case(&wb, vcx), Some(true));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(column(&wb, vcx, "A"), ["Item", "apple", "Apple", "pear"]);
    }

    #[gpui::test]
    fn a_column_with_filled_cells_is_sorted_on_its_colour(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        // Nothing is filled yet: Cell Color waits, as the two kinds zcel
        // does not sort on do.
        let key = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let d = wb.sort_ui.dialog.as_ref().unwrap();
                d.levels[0].key(false)
            })
        };
        assert!(key(&wb, vcx).is_some_and(|k| k.color.is_none()));
        vcx.simulate_keystrokes("escape");
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.select("A4".parse().unwrap(), false);
                s.set_fill(Some(Color::rgb(0xFFFF00)));
                s.select("A1".parse().unwrap(), false);
            });
        });
        vcx.dispatch_action(SortDialog);
        vcx.run_until_parked();
        // Sort On steps to Cell Color with Down, and the order becomes a
        // colour and where it goes.
        for _ in 0..7 {
            vcx.simulate_keystrokes("tab");
        }
        assert_eq!(current(), "Sort On");
        vcx.simulate_keystrokes("down");
        vcx.run_until_parked();
        assert_eq!(
            of(Role::ComboBox, "Sort On").value.as_deref(),
            Some("Cell Color")
        );
        assert_eq!(
            of(Role::ComboBox, "Order").value.as_deref(),
            Some("#FFFF00")
        );
        assert_eq!(
            of(Role::ComboBox, "Position").value.as_deref(),
            Some("On Top")
        );
        // Font Color is stepped over: Down stays.
        vcx.simulate_keystrokes("down");
        vcx.run_until_parked();
        assert_eq!(
            of(Role::ComboBox, "Sort On").value.as_deref(),
            Some("Cell Color")
        );
        assert_eq!(
            key(&wb, vcx).and_then(|k| k.color),
            Some(Color::rgb(0xFFFF00))
        );
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(column(&wb, vcx, "A"), ["Item", "apple", "pear", "Apple"]);
    }
}
