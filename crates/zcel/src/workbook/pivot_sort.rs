//! The buttons on a PivotTable's headings and what they open: Excel's
//! menu to sort and filter a field (the field, where a heading is for
//! several, the sorts, the label and value filters, a search box and the
//! field's items to tick), and its dialogs More Sort Options, Label
//! Filter, Date Filter, Value Filter and Top 10 Filter.

use std::rc::Rc;

use gpui::accesskit::{HasPopup, Role};
use gpui::{
    Action, Context, Div, ElementId, Menu, MenuItem, MouseButton, MouseDownEvent, SharedString,
    Stateful, Window, div, prelude::*, px,
};
use zcel_core::{
    CellRef, CellValue, DynamicKind, FieldKind, GroupBy, PivotCompare, PivotLabelTest, PivotSort,
    PivotSortBy, PivotTable, PivotTopOf, PivotValueTest, TextBuffer,
};

use super::a11y_shell::{Access, Press, on_expand};
use super::dialog_field::{column, heading, row};
use super::dialog_keys::Kind;
use super::document::Notice;
use super::pivot_charts::Under;
use super::pivot_dialogs::{FieldDialogs, PivotPanel};
use super::pivot_filter::item_shown;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, controls, dialog, flyout, sheet_look, widgets};
use crate::state::{BoxStyle, GridState};

const MENU_W: f32 = 267.;
const SUB_W: f32 = 230.;
const LIST_H: f32 = 160.;
/// The menu's rows above its list, and the buttons under it.
const REST_H: f32 = 330.;
/// The most items the list shows at once; the search finds the others.
const MOST_ITEMS: usize = 500;
const FILTER_W: f32 = 430.;
const COMPARE_W: f32 = 190.;
const SORT_W: f32 = 340.;

/// What of a field's sorting and filtering is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Menu,
    /// Label Filter, or Date Filter of a field of dates.
    Labels,
    Values,
    Top,
    Sort,
}

/// The two lists of filters the menu opens beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sub {
    Labels,
    Values,
}

/// What an item of those lists does.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Pick {
    Clear,
    Compare(PivotCompare),
    Period(DynamicKind),
    Top,
}

/// How More Sort Options has a field sorted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Order {
    Manual,
    Ascending,
    Descending,
}

/// The menu of a heading, or the dialog opened from it.
pub(super) struct HeadingDialog {
    pub(super) index: usize,
    pub(super) name: String,
    /// The button that opened it.
    under: Under,
    /// The fields the heading is for, and the one chosen.
    fields: Vec<usize>,
    field: usize,
    kind: FieldKind,
    pub(super) search: TextBuffer,
    /// Each item, as the table knows it and as it is shown, and whether
    /// it is ticked.
    items: Vec<(String, SharedString, bool)>,
    page: Page,
    sub: Option<Sub>,
    /// What is typed in the dialog: its bounds, or the cell whose line
    /// the field is sorted by.
    pub(super) texts: [TextBuffer; 2],
    pub(super) current: usize,
    compare: PivotCompare,
    data: usize,
    top: bool,
    of: PivotTopOf,
    order: Order,
    /// Sorted by its labels (`None`) or by a value field.
    by: Option<usize>,
    /// By the values of one line rather than the grand totals.
    by_line: bool,
    error: Option<String>,
}

impl HeadingDialog {
    /// The text being typed into.
    pub(super) fn buffer(&mut self) -> &mut TextBuffer {
        if self.page == Page::Menu {
            &mut self.search
        } else {
            &mut self.texts[self.current]
        }
    }

    pub(super) fn buffer_ref(&self) -> &TextBuffer {
        if self.page == Page::Menu {
            &self.search
        } else {
            &self.texts[self.current]
        }
    }

    /// The places of the items the search leaves.
    fn found(&self) -> Vec<usize> {
        let search = self.search.text().trim().to_lowercase();
        (0..self.items.len())
            .filter(|i| self.items[*i].1.to_lowercase().contains(&search))
            .collect()
    }

    /// The items OK would hide: those not ticked, and while searching
    /// those not found, as in Excel. `None` when that is all of them.
    fn hidden(&self) -> Option<Vec<String>> {
        let found = self.found();
        let hidden: Vec<String> = (0..self.items.len())
            .filter(|i| !self.items[*i].2 || !found.contains(i))
            .map(|i| self.items[i].0.clone())
            .collect();
        (hidden.len() < self.items.len()).then_some(hidden)
    }

    /// Turns to field `field` of `pivot`, whose values are of `kind`.
    fn turn_to(&mut self, pivot: &PivotTable, field: usize, kind: FieldKind) {
        let f = &pivot.fields[field];
        self.field = field;
        self.kind = kind;
        self.search = TextBuffer::default();
        self.sub = None;
        self.items = f
            .items
            .iter()
            .map(|item| {
                let on = !f.hidden.contains(item);
                (item.clone(), item_shown(pivot, field, kind, item), on)
            })
            .collect();
    }

    /// The bounds typed, as numbers (dates, where `dates`).
    fn numbers(&self, dates: bool) -> Result<(f64, f64), String> {
        let read = |text: &TextBuffer| match CellValue::parse_input(text.text().trim()) {
            Some(CellValue::Number(n)) => Ok(n),
            _ if dates => Err("The value you entered is not a valid date.".to_owned()),
            _ => Err("The value you entered is not a valid number.".to_owned()),
        };
        let low = read(&self.texts[0])?;
        let high = if self.compare.takes_two() {
            read(&self.texts[1])?
        } else {
            0.
        };
        Ok((low, high))
    }
}

/// What the cell menu's Sort and Filter do in a PivotTable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldCommand {
    Sort {
        descending: bool,
    },
    MoreSort,
    Clear,
    /// Keep Only Selected Items.
    Keep,
    /// Hide Selected Items.
    Hide,
    Top,
    Labels,
    Values,
}

/// Does `command` to the field at the active cell.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct PivotFieldCommand {
    pub command: FieldCommand,
}

/// The cell menu's Sort and Filter for a cell of a pivot table: on a value
/// Sort alone, for the values, on a label both.
pub(super) fn context_items(state: &GridState) -> Vec<MenuItem> {
    use FieldCommand::{Clear, Hide, Keep, Labels, MoreSort, Sort, Top, Values};
    let item = |name: String, command: FieldCommand, disabled: bool| MenuItem::Action {
        checked: false,
        disabled,
        name: name.into(),
        action: Box::new(PivotFieldCommand { command }),
        os_action: None,
    };
    let menu = |name: &'static str, items: Vec<MenuItem>| {
        MenuItem::submenu(Menu {
            disabled: false,
            name: name.into(),
            items,
        })
    };
    let sorts = |up: &str, down: &str| {
        vec![
            item(up.to_owned(), Sort { descending: false }, false),
            item(down.to_owned(), Sort { descending: true }, false),
        ]
    };
    if state.at_pivot_value() {
        let items = sorts("Sort Smallest to Largest", "Sort Largest to Smallest");
        return vec![menu("Sort", items)];
    }
    let picked = state.selected_pivot_labels().map(|(_, items)| items);
    let Some((index, field)) = state.active_pivot_field() else {
        return Vec::new();
    };
    if !picked.is_some_and(|items| items.iter().any(|(f, _)| *f == field)) {
        return Vec::new();
    }
    let pivot = &state.book.pivot_tables()[index];
    let dates = state.book.pivot_field_kind(index, field) == FieldKind::Dates;
    let mut sort = if dates {
        sorts("Sort Oldest to Newest", "Sort Newest to Oldest")
    } else {
        sorts("Sort A to Z", "Sort Z to A")
    };
    sort.push(MenuItem::separator());
    sort.push(item(
        "More Sort Options\u{2026}".to_owned(),
        MoreSort,
        false,
    ));
    let clear = format!(
        "Clear Filter From \u{201c}{}\u{201d}",
        pivot.fields[field].shown_name()
    );
    let named = if dates {
        "Date Filters\u{2026}"
    } else {
        "Label Filters\u{2026}"
    };
    let (labels, values) = (labels_filter(pivot, field), !pivot.data.is_empty());
    let filter = vec![
        item(clear, Clear, !pivot.filters_out(field)),
        MenuItem::separator(),
        item("Keep Only Selected Items".to_owned(), Keep, false),
        item("Hide Selected Items".to_owned(), Hide, false),
        MenuItem::separator(),
        item("Top 10\u{2026}".to_owned(), Top, !values),
        item(named.to_owned(), Labels, !labels),
        item("Value Filters\u{2026}".to_owned(), Values, !values),
    ];
    vec![menu("Sort", sort), menu("Filter", filter)]
}

/// Whether the labels of `field` can be filtered: groups of dates cannot
/// by their names, in Excel or here.
fn labels_filter(pivot: &PivotTable, field: usize) -> bool {
    let group = pivot.fields.get(field).and_then(|f| f.group.as_ref());
    !group.is_some_and(|g| matches!(g.by, GroupBy::Dates { .. }))
}

/// How a comparison is called in the menu, and in a dialog about dates or
/// about anything else.
fn compare_name(compare: PivotCompare, dates: bool) -> &'static str {
    match compare {
        PivotCompare::Equal => "equals",
        PivotCompare::NotEqual => "does not equal",
        PivotCompare::BeginsWith => "begins with",
        PivotCompare::NotBeginsWith => "does not begin with",
        PivotCompare::EndsWith => "ends with",
        PivotCompare::NotEndsWith => "does not end with",
        PivotCompare::Contains => "contains",
        PivotCompare::NotContains => "does not contain",
        PivotCompare::Greater if dates => "is after",
        PivotCompare::GreaterOrEqual if dates => "is after or equal to",
        PivotCompare::Less if dates => "is before",
        PivotCompare::LessOrEqual if dates => "is before or equal to",
        PivotCompare::Greater => "is greater than",
        PivotCompare::GreaterOrEqual => "is greater than or equal to",
        PivotCompare::Less => "is less than",
        PivotCompare::LessOrEqual => "is less than or equal to",
        PivotCompare::Between => "is between",
        PivotCompare::NotBetween => "is not between",
    }
}

/// The comparisons a dialog offers: parts of a text for labels alone.
fn compares(text: bool) -> Vec<PivotCompare> {
    PivotCompare::ALL
        .into_iter()
        .filter(|c| text || !c.is_text())
        .collect()
}

/// What Label Filters (Date Filters for `dates`) and Value Filters list,
/// with a line before those marked.
fn picks(sub: Sub, dates: bool) -> Vec<(bool, String, Pick)> {
    let mut out = vec![(false, "Clear Filter".to_owned(), Pick::Clear)];
    let named = |compare: PivotCompare| {
        let name = compare_name(compare, false).trim_start_matches("is ");
        let words: Vec<String> = name
            .split(' ')
            .map(|w| {
                let mut c = w.chars();
                let first = c.next().map(|c| c.to_ascii_uppercase());
                first.into_iter().chain(c).collect()
            })
            .collect();
        format!("{}\u{2026}", words.join(" "))
    };
    let mut push = |line: bool, name: &str, pick: Pick| out.push((line, name.to_owned(), pick));
    if sub == Sub::Labels && dates {
        push(true, "Equals\u{2026}", Pick::Compare(PivotCompare::Equal));
        push(false, "Before\u{2026}", Pick::Compare(PivotCompare::Less));
        push(false, "After\u{2026}", Pick::Compare(PivotCompare::Greater));
        push(
            false,
            "Between\u{2026}",
            Pick::Compare(PivotCompare::Between),
        );
        use DynamicKind::*;
        for (line, name, kind) in [
            (true, "Tomorrow", Tomorrow),
            (false, "Today", Today),
            (false, "Yesterday", Yesterday),
            (true, "Next Week", NextWeek),
            (false, "This Week", ThisWeek),
            (false, "Last Week", LastWeek),
            (true, "Next Month", NextMonth),
            (false, "This Month", ThisMonth),
            (false, "Last Month", LastMonth),
            (true, "Next Quarter", NextQuarter),
            (false, "This Quarter", ThisQuarter),
            (false, "Last Quarter", LastQuarter),
            (true, "Next Year", NextYear),
            (false, "This Year", ThisYear),
            (false, "Last Year", LastYear),
            (true, "Year to Date", YearToDate),
            (true, "Quarter 1", Quarter(1)),
            (false, "Quarter 2", Quarter(2)),
            (false, "Quarter 3", Quarter(3)),
            (false, "Quarter 4", Quarter(4)),
            (true, "January", Month(1)),
            (false, "February", Month(2)),
            (false, "March", Month(3)),
            (false, "April", Month(4)),
            (false, "May", Month(5)),
            (false, "June", Month(6)),
            (false, "July", Month(7)),
            (false, "August", Month(8)),
            (false, "September", Month(9)),
            (false, "October", Month(10)),
            (false, "November", Month(11)),
            (false, "December", Month(12)),
        ] {
            push(line, name, Pick::Period(kind));
        }
        push(
            true,
            "Custom Filter\u{2026}",
            Pick::Compare(PivotCompare::Equal),
        );
        return out;
    }
    for compare in compares(sub == Sub::Labels) {
        let line = matches!(
            compare,
            PivotCompare::Equal
                | PivotCompare::BeginsWith
                | PivotCompare::Contains
                | PivotCompare::Greater
                | PivotCompare::Between
        );
        push(line, &named(compare), Pick::Compare(compare));
    }
    if sub == Sub::Values {
        push(true, "Top 10\u{2026}", Pick::Top);
    }
    out
}

fn all_selected(text: impl Into<String>) -> TextBuffer {
    let mut text = TextBuffer::new(text.into());
    text.select_all();
    text
}

/// What a menu row shows besides its name.
#[derive(Default, Clone, Copy)]
struct RowLook {
    icon: Option<&'static str>,
    /// It opens a list beside it, open or not.
    sub: Option<bool>,
    checked: bool,
    disabled: bool,
}

/// A row of the menu or of a list beside it, `id` its own; Tab stops on
/// it, and Enter, Space, a click and a screen reader's press run it.
fn menu_row(
    id: impl Into<ElementId>,
    name: &str,
    look: RowLook,
    cx: &mut Context<Workbook>,
    press: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let id = id.into();
    let press: Press = Rc::new(press);
    let mut access = Access::new(Role::MenuItem, name.to_owned()).disabled(look.disabled);
    if let Some(open) = look.sub {
        access = access.popup(HasPopup::Menu).expanded(open);
    }
    let shown = |lit: bool| flyout::Item {
        icon: look.icon,
        label: controls::underlined(name, None),
        shortcut: None,
        submenu: look.sub.is_some(),
        checked: look.checked,
        enabled: !look.disabled,
        lit: lit || look.sub == Some(true),
        ring: lit,
    };
    if look.disabled {
        return flyout::item(access.apply(div().id(id)), shown(false));
    }
    let (focused, stop) = dialog::stop(&id, Kind::Button, false, press.clone());
    let el = access.current(focused).apply(div().id(id));
    let el = dialog::pressed(el, &stop, cx, press)
        .cursor_pointer()
        .hover(|d| d.bg(super::colors::bg1_hover()));
    flyout::item(el, shown(focused))
}

impl Workbook {
    /// The buttons on the headings of the pivot tables in `row`.
    pub(super) fn pivot_heading_buttons(
        &self,
        row: u32,
        cols: &[u32],
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let sheet = self.state.sheet();
        let row_h = self.state.row_height(row);
        let mut buttons = Vec::new();
        for (index, pivot) in self.state.book.pivot_tables().iter().enumerate() {
            if pivot.sheet != sheet || !(pivot.range.start.row..=pivot.range.end.row).contains(&row)
            {
                continue;
            }
            for (cell, fields) in pivot.heading_fields() {
                if cell.row != row || !cols.contains(&cell.col) {
                    continue;
                }
                let filtered = fields.iter().any(|f| pivot.fields[*f].is_filtered());
                let (left, top, side) = self.dropdown_at(cell.col, row_h, false);
                let look = if filtered {
                    sheet_look::Dropdown::Filtered
                } else {
                    sheet_look::Dropdown::Arrow
                };
                let of = match fields[..] {
                    [one] => pivot.fields[one].shown_name(),
                    _ if pivot.rows.contains(&fields[0]) => "Row Labels",
                    _ => "Column Labels",
                };
                let id = u64::from(cell.row) << 32 | u64::from(cell.col);
                let button = Access::new(Role::Button, format!("Sort and filter {of}"))
                    .description(if filtered { "Filtered" } else { "" })
                    .popup(HasPopup::Dialog)
                    .expanded(false)
                    .apply(div().id(("pivot-heading", id)))
                    .cursor_pointer()
                    .child(sheet_look::dropdown_button(side, look));
                let open: Press = Rc::new(move |this, window, cx| {
                    this.open_heading_menu(index, cell, window, cx);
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

    pub(super) fn on_pivot_sort_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, action: &PivotFieldCommand, window, cx| {
            this.run_field_command(action.command, window, cx);
        }))
    }

    /// Runs a command of the cell menu's Sort and Filter.
    fn run_field_command(
        &mut self,
        command: FieldCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = match command {
            FieldCommand::Sort { descending } => {
                self.refusable(cx, |s| s.sort_pivot_by_active(descending).unwrap_or(Ok(())));
                return;
            }
            FieldCommand::Clear => {
                self.refusable(cx, |s| match s.active_pivot_field() {
                    Some((index, field)) => s.clear_pivot_filter(index, field),
                    None => Ok(()),
                });
                return;
            }
            FieldCommand::Keep | FieldCommand::Hide => {
                let keep = command == FieldCommand::Keep;
                self.refusable(cx, |s| s.hide_selected_pivot_items(keep));
                return;
            }
            FieldCommand::MoreSort => Page::Sort,
            FieldCommand::Top => Page::Top,
            FieldCommand::Labels => Page::Labels,
            FieldCommand::Values => Page::Values,
        };
        let Some((index, field)) = self.state.active_pivot_field() else {
            return;
        };
        let under = Under::Cell(self.state.active());
        self.open_field_menu(index, vec![field], under, window, cx);
        let compare = matches!(page, Page::Labels | Page::Values).then_some(PivotCompare::Equal);
        self.open_heading_page(page, compare, window, cx);
    }

    /// Alt+Down on a heading with a button: opens its menu.
    pub(super) fn open_heading_menu_at_active(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let active = self.state.active();
        let Some(index) = self.state.active_pivot() else {
            return false;
        };
        let on = self.state.book.pivot_tables()[index]
            .heading_fields()
            .iter()
            .any(|(cell, _)| *cell == active);
        if on {
            self.open_heading_menu(index, active, window, cx);
        }
        on
    }

    fn open_heading_menu(
        &mut self,
        index: usize,
        cell: CellRef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pivot) = self.state.book.pivot_tables().get(index) else {
            return;
        };
        let headings = pivot.heading_fields();
        if let Some((_, fields)) = headings.into_iter().find(|(at, _)| *at == cell) {
            self.open_field_menu(index, fields, Under::Cell(cell), window, cx);
        }
    }

    /// The menu to sort and filter `fields` of pivot table `index`, of
    /// which it opens on the first.
    pub(super) fn open_field_menu(
        &mut self,
        index: usize,
        fields: Vec<usize>,
        under: Under,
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
        let Some(pivot) = self.state.book.pivot_tables().get(index) else {
            return;
        };
        let Some(&field) = fields.first() else {
            return;
        };
        let mut d = HeadingDialog {
            index,
            name: pivot.name.clone(),
            under,
            fields,
            field,
            kind: FieldKind::Items,
            search: TextBuffer::default(),
            items: Vec::new(),
            page: Page::Menu,
            sub: None,
            texts: Default::default(),
            current: 0,
            compare: PivotCompare::Equal,
            data: 0,
            top: true,
            of: PivotTopOf::Items,
            order: Order::Manual,
            by: None,
            by_line: false,
            error: None,
        };
        d.turn_to(pivot, field, self.state.book.pivot_field_kind(index, field));
        self.pivots.fields = FieldDialogs {
            heading: Some(d),
            ..FieldDialogs::default()
        };
        if let Under::Cell(cell) = under {
            self.state.select(cell, false);
        }
        window.focus(&self.pivots.focus, cx);
        cx.notify();
    }

    fn edit_heading(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut HeadingDialog)) {
        if let Some(d) = &mut self.pivots.fields.heading {
            f(d);
            d.error = None;
            cx.notify();
        }
    }

    /// Runs `f` on the open menu's table and field and closes it, keeping
    /// it open with the reason where that is refused.
    fn finish_heading(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut GridState, usize, usize) -> Result<(), String>,
    ) {
        let Some(d) = self.pivots.fields.heading.as_ref() else {
            return;
        };
        let (index, field, menu) = (d.index, d.field, d.page == Page::Menu);
        let mut result = Ok(());
        self.apply(cx, |s| result = f(s, index, field));
        match result {
            Ok(()) => self.close_field_dialogs(window, cx),
            Err(e) if menu => {
                self.close_field_dialogs(window, cx);
                self.field_notice(&e, cx);
            }
            Err(e) => self.heading_error(e, cx),
        }
    }

    fn heading_error(&mut self, error: String, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.pivots.fields.heading {
            d.error = Some(error);
        }
        cx.notify();
    }

    /// The menu's OK: hides the items not ticked, if that changes any.
    fn apply_heading_items(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.pivots.fields.heading.as_ref() else {
            return;
        };
        let Some(hidden) = d.hidden() else {
            return;
        };
        let pivot = self.state.book.pivot_tables().get(d.index);
        let same = pivot.and_then(|p| p.fields.get(d.field)).is_some_and(|f| {
            let now = f.items.iter().filter(|i| f.hidden.contains(i));
            now.eq(&hidden)
        });
        if same {
            self.close_field_dialogs(window, cx);
        } else {
            self.finish_heading(window, cx, |s, index, field| {
                s.hide_pivot_items(index, field, hidden)
            });
        }
    }

    /// Runs an item of Label Filters or Value Filters.
    fn pick_heading_filter(
        &mut self,
        sub: Sub,
        pick: Pick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (sub, pick) {
            (Sub::Labels, Pick::Clear) => self.finish_heading(window, cx, |s, index, field| {
                s.filter_pivot_labels(index, field, None)
            }),
            (Sub::Values, Pick::Clear) => self.finish_heading(window, cx, |s, index, field| {
                s.filter_pivot_values(index, field, None)
            }),
            (_, Pick::Period(kind)) => self.finish_heading(window, cx, |s, index, field| {
                s.filter_pivot_labels(index, field, Some(PivotLabelTest::Period(kind)))
            }),
            (_, Pick::Top) => self.open_heading_page(Page::Top, None, window, cx),
            (Sub::Labels, Pick::Compare(c)) => {
                self.open_heading_page(Page::Labels, Some(c), window, cx);
            }
            (Sub::Values, Pick::Compare(c)) => {
                self.open_heading_page(Page::Values, Some(c), window, cx);
            }
        }
    }

    /// Goes from the menu to one of its dialogs, which starts from what
    /// the field has.
    fn open_heading_page(
        &mut self,
        page: Page,
        compare: Option<PivotCompare>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = &mut self.pivots.fields.heading else {
            return;
        };
        let Some(pivot) = self.state.book.pivot_tables().get(d.index) else {
            return;
        };
        let f = &pivot.fields[d.field];
        d.page = page;
        d.sub = None;
        d.current = 0;
        d.texts = Default::default();
        let dates = d.kind == FieldKind::Dates;
        let shown = |n: f64| match zcel_core::format::serial_to_datetime(n) {
            Some(day) if dates => format!("{}/{}/{}", day.month, day.day, day.year),
            _ => zcel_core::format_general(n),
        };
        let mut typed = None;
        match page {
            Page::Labels => match f.label_filter.as_ref().map(|f| &f.test) {
                Some(PivotLabelTest::Text {
                    compare,
                    value,
                    high,
                }) => typed = Some((*compare, value.clone(), high.clone())),
                Some(PivotLabelTest::Date {
                    compare,
                    value,
                    high,
                }) => typed = Some((*compare, shown(*value), shown(*high))),
                _ => {}
            },
            Page::Values | Page::Top => {
                d.data = f.value_filter.as_ref().map_or(0, |f| f.data);
                match f.value_filter.as_ref().map(|f| f.test) {
                    Some(PivotValueTest::Compare {
                        compare,
                        value,
                        high,
                    }) if page == Page::Values => {
                        let shown = zcel_core::format_general;
                        typed = Some((compare, shown(value), shown(high)));
                    }
                    Some(PivotValueTest::Top { top, of, count }) if page == Page::Top => {
                        (d.top, d.of) = (top, of);
                        d.texts[0] = all_selected(zcel_core::format_general(count));
                    }
                    _ => {}
                }
                if page == Page::Top && d.texts[0].text().is_empty() {
                    d.texts[0] = all_selected("10");
                }
            }
            Page::Sort => {
                d.order = match &f.sort {
                    None => Order::Manual,
                    Some(s) if s.descending => Order::Descending,
                    Some(_) => Order::Ascending,
                };
                let by = f.sort.as_ref().and_then(|s| s.by.as_ref());
                d.by = by.map(|by| by.data);
                d.by_line = by.is_some_and(|by| !by.line.is_empty());
                // The first value on the line it is sorted by.
                let body = CellRef::new(
                    pivot.range.start.row + pivot.header_rows,
                    pivot.range.start.col + pivot.label_cols,
                );
                let at = by.filter(|by| !by.line.is_empty()).and_then(|by| {
                    let cells = (0..=pivot.range.end.row - body.row)
                        .flat_map(|r| (0..=pivot.range.end.col - body.col).map(move |c| (r, c)));
                    cells
                        .map(|(r, c)| CellRef::new(body.row + r, body.col + c))
                        .find(|at| pivot.line_through(d.field, *at).as_ref() == Some(&by.line))
                });
                d.texts[0] = all_selected(at.unwrap_or(body).to_string());
            }
            Page::Menu => {}
        }
        if let Some(compare) = compare {
            // The comparison chosen, with the bounds of the one there.
            d.compare = compare;
            if let Some((was, low, high)) = typed
                && was == compare
            {
                d.texts = [all_selected(low), all_selected(high)];
            }
        }
        window.focus(&self.pivots.focus, cx);
        cx.notify();
    }

    fn apply_heading_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.pivots.fields.heading.as_ref() else {
            return;
        };
        let compare = d.compare;
        match d.page {
            Page::Menu => self.apply_heading_items(window, cx),
            Page::Labels if d.kind == FieldKind::Dates => match d.numbers(true) {
                Ok((value, high)) => {
                    let test = PivotLabelTest::Date {
                        compare,
                        value,
                        high,
                    };
                    self.finish_heading(window, cx, |s, index, field| {
                        s.filter_pivot_labels(index, field, Some(test))
                    });
                }
                Err(e) => self.heading_error(e, cx),
            },
            Page::Labels => {
                let [value, high] = [0, 1].map(|i| d.texts[i].text().to_owned());
                let test = PivotLabelTest::Text {
                    compare,
                    value,
                    high: if compare.takes_two() {
                        high
                    } else {
                        String::new()
                    },
                };
                self.finish_heading(window, cx, |s, index, field| {
                    s.filter_pivot_labels(index, field, Some(test))
                });
            }
            Page::Values => {
                let data = d.data;
                match d.numbers(false) {
                    Ok((value, high)) => {
                        let test = PivotValueTest::Compare {
                            compare,
                            value,
                            high,
                        };
                        self.finish_heading(window, cx, |s, index, field| {
                            s.filter_pivot_values(index, field, Some((data, test)))
                        });
                    }
                    Err(e) => self.heading_error(e, cx),
                }
            }
            Page::Top => {
                let (data, top, of) = (d.data, d.top, d.of);
                let count = d.texts[0].text().trim().parse::<f64>().ok();
                let allowed = count.filter(|n| match of {
                    PivotTopOf::Items => n.fract() == 0. && (1. ..=2_147_483_647.).contains(n),
                    PivotTopOf::Percent => *n > 0. && *n <= 100.,
                    PivotTopOf::Sum => n.is_finite(),
                });
                match allowed {
                    Some(count) => {
                        let test = PivotValueTest::Top { top, of, count };
                        self.finish_heading(window, cx, |s, index, field| {
                            s.filter_pivot_values(index, field, Some((data, test)))
                        });
                    }
                    None => self.heading_error(
                        match of {
                            PivotTopOf::Items => "Type a whole number of 1 or more.",
                            PivotTopOf::Percent => "Type a number over 0 and up to 100.",
                            PivotTopOf::Sum => "Type a number.",
                        }
                        .to_owned(),
                        cx,
                    ),
                }
            }
            Page::Sort => {
                let sort = match self.heading_sort(d) {
                    Ok(sort) => sort,
                    Err(e) => return self.heading_error(e, cx),
                };
                self.finish_heading(window, cx, |s, index, field| {
                    s.sort_pivot_field(index, field, sort)
                });
            }
        }
    }

    /// The sort More Sort Options has chosen.
    fn heading_sort(&self, d: &HeadingDialog) -> Result<Option<PivotSort>, String> {
        let descending = match d.order {
            Order::Manual => return Ok(None),
            Order::Ascending => false,
            Order::Descending => true,
        };
        let by = match d.by {
            None => None,
            Some(data) => {
                let line = if d.by_line {
                    let pivot = self.state.book.pivot_tables().get(d.index);
                    let cell = self.state.range_here(d.texts[0].text());
                    cell.and_then(|cell| pivot?.line_through(d.field, cell.start))
                        .ok_or("Type the cell of a value in the PivotTable.")?
                } else {
                    Vec::new()
                };
                Some(PivotSortBy { data, line })
            }
        };
        Ok(Some(PivotSort { descending, by }))
    }

    /// The open menu, or the dialog opened from it.
    pub(super) fn heading_panel(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let d = self.pivots.fields.heading.as_ref()?;
        let pivot = self.state.book.pivot_tables().get(d.index)?;
        let field = pivot.fields.get(d.field)?.shown_name().to_owned();
        let (title, width, body) = match d.page {
            Page::Menu => return Some(self.heading_menu(d, pivot, window, cx)),
            Page::Labels => {
                let kind = if d.kind == FieldKind::Dates {
                    "Date"
                } else {
                    "Label"
                };
                let title = format!("{kind} Filter ({field})");
                (title, FILTER_W, self.compare_page(d, pivot, window, cx))
            }
            Page::Values => {
                let title = format!("Value Filter ({field})");
                (title, FILTER_W, self.compare_page(d, pivot, window, cx))
            }
            Page::Top => {
                let title = format!("Top 10 Filter ({field})");
                (title, FILTER_W, self.top_page(d, pivot, window, cx))
            }
            Page::Sort => {
                let title = format!("Sort ({field})");
                (title, SORT_W, self.sort_page(d, pivot, window, cx))
            }
        };
        let frame = PivotPanel {
            title: title.into(),
            width,
            error: d.error.clone(),
            ok: Self::apply_heading_page,
        };
        let buttons = dialog::buttons([
            dialog::default_button("OK", cx, Self::apply_heading_page),
            dialog::button("Cancel", cx, Self::close_field_dialogs),
        ]);
        Some(self.pivot_panel(frame, body, buttons, window, cx))
    }

    /// The menu: a panel under its heading, with the list its filters
    /// open beside it.
    fn heading_menu(
        &self,
        d: &HeadingDialog,
        pivot: &PivotTable,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let f = &pivot.fields[d.field];
        let name = f.shown_name().to_owned();
        let (left, top) = self.panel_under(d.under, (MENU_W, LIST_H + REST_H), window);
        let viewport = window.viewport_size();

        let choose = (d.fields.len() > 1).then(|| {
            let names: Vec<SharedString> = d
                .fields
                .iter()
                .map(|f| pivot.fields[*f].shown_name().to_owned().into())
                .collect();
            let at = d.fields.iter().position(|f| *f == d.field);
            let field = widgets::combo(
                "Select field",
                &names,
                at,
                &[],
                MENU_W - 24.,
                cx,
                |this, at, _, cx| this.turn_heading(at, cx),
            );
            column()
                .px_2()
                .gap_0p5()
                .child(dialog::label("Select field:"))
                .child(field)
        });
        let (up, down) = match d.kind {
            FieldKind::Dates => ("Sort Oldest to Newest", "Sort Newest to Oldest"),
            FieldKind::Numbers => ("Sort Smallest to Largest", "Sort Largest to Smallest"),
            FieldKind::Items => ("Sort A to Z", "Sort Z to A"),
        };
        let sorted = |descending: bool| {
            f.sort
                .as_ref()
                .is_some_and(|s| s.descending == descending && s.by.is_none())
        };
        let look = |icon: &'static str| RowLook {
            icon: Some(icon),
            ..RowLook::default()
        };
        let sort = |descending: bool| {
            move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                this.finish_heading(window, cx, |s, index, field| {
                    let by = None;
                    s.sort_pivot_field(index, field, Some(PivotSort { descending, by }))
                });
            }
        };
        let dates = d.kind == FieldKind::Dates;
        let labels = if dates {
            "Date Filters"
        } else {
            "Label Filters"
        };
        let toggle = |sub: Sub| {
            move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                this.edit_heading(cx, |d| d.sub = (d.sub != Some(sub)).then_some(sub));
            }
        };
        let rows = [
            menu_row(
                "heading-up",
                up,
                RowLook {
                    checked: sorted(false),
                    ..look("text_sort_ascending")
                },
                cx,
                sort(false),
            ),
            menu_row(
                "heading-down",
                down,
                RowLook {
                    checked: sorted(true),
                    ..look("text_sort_descending")
                },
                cx,
                sort(true),
            ),
            menu_row(
                "heading-more",
                "More Sort Options\u{2026}",
                RowLook::default(),
                cx,
                |this, window, cx| this.open_heading_page(Page::Sort, None, window, cx),
            ),
        ];
        let filters = [
            menu_row(
                "heading-clear",
                &format!("Clear Filter From \u{201c}{name}\u{201d}"),
                RowLook {
                    disabled: !f.is_filtered(),
                    ..look("filter_dismiss")
                },
                cx,
                |this, window, cx| {
                    this.finish_heading(window, cx, GridState::clear_pivot_filter);
                },
            ),
            menu_row(
                "heading-labels",
                labels,
                RowLook {
                    sub: Some(d.sub == Some(Sub::Labels)),
                    checked: f.label_filter.is_some(),
                    disabled: !labels_filter(pivot, d.field),
                    ..RowLook::default()
                },
                cx,
                toggle(Sub::Labels),
            ),
            menu_row(
                "heading-values",
                "Value Filters",
                RowLook {
                    sub: Some(d.sub == Some(Sub::Values)),
                    checked: f.value_filter.is_some(),
                    disabled: pivot.data.is_empty(),
                    ..RowLook::default()
                },
                cx,
                toggle(Sub::Values),
            ),
        ];
        let search = self.pivot_text("Search", &d.search, 0, window, cx);
        let found = d.found();
        let all = !found.is_empty() && found.iter().all(|i| d.items[*i].2);
        let every = if d.search.text().trim().is_empty() {
            "(Select All)"
        } else {
            "(Select All Search Results)"
        };
        let places = found.clone();
        let every = dialog::checkbox(every, all, cx, move |this, _, cx| {
            let places = places.clone();
            this.edit_heading(cx, |d| {
                for i in places {
                    d.items[i].2 = !all;
                }
            });
        });
        let items: Vec<_> = found
            .iter()
            .take(MOST_ITEMS)
            .map(|i| {
                let (i, (_, shown, on)) = (*i, &d.items[*i]);
                dialog::plain_checkbox(shown.clone(), *on, cx, move |this, _, cx| {
                    this.edit_heading(cx, |d| d.items[i].2 ^= true);
                })
            })
            .collect();
        let list = controls::list_box(dialog::list("Items"))
            .h(px(LIST_H))
            .px_1()
            .overflow_y_scroll()
            .child(every)
            .children(items);
        let ok = if d.hidden().is_some() {
            dialog::default_button("OK", cx, Self::apply_heading_items)
        } else {
            dialog::disabled_button("OK")
        };
        let buttons =
            dialog::buttons([ok, dialog::button("Cancel", cx, Self::close_field_dialogs)]);
        let beside = d.sub.map(|sub| self.heading_filters(sub, dates, cx));
        // Beside the menu, on the side with room for it.
        let beside_left = if left + MENU_W + SUB_W <= f32::from(viewport.width) {
            left + MENU_W
        } else {
            (left - SUB_W).max(0.)
        };
        let panel = Access::new(Role::Dialog, format!("Sort and filter {name}"))
            .modal()
            .apply(dialog::surface("pivot-heading-menu", cx))
            .key_context("PivotFields")
            .track_focus(&self.pivots.focus);
        let panel = panel
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(
                flyout::menu_box(div().id("pivot-heading-box"))
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(MENU_W))
                    .occlude()
                    .children(choose)
                    .children(rows)
                    .child(flyout::separator())
                    .children(filters)
                    .child(flyout::separator())
                    .child(
                        column()
                            .px_2()
                            .gap_1()
                            .child(search)
                            .child(list)
                            .child(buttons),
                    ),
            )
            .children(beside.map(|list| list.absolute().left(px(beside_left)).top(px(top))))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.apply_heading_items(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                // Escape closes the list beside the menu first.
                match &mut this.pivots.fields.heading {
                    Some(d) if d.sub.is_some() => {
                        d.sub = None;
                        cx.notify();
                    }
                    _ => this.close_field_dialogs(window, cx),
                }
            }));
        let panel = self.text_keys(panel, TextTarget::Pivot, cx);
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(dialog::backdrop(cx, Self::close_field_dialogs))
            .child(panel)
    }

    /// The menu turned to another of its heading's fields.
    fn turn_heading(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(d) = &mut self.pivots.fields.heading else {
            return;
        };
        let (Some(field), Some(pivot)) = (
            d.fields.get(at).copied(),
            self.state.book.pivot_tables().get(d.index),
        ) else {
            return;
        };
        let kind = self.state.book.pivot_field_kind(d.index, field);
        d.turn_to(pivot, field, kind);
        cx.notify();
    }

    /// The list Label Filters or Value Filters opens.
    fn heading_filters(&self, sub: Sub, dates: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let name = match sub {
            Sub::Labels if dates => "Date Filters",
            Sub::Labels => "Label Filters",
            Sub::Values => "Value Filters",
        };
        let mut rows: Vec<gpui::AnyElement> = Vec::new();
        for (at, (line, name, pick)) in picks(sub, dates).into_iter().enumerate() {
            if line {
                rows.push(flyout::separator().into_any_element());
            }
            let row = menu_row(
                ("heading-filter", at),
                &name,
                RowLook::default(),
                cx,
                move |this, window, cx| this.pick_heading_filter(sub, pick, window, cx),
            );
            rows.push(row.into_any_element());
        }
        flyout::menu_box(Access::new(Role::Menu, name).apply(div().id("pivot-heading-filters")))
            .w(px(SUB_W))
            .max_h(px(LIST_H + REST_H))
            .overflow_y_scroll()
            .occlude()
            .children(rows)
    }

    /// The names of the table's value fields to choose one from.
    fn value_combo(
        &self,
        name: &str,
        chosen: usize,
        pivot: &PivotTable,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let names: Vec<SharedString> = pivot.data.iter().map(|v| v.name.clone().into()).collect();
        widgets::combo(
            name,
            &names,
            Some(chosen),
            &[],
            160.,
            cx,
            |this, at, _, cx| {
                this.edit_heading(cx, |d| d.data = at);
            },
        )
    }

    /// Label Filter, Date Filter and Value Filter: the comparison and its
    /// bounds.
    fn compare_page(
        &self,
        d: &HeadingDialog,
        pivot: &PivotTable,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let labels = d.page == Page::Labels;
        let dates = labels && d.kind == FieldKind::Dates;
        let of = compares(labels && !dates);
        let names: Vec<SharedString> = of.iter().map(|c| compare_name(*c, dates).into()).collect();
        let at = of.iter().position(|c| *c == d.compare);
        let compare = widgets::combo(
            "Comparison",
            &names,
            at,
            &[],
            COMPARE_W,
            cx,
            move |this, at, _, cx| {
                this.edit_heading(cx, |d| {
                    d.compare = of[at];
                    if !d.compare.takes_two() {
                        d.current = 0;
                    }
                });
            },
        );
        let line = row()
            .gap_2()
            .children((!labels).then(|| self.value_combo("Value field", d.data, pivot, cx)))
            .child(compare);
        let two = d.compare.takes_two();
        let low = self.pivot_text(
            if two { "First value" } else { "Value" },
            &d.texts[0],
            0,
            window,
            cx,
        );
        let mut bounds = row().gap_2().child(low.flex_1());
        if two {
            let high = self.pivot_text("Second value", &d.texts[1], 1, window, cx);
            bounds = bounds.child("and").child(high.flex_1());
        }
        let about = match (labels, dates) {
            (_, true) => "Show items for which the date",
            (true, _) => "Show items for which the label",
            _ => "Show items for which",
        };
        column()
            .gap_2()
            .child(about)
            .child(line)
            .child(bounds)
            .when(labels && !dates, |c| {
                c.child("Use ? to represent any single character")
                    .child("Use * to represent any series of characters")
            })
    }

    /// Top 10 Filter: Top or Bottom, how many, of what and by which value
    /// field.
    fn top_page(
        &self,
        d: &HeadingDialog,
        pivot: &PivotTable,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        const OF: [PivotTopOf; 3] = [PivotTopOf::Items, PivotTopOf::Percent, PivotTopOf::Sum];
        let names = ["Top", "Bottom"].map(SharedString::from);
        let end = usize::from(!d.top);
        let end = widgets::combo(
            "Show",
            &names,
            Some(end),
            &[],
            80.,
            cx,
            |this, at, _, cx| {
                this.edit_heading(cx, |d| d.top = at == 0);
            },
        );
        let count = self.pivot_text("Amount", &d.texts[0], 0, window, cx);
        let names = ["Items", "Percent", "Sum"].map(SharedString::from);
        let of = OF.iter().position(|o| *o == d.of);
        let of = widgets::combo("Of", &names, of, &[], 84., cx, |this, at, _, cx| {
            this.edit_heading(cx, |d| d.of = OF[at]);
        });
        column().gap_2().child("Show").child(
            row()
                .gap_2()
                .child(end)
                .child(count.w(px(56.)))
                .child(of)
                .child("by")
                .child(self.value_combo("By", d.data, pivot, cx)),
        )
    }

    /// More Sort Options: as the items stand, or up or down by the field's
    /// labels or a value field, its grand totals or its values on a line.
    fn sort_page(
        &self,
        d: &HeadingDialog,
        pivot: &PivotTable,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut order = |name: &'static str, order: Order| {
            dialog::choice(name, d.order == order, cx, move |this, _, cx| {
                this.edit_heading(cx, |d| d.order = order);
            })
        };
        let mut manual = order(
            "&Manual (you can drag items to rearrange them)",
            Order::Manual,
        );
        let mut up = order("&Ascending (A to Z) by:", Order::Ascending);
        let mut down = order("&Descending (Z to A) by:", Order::Descending);
        dialog::join([&mut manual, &mut up, &mut down]);
        let own = pivot.fields[d.field].shown_name().to_owned();
        let names: Vec<SharedString> = std::iter::once(own.into())
            .chain(pivot.data.iter().map(|v| v.name.clone().into()))
            .collect();
        let chosen = d.by.map_or(0, |by| by + 1);
        let by = if d.order == Order::Manual {
            widgets::disabled_combo("Sort by", names[chosen].clone(), 220.)
        } else {
            widgets::combo(
                "Sort by",
                &names,
                Some(chosen),
                &[],
                220.,
                cx,
                |this, at, _, cx| {
                    this.edit_heading(cx, |d| d.by = at.checked_sub(1));
                },
            )
        };
        let body = column()
            .gap_1()
            .child(heading("Sort options"))
            .child(manual)
            .child(up)
            .child(down)
            .child(div().pl_4().child(by));
        if d.order == Order::Manual || d.by.is_none() {
            return body;
        }
        let across = pivot.rows.contains(&d.field);
        let line = if across {
            "Values in selected &column:"
        } else {
            "Values in selected &row:"
        };
        let mut total = dialog::choice("&Grand Total", !d.by_line, cx, |this, _, cx| {
            this.edit_heading(cx, |d| d.by_line = false);
        });
        let mut values = dialog::choice(line, d.by_line, cx, |this, _, cx| {
            this.edit_heading(cx, |d| d.by_line = true);
        });
        dialog::join([&mut total, &mut values]);
        let cell = d.by_line.then(|| {
            let cell = self.pivot_box(
                "Cell of the line",
                &d.texts[0],
                0,
                BoxStyle::CELLS,
                window,
                cx,
            );
            div().pl_4().child(cell.w(px(120.)))
        });
        body.child(heading("Sort by"))
            .child(total)
            .child(values)
            .children(cell)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::seen;

    /// Region and City down the side with Amount summed, from A3.
    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                let rows = [
                    ["Region", "City", "Amount"],
                    ["North", "Oslo", "10"],
                    ["South", "Rome", "20"],
                    ["West", "Cork", "5"],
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
        (wb, vcx)
    }

    fn of(role: Role, name: &str) -> Option<Access> {
        let frame = seen::last_frame();
        frame
            .iter()
            .find(|a| a.role == role && a.label == name)
            .cloned()
    }

    fn labels(wb: &Workbook) -> Vec<String> {
        let last = wb.state.book.pivot_tables()[0].range.end.row;
        (3..=last)
            .map(|r| wb.state.display(CellRef::new(r, 0)).unwrap_or_default())
            .collect()
    }

    #[gpui::test]
    fn a_heading_opens_excels_menu_and_its_items_are_ticked(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        assert!(of(Role::Button, "Sort and filter Row Labels").is_some());
        // The button is at the right of the heading, A3.
        let (x, y) = wb.read_with(vcx, |wb, _| {
            let s = &wb.state;
            (
                wb.grid_left() + s.header_width() + s.col_width(0) - 9.,
                wb.grid_top() + s.header_height() + wb.row_y(2) + s.row_height(2) / 2.,
            )
        });
        vcx.simulate_click(point(px(x), px(y)), Modifiers::default());
        vcx.run_until_parked();
        for name in [
            "Sort A to Z",
            "Sort Z to A",
            "More Sort Options\u{2026}",
            "Label Filters",
            "Value Filters",
        ] {
            let row = of(Role::MenuItem, name).unwrap_or_else(|| panic!("no {name}"));
            assert!(!row.disabled, "{name}");
        }
        assert!(
            of(Role::MenuItem, "Clear Filter From \u{201c}Region\u{201d}")
                .unwrap()
                .disabled
        );
        assert!(of(Role::CheckBox, "South").unwrap().toggled.is_some());
        // The city is chosen, one unticked, and OK hides it.
        wb.update_in(vcx, |wb, window, cx| {
            wb.turn_heading(1, cx);
            wb.edit_heading(cx, |d| {
                let rome = d.items.iter().position(|i| i.0 == "Rome").unwrap();
                d.items[rome].2 = false;
            });
            wb.apply_heading_items(window, cx);
            assert!(wb.pivots.fields.heading.is_none());
        });
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert_eq!(labels(wb), ["North", "Oslo", "West", "Cork", "Grand Total"]);
        });
        let button = of(Role::Button, "Sort and filter Row Labels").unwrap();
        assert_eq!(button.description.as_deref(), Some("Filtered"));
    }

    #[gpui::test]
    fn the_cell_menu_sorts_and_filters_the_field_of_a_label(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        // The names in a menu, those of its submenus after it.
        fn names(items: &[MenuItem]) -> Vec<String> {
            let mut out = Vec::new();
            for item in items {
                match item {
                    MenuItem::Submenu(menu) => {
                        out.push(menu.name.to_string());
                        out.extend(names(&menu.items));
                    }
                    MenuItem::Action { name, disabled, .. } => {
                        out.push(format!("{name}{}", if *disabled { " -" } else { "" }));
                    }
                    _ => {}
                }
            }
            out
        }
        let menu = |wb: &Workbook| names(&context_items(&wb.state));
        let run = |wb: &mut Workbook, command, window: &mut Window, cx: &mut Context<Workbook>| {
            wb.run_field_command(command, window, cx);
        };
        wb.update_in(vcx, |wb, window, cx| {
            let first = labels(wb);
            let label = CellRef::new(3, 0);
            wb.state.select(label, false);
            assert_eq!(
                menu(wb),
                [
                    "Sort",
                    "Sort A to Z",
                    "Sort Z to A",
                    "More Sort Options\u{2026}",
                    "Filter",
                    "Clear Filter From \u{201c}Region\u{201d} -",
                    "Keep Only Selected Items",
                    "Hide Selected Items",
                    "Top 10\u{2026}",
                    "Label Filters\u{2026}",
                    "Value Filters\u{2026}",
                ]
            );
            run(wb, FieldCommand::Sort { descending: true }, window, cx);
            assert_ne!(labels(wb), first);
            wb.update(cx, GridState::undo);
            assert_eq!(labels(wb), first);

            wb.state.select(label, false);
            run(wb, FieldCommand::Hide, window, cx);
            assert!(!labels(wb).contains(&first[0]));
            assert!(menu(wb).contains(&"Clear Filter From \u{201c}Region\u{201d}".to_owned()));
            wb.state.select(label, false);
            run(wb, FieldCommand::Clear, window, cx);
            assert_eq!(labels(wb), first);

            // Each dialog opens on the field, with no menu before it.
            run(wb, FieldCommand::Top, window, cx);
            let d = wb.pivots.fields.heading.as_ref().unwrap();
            assert_eq!((d.page, d.field), (Page::Top, 0));
            wb.close_field_dialogs(window, cx);

            // A value offers its sorts alone, and the grand total's label
            // nothing.
            wb.state.select(CellRef::new(3, 1), false);
            assert_eq!(
                menu(wb),
                [
                    "Sort",
                    "Sort Smallest to Largest",
                    "Sort Largest to Smallest"
                ]
            );
            let total = wb.state.book.pivot_tables()[0].range.end.row;
            wb.state.select(CellRef::new(total, 0), false);
            assert!(menu(wb).is_empty());
        });
    }

    #[gpui::test]
    fn the_filter_dialogs_and_more_sort_options_apply(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let cell = CellRef::new(2, 0);
        wb.update_in(vcx, |wb, window, cx| {
            wb.open_heading_menu(0, cell, window, cx);
            wb.edit_heading(cx, |d| d.sub = Some(Sub::Values));
        });
        vcx.run_until_parked();
        assert!(of(Role::MenuItem, "Greater Than Or Equal To\u{2026}").is_some());
        wb.update_in(vcx, |wb, window, cx| {
            wb.pick_heading_filter(Sub::Values, Pick::Top, window, cx);
        });
        vcx.run_until_parked();
        assert!(of(Role::Dialog, "Top 10 Filter (Region)").is_some());
        wb.update_in(vcx, |wb, window, cx| {
            // No number is refused, with the dialog kept.
            wb.edit_heading(cx, |d| d.texts[0] = TextBuffer::new("x".to_owned()));
            wb.apply_heading_page(window, cx);
            assert!(wb.pivots.fields.heading.as_ref().unwrap().error.is_some());
            wb.edit_heading(cx, |d| d.texts[0] = TextBuffer::new("2".to_owned()));
            wb.apply_heading_page(window, cx);
            assert_eq!(
                labels(wb),
                ["North", "Oslo", "South", "Rome", "Grand Total"]
            );

            // The labels, in place of it.
            wb.open_heading_menu(0, cell, window, cx);
            let ends = Pick::Compare(PivotCompare::NotEndsWith);
            wb.pick_heading_filter(Sub::Labels, ends, window, cx);
        });
        vcx.run_until_parked();
        assert!(of(Role::Dialog, "Label Filter (Region)").is_some());
        wb.update_in(vcx, |wb, window, cx| {
            wb.edit_heading(cx, |d| d.texts[0] = TextBuffer::new("TH".to_owned()));
            wb.apply_heading_page(window, cx);
            assert_eq!(labels(wb), ["West", "Cork", "Grand Total"]);
            wb.open_heading_menu(0, cell, window, cx);
            wb.finish_heading(window, cx, GridState::clear_pivot_filter);

            // Down by the values of the column B4 is in.
            wb.open_heading_menu(0, cell, window, cx);
            wb.open_heading_page(Page::Sort, None, window, cx);
            wb.edit_heading(cx, |d| {
                (d.order, d.by, d.by_line) = (Order::Descending, Some(0), true);
            });
        });
        vcx.run_until_parked();
        assert!(of(Role::RadioButton, "Values in selected column:").is_some());
        wb.update_in(vcx, |wb, window, cx| {
            wb.edit_heading(cx, |d| d.texts[0] = TextBuffer::new("Z99".to_owned()));
            wb.apply_heading_page(window, cx);
            assert!(wb.pivots.fields.heading.as_ref().unwrap().error.is_some());
            wb.edit_heading(cx, |d| d.texts[0] = TextBuffer::new("$B$4".to_owned()));
            wb.apply_heading_page(window, cx);
            assert_eq!(labels(wb)[..3], ["South", "Rome", "North"]);
        });
    }
}
