//! The Sort dialog, laid out as Excel's: a row of buttons that add,
//! delete, copy and move levels, the list of levels with a combo box each
//! for the column, what to sort on and the order, and Options for the
//! case of letters and for sorting columns from left to right. The
//! order is that of the values, of a custom list, or a colour or a
//! conditional format's icon on top or at the bottom.

use std::rc::Rc;

use gpui::{
    Context, Div, FocusHandle, MenuItem, MouseButton, MouseDownEvent, SharedString, Stateful,
    Window, actions, div, prelude::*, px,
};
use zcel_core::{CellRange, CellRef, Color, IconLook, LookPart, SheetId, SortKey};

use super::controls::Glyph;
use super::dialog_field::{error_line, glyph_button};
use super::sort_warning::Asking;
use super::{Cancel, Confirm, Workbook, colors, controls, dialog, widgets};
use crate::state::{FilterKind, GridState, SortScope};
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

/// What Excel sorts on, in its order.
const SORT_ON: [&str; 4] = [
    "Cell Values",
    "Cell Color",
    "Font Color",
    "Conditional Formatting Icon",
];

/// What a level sorts on, in the order of [`SORT_ON`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum On {
    Values,
    Fill,
    Font,
    Icon,
}

const ON: [On; 4] = [On::Values, On::Fill, On::Font, On::Icon];

/// One level of the sort.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Level {
    /// The column sorted by, or the row when sorting left to right.
    col: u32,
    descending: bool,
    on: On,
    /// The fill or font colour that goes on top or on the bottom; `None`
    /// is Excel's "No Cell Color" or "Automatic", which zcel cannot sort
    /// on, so the level waits.
    color: Option<Color>,
    /// The icon that goes on top or on the bottom; `None` is "No Cell Icon".
    icon: Option<IconLook>,
    /// The custom list whose order the values take, by its place among
    /// the lists.
    list: Option<usize>,
}

impl Level {
    const fn on(col: u32) -> Self {
        Self {
            col,
            descending: false,
            on: On::Values,
            color: None,
            icon: None,
            list: None,
        }
    }

    /// The level as the sort takes it.
    fn key(&self, case_sensitive: bool, lists: &[Vec<String>]) -> SortKey {
        let key = if self.descending {
            SortKey::descending(self.col)
        } else {
            SortKey::ascending(self.col)
        }
        .with_case(case_sensitive);
        match self.on {
            On::Values => match self.list.and_then(|at| lists.get(at)) {
                Some(list) => key.by_list(list),
                None => key,
            },
            On::Fill => match self.color {
                Some(color) => key.by_color(color),
                None => key.by_plain(LookPart::Fill),
            },
            On::Font => match self.color {
                Some(color) => key.by_font_color(color),
                None => key.by_plain(LookPart::Font),
            },
            On::Icon => match self.icon {
                Some(icon) => key.by_icon(icon),
                None => key.by_plain(LookPart::Icon),
            },
        }
    }
}

pub(super) struct SortDialogState {
    sheet: SheetId,
    range: CellRange,
    header: bool,
    /// The heading row of `range` is over the cells selected, which are
    /// sorted without it when they have no headings.
    above: bool,
    case_sensitive: bool,
    /// Sort the columns from left to right, by rows.
    across: bool,
    levels: Vec<Level>,
    /// The level Delete, Copy and the two Move buttons act on.
    selected: usize,
    /// The Sort Options dialog over this one, with its Case sensitive box
    /// and whether it sorts left to right as they stand there.
    options: Option<(bool, bool)>,
    error: Option<String>,
}

impl SortDialogState {
    /// The cells sorted, with their heading row when they have one.
    pub(super) fn cells(&self) -> CellRange {
        let r = self.range;
        if self.above && (self.across || !self.header) {
            CellRange::new(CellRef::new(r.start.row + 1, r.start.col), r.end)
        } else {
            r
        }
    }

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

    /// The first column of the range, or its first row when sorting left
    /// to right: what a new level sorts by.
    fn first_line(&self) -> u32 {
        if self.across {
            self.cells().start.row
        } else {
            self.range.start.col
        }
    }

    fn add(&mut self) {
        if self.levels.len() < MAX_KEYS {
            self.levels.push(Level::on(self.first_line()));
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
        if self.state.refuse_several_areas() {
            self.apply(cx, |_| {});
            return;
        }
        if !self.asks_to_expand(Asking::SortDialog, window, cx) {
            self.show_sort_dialog(false, window, cx);
        }
    }

    /// Shows the dialog for the cells selected, or with `expand` for the
    /// data around them.
    pub(super) fn show_sort_dialog(
        &mut self,
        expand: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scope = match self.state.sort_scope(expand) {
            Ok(scope) => scope,
            Err(why) => {
                self.notice = Some(super::document::Notice::error(why));
                cx.notify();
                return;
            }
        };
        let col = self.state.sort_column(scope.range);
        self.show_sort_dialog_of(scope, col, window, cx);
    }

    /// Shows the dialog for the cells of `scope`, its level by `col`.
    pub(super) fn show_sort_dialog_of(
        &mut self,
        scope: SortScope,
        col: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sort_ui.dialog = Some(SortDialogState {
            sheet: self.state.sheet(),
            range: scope.range,
            header: scope.header,
            above: scope.above,
            case_sensitive: false,
            across: false,
            levels: vec![Level::on(col)],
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
        let lists = self.state.custom_lists();
        let keys: Vec<SortKey> = d
            .levels
            .iter()
            .map(|l| l.key(d.case_sensitive, lists))
            .collect();
        // With no level there is nothing to sort, as in Excel.
        if keys.is_empty() {
            self.close_sort_dialog(window, cx);
            return;
        }
        let (range, header, across) = (d.cells(), d.header, d.across);
        let mut result = Ok(());
        self.apply(cx, |s| {
            result = if across {
                s.sort_left_to_right(range, keys)
            } else {
                s.sort_with_keys(range, header, keys)
            };
        });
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
        let (range, header, across) = (d.cells(), d.header, d.across);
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
        let looks = self.state.sort_looks(range, level.col, header, across);
        // Without a filled cell, a coloured font or an icon among the
        // cells there is none to sort on.
        let unavailable: Vec<usize> = [
            (1, looks.fills.is_empty()),
            (2, looks.fonts.is_empty()),
            (3, looks.icons.is_empty()),
        ]
        .into_iter()
        .filter_map(|(at, none)| none.then_some(at))
        .collect();
        let on = SORT_ON.map(SharedString::new_static);
        let (first_fill, first_font) = (looks.fills.first().copied(), looks.fonts.first().copied());
        let first_icon = looks.icons.first().copied();
        let sort_on = widgets::combo(
            "Sort On",
            &on,
            ON.iter().position(|on| *on == level.on),
            &unavailable,
            SORT_ON_W,
            cx,
            move |this, at, _, cx| {
                this.edit_sort_level(i, cx, |l| {
                    *l = Level {
                        on: ON[at],
                        color: match ON[at] {
                            On::Fill => first_fill,
                            On::Font => first_font,
                            On::Values | On::Icon => None,
                        },
                        icon: first_icon.filter(|_| ON[at] == On::Icon),
                        ..Level::on(l.col)
                    };
                });
            },
        );
        let places = ["On Top", "On Bottom"].map(SharedString::new_static);
        let place = |cx: &mut Context<Self>| {
            widgets::combo(
                "Position",
                &places,
                Some(usize::from(level.descending)),
                &[],
                POSITION_W,
                cx,
                move |this, at, _, cx| this.edit_sort_level(i, cx, |l| l.descending = at == 1),
            )
        };
        let order = match level.on {
            On::Fill | On::Font => {
                let (colors_here, none) = if level.on == On::Fill {
                    (looks.fills, "No Cell Color")
                } else {
                    (looks.fonts, "Automatic")
                };
                let swatch = |c: Color| -> widgets::Swatch {
                    let name = SharedString::from(format!("#{:06X}", c.to_rgb()));
                    (name, super::styling::color(c))
                };
                let swatches: Vec<widgets::Swatch> =
                    colors_here.iter().copied().map(swatch).collect();
                let selected = match level.color {
                    None => Some(0),
                    Some(c) => colors_here
                        .iter()
                        .position(|h| h.to_rgb() == c.to_rgb())
                        .map(|at| at + 1),
                };
                let color = widgets::color_combo(
                    "Order",
                    none,
                    &swatches,
                    selected,
                    level.color.map(swatch),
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
                div().flex().gap_1p5().child(color).child(place(cx))
            }
            On::Icon => {
                let icons = looks.icons;
                let names: Vec<SharedString> = std::iter::once(SharedString::new_static(NO_ICON))
                    .chain(icons.iter().map(|icon| icon_name(*icon)))
                    .collect();
                let selected = match level.icon {
                    None => Some(0),
                    Some(icon) => icons.iter().position(|i| *i == icon).map(|at| at + 1),
                };
                let icon = widgets::combo(
                    "Order",
                    &names,
                    selected,
                    &[],
                    ORDER_W - POSITION_W - 6.,
                    cx,
                    move |this, at, _, cx| {
                        let icon = at.checked_sub(1).and_then(|at| icons.get(at).copied());
                        this.edit_sort_level(i, cx, |l| l.icon = icon);
                    },
                );
                div().flex().gap_1p5().child(icon).child(place(cx))
            }
            On::Values => {
                let kind = self
                    .state
                    .sort_column_kind(range, level.col, header, across);
                let plain = match kind {
                    FilterKind::Number => ["Smallest to Largest", "Largest to Smallest"],
                    FilterKind::Date => ["Oldest to Newest", "Newest to Oldest"],
                    FilterKind::Text => ["A to Z", "Z to A"],
                };
                // Under them each custom list, from its first entry and
                // from its last.
                let lists = self.state.custom_lists().iter().flat_map(|list| {
                    let backwards: Vec<&str> = list.iter().rev().map(String::as_str).collect();
                    [list.join(", "), backwards.join(", ")].map(SharedString::from)
                });
                let orders: Vec<SharedString> = plain
                    .map(SharedString::new_static)
                    .into_iter()
                    .chain(lists)
                    .collect();
                let selected =
                    level.list.map_or(0, |list| 2 + 2 * list) + usize::from(level.descending);
                div().child(widgets::combo(
                    "Order",
                    &orders,
                    Some(selected),
                    &[],
                    ORDER_W,
                    cx,
                    move |this, at, _, cx| {
                        this.edit_sort_level(i, cx, |l| {
                            l.list = at.checked_sub(2).map(|at| at / 2);
                            l.descending = at % 2 == 1;
                        });
                    },
                ))
            }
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

    /// Sort Options, over the Sort dialog: whether case counts, and
    /// whether rows are sorted (top to bottom) or columns (left to right).
    fn render_sort_options(
        &self,
        (case, across): (bool, bool),
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let orient = |to: bool| {
            move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                this.edit_sort_dialog(cx, |d| d.options = d.options.map(|(case, _)| (case, to)));
            }
        };
        let orientation = dialog::group(
            "Orientation",
            [
                dialog::choice("Sort &top to bottom", !across, cx, orient(false)),
                dialog::choice("Sort &left to right", across, cx, orient(true)),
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
                this.edit_sort_dialog(cx, |d| {
                    d.options = d.options.map(|(case, across)| (!case, across));
                });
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
            if let Some((case, across)) = d.options.take() {
                d.case_sensitive = case;
                if across != d.across {
                    // The levels named columns, or rows: they start over.
                    d.across = across;
                    d.levels = vec![Level::on(d.first_line())];
                    d.selected = 0;
                    d.error = None;
                }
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
        let (range, header, across) = (d.cells(), d.header, d.across);
        let lines = if across {
            range.start.row..=range.end.row
        } else {
            range.start.col..=range.end.col
        };
        let columns: Vec<(u32, SharedString)> = lines
            .take(256)
            .map(|line| {
                let label = if across {
                    GridState::sort_row_label(line)
                } else {
                    self.state.sort_column_label(range, line, header)
                };
                (line, SharedString::from(label))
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
                this.edit_sort_dialog(cx, |d| d.options = Some((d.case_sensitive, d.across)));
            }))
            .child(div().flex_1())
            // Columns sorted from left to right have no heading row.
            .child(if across {
                dialog::disabled_checkbox("My data has &headers", false)
            } else {
                dialog::checkbox("My data has &headers", d.header, cx, |this, _, cx| {
                    this.edit_sort_dialog(cx, |d| d.header ^= true);
                })
            });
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
                    .child(if across { "Row" } else { "Column" }),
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
        let over = options.map(|now| dialog::scope(|| self.render_sort_options(now, window, cx)));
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
/// The icon order that sorts nothing, as Excel names it.
const NO_ICON: &str = "No Cell Icon";

/// What the Order box calls an icon: the icon and its place in its set,
/// the lowest values' icon first.
fn icon_name(icon: IconLook) -> SharedString {
    let (glyph, _) = icon.style.glyph(icon.index);
    let (place, count) = (icon.index + 1, icon.style.count());
    SharedString::from(format!("{glyph} Icon {place} of {count}"))
}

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
    fn options_holds_the_case_and_the_orientation(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.simulate_keystrokes("alt-o");
        vcx.run_until_parked();
        let frame = seen::last_frame();
        assert!(
            frame
                .iter()
                .any(|a| a.role == Role::Dialog && a.label == "Sort Options")
        );
        assert!(!of(Role::RadioButton, "Sort left to right").disabled);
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
        // Nothing is filled yet: Cell Color waits.
        let key = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let d = wb.sort_ui.dialog.as_ref().unwrap();
                d.levels[0].key(false, &[])
            })
        };
        assert!(key(&wb, vcx).color.is_none());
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
        // No cell has a font colour or an icon: Down steps over both.
        vcx.simulate_keystrokes("down");
        vcx.run_until_parked();
        assert_eq!(
            of(Role::ComboBox, "Sort On").value.as_deref(),
            Some("Cell Color")
        );
        assert_eq!(key(&wb, vcx).color, Some(Color::rgb(0xFFFF00)));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(column(&wb, vcx, "A"), ["Item", "apple", "pear", "Apple"]);
    }

    /// Tab to the level's Sort On box.
    fn to_sort_on(vcx: &mut VisualTestContext) {
        for _ in 0..7 {
            vcx.simulate_keystrokes("tab");
        }
        assert_eq!(current(), "Sort On");
    }

    #[gpui::test]
    fn the_order_box_offers_the_custom_lists_both_ways(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.simulate_keystrokes("escape");
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                let mut lists = s.custom_lists().to_vec();
                lists.push(vec!["pear".into(), "apple".into()]);
                s.set_custom_lists(lists);
            });
        });
        vcx.dispatch_action(SortDialog);
        vcx.run_until_parked();
        to_sort_on(vcx);
        vcx.simulate_keystrokes("tab");
        assert_eq!(current(), "Order");
        // A to Z, Z to A, then each list and the list backwards: the
        // days first, as Excel's Custom Lists has them.
        vcx.simulate_keystrokes("down down");
        vcx.run_until_parked();
        assert_eq!(
            of(Role::ComboBox, "Order").value.as_deref(),
            Some("Sun, Mon, Tue, Wed, Thu, Fri, Sat")
        );
        // Past the days and the months, short and long, both ways.
        for _ in 0..8 {
            vcx.simulate_keystrokes("down");
        }
        vcx.run_until_parked();
        assert_eq!(
            of(Role::ComboBox, "Order").value.as_deref(),
            Some("pear, apple")
        );
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(column(&wb, vcx, "A"), ["Item", "pear", "Apple", "apple"]);
        assert_eq!(column(&wb, vcx, "B"), ["Size", "3", "1", "2"]);
    }

    #[gpui::test]
    fn a_column_is_sorted_on_its_font_colour_and_its_icons(cx: &mut TestAppContext) {
        use zcel_core::conditional::{IconSet, IconStyle, Rule};
        let (wb, vcx) = open(cx);
        vcx.simulate_keystrokes("escape");
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.select("B4".parse().unwrap(), false);
                s.set_font_color(Some(Color::rgb(0xFF0000)));
            });
        });
        vcx.dispatch_action(SortDialog);
        vcx.run_until_parked();
        to_sort_on(vcx);
        // Size has no fill: Down goes to Font Color, and the order is the
        // colour found and where it goes.
        vcx.simulate_keystrokes("down");
        vcx.run_until_parked();
        assert_eq!(
            of(Role::ComboBox, "Sort On").value.as_deref(),
            Some("Font Color")
        );
        assert_eq!(
            of(Role::ComboBox, "Order").value.as_deref(),
            Some("#FF0000")
        );
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(column(&wb, vcx, "B"), ["Size", "2", "3", "1"]);
        // With 3 Arrows over the sizes, the lowest's icon goes last.
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                let sizes = CellRange::new("B2".parse().unwrap(), "B4".parse().unwrap());
                let set = Rule::IconSet(IconSet::new(IconStyle::Arrows3));
                let rule = zcel_core::ConditionalRule::new(vec![sizes], set, Default::default());
                s.book.add_conditional_rule(s.sheet(), rule).unwrap();
            });
        });
        vcx.dispatch_action(SortDialog);
        vcx.run_until_parked();
        to_sort_on(vcx);
        vcx.simulate_keystrokes("down down");
        vcx.run_until_parked();
        assert_eq!(
            of(Role::ComboBox, "Sort On").value.as_deref(),
            Some("Conditional Formatting Icon")
        );
        let lowest = of(Role::ComboBox, "Order").value.unwrap_or_default();
        assert!(lowest.ends_with("Icon 1 of 3"), "{lowest}");
        vcx.simulate_keystrokes("tab tab down");
        vcx.run_until_parked();
        assert_eq!(
            of(Role::ComboBox, "Position").value.as_deref(),
            Some("On Bottom")
        );
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(column(&wb, vcx, "B"), ["Size", "2", "3", "1"]);
    }

    #[gpui::test]
    fn dates_go_from_oldest_to_newest(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.simulate_keystrokes("escape");
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                for (at, day) in [
                    ("B2", "2026-03-01"),
                    ("B3", "2025-01-01"),
                    ("B4", "2026-01-01"),
                ] {
                    s.set_cell(at.parse().unwrap(), day).unwrap();
                }
                s.select("B2".parse().unwrap(), false);
            });
        });
        vcx.dispatch_action(SortDialog);
        vcx.run_until_parked();
        assert_eq!(
            of(Role::ComboBox, "Order").value.as_deref(),
            Some("Oldest to Newest")
        );
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(column(&wb, vcx, "A"), ["Item", "Apple", "apple", "pear"]);
    }

    #[gpui::test]
    fn options_sorts_the_columns_from_left_to_right(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.simulate_keystrokes("alt-o");
        vcx.run_until_parked();
        vcx.simulate_keystrokes("alt-l enter");
        vcx.run_until_parked();
        // The levels name rows now, and there is no heading row to tick.
        assert_eq!(
            of(Role::ComboBox, "Sort by").value.as_deref(),
            Some("Row 1")
        );
        assert!(of(Role::CheckBox, "My data has headers").disabled);
        // By row 3 (Apple, 1) the sizes' column comes first...
        wb.update(vcx, |wb, cx| {
            wb.edit_sort_level(0, cx, |l| {
                l.col = 2;
                l.descending = false;
            });
        });
        vcx.run_until_parked();
        assert_eq!(
            of(Role::ComboBox, "Sort by").value.as_deref(),
            Some("Row 3")
        );
        assert_eq!(of(Role::ComboBox, "Order").value.as_deref(), Some("A to Z"));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        // ...numbers before text, as Excel orders them.
        assert_eq!(column(&wb, vcx, "A"), ["Size", "3", "1", "2"]);
        assert_eq!(column(&wb, vcx, "B"), ["Item", "pear", "Apple", "apple"]);
        // One undo puts the columns back.
        wb.update(vcx, |wb, cx| wb.apply(cx, GridState::undo));
        assert_eq!(column(&wb, vcx, "A"), ["Item", "pear", "Apple", "apple"]);
    }
}
