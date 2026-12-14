//! Sorting from the Data menu, and the AutoFilter: dropdown buttons on its
//! headings and the menu of a column's values they open, with a search
//! box over the values, number, text and date conditions (Excel's Custom
//! AutoFilter dialog among them), and filtering by cell colour, font
//! colour and icon.

use std::ops::Range;

use gpui::{
    Context, Div, MouseButton, MouseDownEvent, SharedString, Window, div, prelude::*, px,
    uniform_list,
};
use zcel_core::{
    CellRef, CellValue, Color, ColumnFilter, Condition, Criteria, DateSystem, DynamicKind,
    FilterColors, FilterOp, FilterScope, IconStyle, SheetId, TextBuffer,
};

use super::a11y_shell::Access;
use super::document::Notice;
use super::text_input::{Surface, TextTarget};
use super::{Cancel, Confirm, LINE_H, Workbook, colors, sheet_look};
use crate::state::FilterKind;
use crate::workbook::tokens::{self, TokenStyle};
use gpui::Role;
use gpui::accesskit::HasPopup;

const MENU_W: f32 = 260.;
/// The Custom AutoFilter dialog's width.
const CUSTOM_W: f32 = 420.;
const ITEM_H: f32 = 22.;
/// Height of the scrolling list of values.
const LIST_H: f32 = 176.;
const MENU_CONTEXT: &str = "FilterMenu";
/// The tallest the presets popup grows before it scrolls.
const PRESETS_MAX_H: f32 = 440.;

/// A text field of the filter menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum FilterField {
    Search,
    First,
    Second,
    Count,
}

/// Which pane the menu shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pane {
    Values,
    /// One or two comparisons: Excel's Custom AutoFilter dialog.
    Custom,
    /// The top or bottom so many.
    Top,
}

/// The open value menu of one filter column. Ticks change only this
/// until OK applies them.
pub(super) struct FilterMenu {
    sheet: SheetId,
    /// The sheet's filter or a table's.
    scope: FilterScope,
    col: u32,
    kind: FilterKind,
    values: Vec<String>,
    checked: Vec<bool>,
    /// Whether empty cells show; `None` when the column has none.
    blanks: Option<bool>,
    /// The condition the column is filtered by, when it is one rather
    /// than a list of values.
    criteria: Option<String>,
    pane: Pane,
    search: TextBuffer,
    field: FilterField,
    first_op: CustomOp,
    first: TextBuffer,
    and: bool,
    /// The second condition's operator; `None` (Excel's blank) for none.
    second_op: Option<CustomOp>,
    second: TextBuffer,
    /// The operator list open under the first condition (`false`) or the
    /// second.
    op_list: Option<bool>,
    /// The column's colours and icons, for Filter by Color.
    colors: FilterColors,
    /// Where the Filter by Color popup opens, when open.
    colors_at: Option<gpui::Point<gpui::Pixels>>,
    /// The column's heading, as the Custom AutoFilter dialog names it.
    heading: String,
    top: bool,
    percent: bool,
    count: TextBuffer,
}

impl FilterMenu {
    /// The indices of the values the search leaves showing.
    fn shown(&self) -> Vec<usize> {
        let needle = self.search.text().trim().to_lowercase();
        self.values
            .iter()
            .enumerate()
            .filter(|(_, v)| needle.is_empty() || v.to_lowercase().contains(&needle))
            .map(|(i, _)| i)
            .collect()
    }

    fn all_checked(&self) -> bool {
        let shown = self.shown();
        shown.iter().all(|&i| self.checked[i])
            && (self.blanks.unwrap_or(true) || !self.search.text().is_empty())
    }

    /// Ticks or unticks every value the search shows.
    fn set_all(&mut self, on: bool) {
        for i in self.shown() {
            self.checked[i] = on;
        }
        if self.search.text().is_empty()
            && let Some(b) = &mut self.blanks
        {
            *b = on;
        }
    }

    /// The filter the ticks describe, `None` when everything shows.
    fn filter(&self) -> Option<ColumnFilter> {
        let every = self.checked.iter().all(|c| *c) && self.blanks.unwrap_or(true);
        (!every).then(|| ColumnFilter {
            values: self
                .values
                .iter()
                .zip(&self.checked)
                .filter(|(_, c)| **c)
                .map(|(v, _)| v.clone())
                .collect(),
            blanks: self.blanks.unwrap_or(false),
            criteria: None,
            bounds: None,
        })
    }

    /// Whether `field` is the one being typed into.
    pub(super) fn field_is(&self, field: FilterField) -> bool {
        self.field == field
    }

    pub(super) fn buffer(&mut self) -> &mut TextBuffer {
        match self.field {
            FilterField::Search => &mut self.search,
            FilterField::First => &mut self.first,
            FilterField::Second => &mut self.second,
            FilterField::Count => &mut self.count,
        }
    }

    pub(super) fn buffer_ref(&self) -> &TextBuffer {
        match self.field {
            FilterField::Search => &self.search,
            FilterField::First => &self.first,
            FilterField::Second => &self.second,
            FilterField::Count => &self.count,
        }
    }

    /// The custom pane's condition, or why it is not one. In a column of
    /// numbers or dates a value typed as a number or a date (`1,000`,
    /// `2026-03-01`) is kept as the number it stands for, a date as its
    /// serial in `system`, as Excel writes it.
    fn custom_criteria(&self, system: DateSystem) -> Result<Criteria, &'static str> {
        let value = |text: &str| -> String {
            let text = text.trim();
            if self.kind == FilterKind::Text {
                return text.to_owned();
            }
            match CellValue::parse_input_in(text, system) {
                Some((CellValue::Number(n), _)) => n.to_string(),
                _ => text.to_owned(),
            }
        };
        let first = value(self.first.text());
        if first.is_empty() {
            return Err("Type a value to compare with");
        }
        let second = self
            .second_op
            .map(|op| (op, value(self.second.text())))
            .filter(|(_, v)| !v.is_empty())
            .map(|(op, v)| op.condition(&v));
        Ok(Criteria::Custom {
            first: self.first_op.condition(&first),
            second,
            and: self.and,
        })
    }

    fn top_criteria(&self) -> Result<Criteria, &'static str> {
        let count: u32 = self
            .count
            .text()
            .trim()
            .parse()
            .map_err(|_| "Type how many")?;
        if count == 0 || (self.percent && count > 100) {
            return Err("Type a count from 1 up (or a percentage up to 100)");
        }
        Ok(Criteria::Top {
            top: self.top,
            percent: self.percent,
            count,
        })
    }
}

/// An operator of Excel's Custom AutoFilter dialog. The text ones are
/// comparisons with wildcards around the value (`begins with x` is
/// `= x*`), as Excel writes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CustomOp {
    Equals,
    NotEqual,
    Greater,
    GreaterOrEqual,
    Less,
    LessOrEqual,
    BeginsWith,
    NotBeginsWith,
    EndsWith,
    NotEndsWith,
    Contains,
    NotContains,
}

impl CustomOp {
    const ALL: [Self; 12] = [
        Self::Equals,
        Self::NotEqual,
        Self::Greater,
        Self::GreaterOrEqual,
        Self::Less,
        Self::LessOrEqual,
        Self::BeginsWith,
        Self::NotBeginsWith,
        Self::EndsWith,
        Self::NotEndsWith,
        Self::Contains,
        Self::NotContains,
    ];

    /// The operator as Excel's dialog lists it; a date column's
    /// comparisons are after and before.
    fn label(self, kind: FilterKind) -> &'static str {
        let dates = kind == FilterKind::Date;
        match self {
            Self::Equals => "equals",
            Self::NotEqual => "does not equal",
            Self::Greater if dates => "is after",
            Self::Greater => "is greater than",
            Self::GreaterOrEqual if dates => "is after or equal to",
            Self::GreaterOrEqual => "is greater than or equal to",
            Self::Less if dates => "is before",
            Self::Less => "is less than",
            Self::LessOrEqual if dates => "is before or equal to",
            Self::LessOrEqual => "is less than or equal to",
            Self::BeginsWith => "begins with",
            Self::NotBeginsWith => "does not begin with",
            Self::EndsWith => "ends with",
            Self::NotEndsWith => "does not end with",
            Self::Contains => "contains",
            Self::NotContains => "does not contain",
        }
    }

    /// The comparison and the wildcards it puts before and after the value.
    fn parts(self) -> (FilterOp, &'static str, &'static str) {
        use FilterOp::*;
        match self {
            Self::Equals => (Equal, "", ""),
            Self::NotEqual => (NotEqual, "", ""),
            Self::Greater => (GreaterThan, "", ""),
            Self::GreaterOrEqual => (GreaterOrEqual, "", ""),
            Self::Less => (LessThan, "", ""),
            Self::LessOrEqual => (LessOrEqual, "", ""),
            Self::BeginsWith => (Equal, "", "*"),
            Self::NotBeginsWith => (NotEqual, "", "*"),
            Self::EndsWith => (Equal, "*", ""),
            Self::NotEndsWith => (NotEqual, "*", ""),
            Self::Contains => (Equal, "*", "*"),
            Self::NotContains => (NotEqual, "*", "*"),
        }
    }

    /// The condition the operator and `value` make.
    pub(super) fn condition(self, value: &str) -> Condition {
        let (op, before, after) = self.parts();
        Condition {
            op,
            value: format!("{before}{value}{after}"),
        }
    }

    /// The operator and value a condition shows as in the dialog: an equal
    /// or unequal comparison with a wildcard at either end (not escaped
    /// with `~`) is a text operator, as Excel shows it again.
    pub(super) fn of(condition: &Condition) -> (Self, String) {
        let v = condition.value.as_str();
        let plain = |op| (op, v.to_owned());
        let lead = v.len() > 1 && v.starts_with('*');
        let trail = v.len() > 1 && v.ends_with('*') && !v.ends_with("~*");
        let inner = |a: usize, b: usize| v[a..v.len() - b].to_owned();
        let not = condition.op == FilterOp::NotEqual;
        match condition.op {
            FilterOp::Equal | FilterOp::NotEqual if lead && trail && v.len() > 2 => (
                if not {
                    Self::NotContains
                } else {
                    Self::Contains
                },
                inner(1, 1),
            ),
            FilterOp::Equal | FilterOp::NotEqual if trail => (
                if not {
                    Self::NotBeginsWith
                } else {
                    Self::BeginsWith
                },
                inner(0, 1),
            ),
            FilterOp::Equal | FilterOp::NotEqual if lead => (
                if not {
                    Self::NotEndsWith
                } else {
                    Self::EndsWith
                },
                inner(1, 0),
            ),
            FilterOp::Equal => plain(Self::Equals),
            FilterOp::NotEqual => plain(Self::NotEqual),
            FilterOp::GreaterThan => plain(Self::Greater),
            FilterOp::GreaterOrEqual => plain(Self::GreaterOrEqual),
            FilterOp::LessThan => plain(Self::Less),
            FilterOp::LessOrEqual => plain(Self::LessOrEqual),
        }
    }
}

/// What Filter by Color can pick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ColorPick {
    Fill(Option<Color>),
    Font(Option<Color>),
    Icon(IconStyle, Option<u8>),
}

impl ColorPick {
    fn criteria(self) -> Criteria {
        match self {
            Self::Fill(color) => Criteria::Color { color, font: false },
            Self::Font(color) => Criteria::Color { color, font: true },
            Self::Icon(style, index) => Criteria::Icon { style, index },
        }
    }
}

/// The presets popup: its items and where it opens.
pub(super) type Presets = (Vec<(&'static str, Preset)>, gpui::Point<gpui::Pixels>);

/// A preset of the Number, Text or Date Filters row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Preset {
    /// A comparison to type a value for; the strings wrap the value with
    /// wildcards for text presets (`Begins With` is `x*`).
    Compare(FilterOp, &'static str, &'static str),
    Between,
    Top,
    Dynamic(DynamicKind),
    /// The Custom AutoFilter dialog, with the column's conditions.
    Custom,
}

fn presets(kind: FilterKind) -> Vec<(&'static str, Preset)> {
    use FilterOp::*;
    match kind {
        FilterKind::Number => vec![
            ("Equals…", Preset::Compare(Equal, "", "")),
            ("Does Not Equal…", Preset::Compare(NotEqual, "", "")),
            ("Greater Than…", Preset::Compare(GreaterThan, "", "")),
            (
                "Greater Than Or Equal To…",
                Preset::Compare(GreaterOrEqual, "", ""),
            ),
            ("Less Than…", Preset::Compare(LessThan, "", "")),
            (
                "Less Than Or Equal To…",
                Preset::Compare(LessOrEqual, "", ""),
            ),
            ("Between…", Preset::Between),
            ("Top 10…", Preset::Top),
            ("Above Average", Preset::Dynamic(DynamicKind::AboveAverage)),
            ("Below Average", Preset::Dynamic(DynamicKind::BelowAverage)),
            ("Custom Filter…", Preset::Custom),
        ],
        FilterKind::Text => vec![
            ("Equals…", Preset::Compare(Equal, "", "")),
            ("Does Not Equal…", Preset::Compare(NotEqual, "", "")),
            ("Begins With…", Preset::Compare(Equal, "", "*")),
            ("Ends With…", Preset::Compare(Equal, "*", "")),
            ("Contains…", Preset::Compare(Equal, "*", "*")),
            ("Does Not Contain…", Preset::Compare(NotEqual, "*", "*")),
            ("Custom Filter…", Preset::Custom),
        ],
        FilterKind::Date => vec![
            ("Equals…", Preset::Compare(Equal, "", "")),
            ("Before…", Preset::Compare(LessThan, "", "")),
            ("After…", Preset::Compare(GreaterThan, "", "")),
            ("Between…", Preset::Between),
            ("Today", Preset::Dynamic(DynamicKind::Today)),
            ("Yesterday", Preset::Dynamic(DynamicKind::Yesterday)),
            ("Tomorrow", Preset::Dynamic(DynamicKind::Tomorrow)),
            ("This Week", Preset::Dynamic(DynamicKind::ThisWeek)),
            ("Last Week", Preset::Dynamic(DynamicKind::LastWeek)),
            ("Next Week", Preset::Dynamic(DynamicKind::NextWeek)),
            ("This Month", Preset::Dynamic(DynamicKind::ThisMonth)),
            ("Last Month", Preset::Dynamic(DynamicKind::LastMonth)),
            ("Next Month", Preset::Dynamic(DynamicKind::NextMonth)),
            ("Next Quarter", Preset::Dynamic(DynamicKind::NextQuarter)),
            ("This Quarter", Preset::Dynamic(DynamicKind::ThisQuarter)),
            ("Last Quarter", Preset::Dynamic(DynamicKind::LastQuarter)),
            ("Next Year", Preset::Dynamic(DynamicKind::NextYear)),
            ("This Year", Preset::Dynamic(DynamicKind::ThisYear)),
            ("Last Year", Preset::Dynamic(DynamicKind::LastYear)),
            ("Year To Date", Preset::Dynamic(DynamicKind::YearToDate)),
            // Excel's All Dates in the Period: a quarter or month of any
            // year.
            ("Quarter 1", Preset::Dynamic(DynamicKind::Quarter(1))),
            ("Quarter 2", Preset::Dynamic(DynamicKind::Quarter(2))),
            ("Quarter 3", Preset::Dynamic(DynamicKind::Quarter(3))),
            ("Quarter 4", Preset::Dynamic(DynamicKind::Quarter(4))),
            ("January", Preset::Dynamic(DynamicKind::Month(1))),
            ("February", Preset::Dynamic(DynamicKind::Month(2))),
            ("March", Preset::Dynamic(DynamicKind::Month(3))),
            ("April", Preset::Dynamic(DynamicKind::Month(4))),
            ("May", Preset::Dynamic(DynamicKind::Month(5))),
            ("June", Preset::Dynamic(DynamicKind::Month(6))),
            ("July", Preset::Dynamic(DynamicKind::Month(7))),
            ("August", Preset::Dynamic(DynamicKind::Month(8))),
            ("September", Preset::Dynamic(DynamicKind::Month(9))),
            ("October", Preset::Dynamic(DynamicKind::Month(10))),
            ("November", Preset::Dynamic(DynamicKind::Month(11))),
            ("December", Preset::Dynamic(DynamicKind::Month(12))),
            ("Custom Filter…", Preset::Custom),
        ],
    }
}

impl Workbook {
    /// Data > Sort: by the active cell's column.
    pub(super) fn sort(&mut self, descending: bool, cx: &mut Context<Self>) {
        let mut result = Ok(());
        self.update(cx, |s| result = s.sort_by_active(descending));
        self.report(result);
    }

    /// Data > Filter: turns the AutoFilter on or off.
    pub(super) fn toggle_filter(&mut self, cx: &mut Context<Self>) {
        self.filter_menu = None;
        let mut result = Ok(());
        self.update(cx, |s| result = s.toggle_filter());
        self.report(result);
    }

    fn report(&mut self, result: Result<(), &'static str>) {
        if let Err(e) = result {
            self.notice = Some(Notice::error(e));
        }
    }

    /// Dropdown buttons over the headings of the filters (the sheet's
    /// and its tables') that `row` holds.
    pub(super) fn filter_buttons(
        &self,
        row: u32,
        cols: &[u32],
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let row_h = self.state.row_height(row);
        let mut buttons = Vec::new();
        for (scope, filter) in self.state.filters_on_sheet() {
            if filter.header_row() != row {
                continue;
            }
            let (first, last) = (filter.range.start.col, filter.range.end.col);
            for col in cols
                .iter()
                .copied()
                .filter(|col| (first..=last).contains(col))
            {
                let filtered = filter.columns.contains_key(&col);
                buttons.push(self.filter_button_at(scope.clone(), col, row_h, filtered, cx));
            }
        }
        buttons
    }

    fn filter_button_at(
        &self,
        scope: FilterScope,
        col: u32,
        row_h: f32,
        filtered: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let right = self.state.col_offset(col) + self.state.col_width(col);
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
        let name = format!("Filter {}", zcel_core::column_name(col));
        let button = Access::new(Role::Button, name)
            .description(if filtered { "Filtered" } else { "" })
            .popup(HasPopup::Menu)
            .apply(div().id(("filter-button", col as usize)))
            .cursor_pointer()
            .child(sheet_look::dropdown_button(side, look))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_filter_menu(scope.clone(), col, window, cx);
                }),
            );
        div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .occlude()
            .child(button)
    }

    /// Alt+Down on a heading of the filter: opens its menu.
    pub(super) fn open_filter_menu_at_active(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let active = self.state.active();
        let scope = self
            .state
            .filter_at(active)
            .filter(|(_, f)| f.header_row() == active.row && f.range.contains_col(active.col))
            .map(|(scope, _)| scope);
        let in_header = scope.is_some();
        if let Some(scope) = scope {
            self.open_filter_menu(scope, active.col, window, cx);
        }
        in_header
    }

    fn open_filter_menu(
        &mut self,
        scope: FilterScope,
        col: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.state.commit() {
            return;
        }
        let (values, has_blanks) = self.state.filter_values_in(&scope, col);
        let current = self
            .state
            .filter_in(&scope)
            .and_then(|f| f.columns.get(&col))
            .cloned();
        let checked = values
            .iter()
            .map(|v| current.as_ref().is_none_or(|f| f.matches(Some(v))))
            .collect();
        let blanks = has_blanks.then(|| current.as_ref().is_none_or(|f| f.blanks));
        let criteria = current
            .as_ref()
            .and_then(|f| f.criteria.as_ref())
            .map(ToString::to_string);
        let colors = self.state.filter_colors_in(&scope, col);
        let heading = self
            .state
            .filter_in(&scope)
            .and_then(|f| self.state.display(CellRef::new(f.header_row(), col)))
            .unwrap_or_default();
        self.filter_menu = Some(FilterMenu {
            sheet: self.state.sheet(),
            kind: self.state.filter_column_kind_in(&scope, col),
            scope,
            col,
            values,
            checked,
            blanks,
            criteria,
            pane: Pane::Values,
            search: TextBuffer::default(),
            field: FilterField::Search,
            first_op: CustomOp::Equals,
            first: TextBuffer::default(),
            and: true,
            second_op: None,
            second: TextBuffer::default(),
            op_list: None,
            colors,
            colors_at: None,
            heading,
            top: true,
            percent: false,
            count: TextBuffer::new("10"),
        });
        window.focus(&self.filter_focus, cx);
        cx.notify();
    }

    fn close_filter_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter_menu = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn edit_filter_menu(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut FilterMenu)) {
        if let Some(menu) = &mut self.filter_menu {
            edit(menu);
            cx.notify();
        }
    }

    /// Filters the menu's column by `filter`, closing the menu.
    fn apply_column_filter(
        &mut self,
        filter: Option<ColumnFilter>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((scope, col)) = self.filter_menu.as_ref().map(|m| (m.scope.clone(), m.col)) else {
            return;
        };
        self.close_filter_menu(window, cx);
        self.update(cx, |s| s.set_column_filter_in(&scope, col, filter));
    }

    /// OK, or Enter: applies whatever the open pane describes.
    fn confirm_filter_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.filter_menu.as_ref() else {
            return;
        };
        let criteria = match menu.pane {
            Pane::Values => {
                let filter = menu.filter();
                self.apply_column_filter(filter, window, cx);
                return;
            }
            Pane::Custom => menu.custom_criteria(self.state.book.date_system()),
            Pane::Top => menu.top_criteria(),
        };
        match criteria {
            Ok(c) => self.apply_column_filter(Some(ColumnFilter::by(c)), window, cx),
            Err(e) => {
                self.notice = Some(Notice::error(e));
                cx.notify();
            }
        }
    }

    /// Takes a preset from the conditions row: dynamic ones apply at
    /// once, the others open a pane to type into.
    fn pick_filter_preset(&mut self, preset: Preset, window: &mut Window, cx: &mut Context<Self>) {
        match preset {
            Preset::Dynamic(kind) => {
                let filter = ColumnFilter::by(Criteria::Dynamic(kind));
                self.apply_column_filter(Some(filter), window, cx);
            }
            // As in Excel, each opens the Custom AutoFilter dialog with
            // its operator chosen.
            Preset::Compare(op, before, after) => self.edit_filter_menu(cx, |m| {
                let (op, _) = CustomOp::of(&Condition {
                    op,
                    value: format!("{before}x{after}"),
                });
                m.pane = Pane::Custom;
                m.first_op = op;
                m.first = TextBuffer::default();
                m.second_op = None;
                m.second = TextBuffer::default();
                m.and = true;
                m.field = FilterField::First;
            }),
            Preset::Between => self.edit_filter_menu(cx, |m| {
                m.pane = Pane::Custom;
                m.first_op = CustomOp::GreaterOrEqual;
                m.first = TextBuffer::default();
                m.and = true;
                m.second_op = Some(CustomOp::LessOrEqual);
                m.second = TextBuffer::default();
                m.field = FilterField::First;
            }),
            Preset::Custom => {
                let system = self.state.book.date_system();
                let current = self.filter_menu.as_ref().and_then(|m| {
                    self.state
                        .filter_in(&m.scope)?
                        .columns
                        .get(&m.col)?
                        .criteria
                        .clone()
                });
                self.edit_filter_menu(cx, |m| {
                    m.pane = Pane::Custom;
                    m.field = FilterField::First;
                    m.and = true;
                    m.first_op = CustomOp::Equals;
                    m.first = TextBuffer::default();
                    m.second_op = None;
                    m.second = TextBuffer::default();
                    // The column's conditions, as Excel fills the dialog in:
                    // a date column's serials shown as dates.
                    let shown = |value: String| match value.parse::<f64>() {
                        Ok(n) if m.kind == FilterKind::Date => {
                            zcel_core::NumberFormat::new("yyyy-mm-dd").format_in(n, system)
                        }
                        _ => value,
                    };
                    if let Some(Criteria::Custom { first, second, and }) = current {
                        let (op, value) = CustomOp::of(&first);
                        m.first_op = op;
                        m.first = TextBuffer::new(shown(value));
                        if let Some(second) = second {
                            let (op, value) = CustomOp::of(&second);
                            m.second_op = Some(op);
                            m.second = TextBuffer::new(shown(value));
                        }
                        m.and = and;
                    }
                });
            }
            Preset::Top => self.edit_filter_menu(cx, |m| {
                m.pane = Pane::Top;
                m.field = FilterField::Count;
                m.count.select_all();
            }),
        }
    }

    /// A text field of the menu; clicking it makes it the one typed into.
    fn filter_field(
        &self,
        field: FilterField,
        menu: &FilterMenu,
        placeholder: &'static str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let active = menu.field == field && self.filter_focus.is_focused(window);
        let buffer = match field {
            FilterField::Search => &menu.search,
            FilterField::First => &menu.first,
            FilterField::Second => &menu.second,
            FilterField::Count => &menu.count,
        };
        let content = if active {
            self.text_view(
                Surface::Field(TextTarget::Filter(field)),
                LINE_H,
                window,
                cx,
            )
        } else if buffer.text().is_empty() {
            div().text_color(colors::fg3()).child(placeholder)
        } else {
            div()
                .whitespace_nowrap()
                .child(SharedString::from(buffer.text().to_owned()))
        };
        div()
            .flex_1()
            .h(px(ITEM_H))
            .px_1()
            .flex()
            .items_center()
            .overflow_hidden()
            .bg(colors::bg1())
            .border_1()
            .border_color(if active {
                colors::stroke_focus()
            } else {
                colors::stroke_control()
            })
            .radius_medium()
            .cursor_text()
            .child(content)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.filter_focus, cx);
                    let same = this.filter_menu.as_ref().is_some_and(|m| m.field == field);
                    if same {
                        this.text_mouse_down(
                            Surface::Field(TextTarget::Filter(field)),
                            event,
                            window,
                            cx,
                        );
                    } else {
                        this.edit_filter_menu(cx, |m| m.field = field);
                    }
                }),
            )
    }

    /// The open filter menu, under its heading, over a backdrop that closes
    /// it when clicked.
    pub(super) fn render_filter_menu(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let filter = self
            .filter_menu
            .as_ref()
            .and_then(|m| self.state.filter_in(&m.scope));
        let still_open = self.filter_menu.as_ref().is_some_and(|m| {
            m.sheet == self.state.sheet() && filter.is_some_and(|f| f.range.contains_col(m.col))
        });
        if !still_open {
            self.filter_menu = None;
            return None;
        }
        let menu = self.filter_menu.as_ref()?;
        let col = menu.col;
        let header = filter?.header_row();

        let viewport = window.viewport_size();
        // The Custom AutoFilter is a dialog of its own, centred as Excel's
        // is; the rest drop down under the heading.
        let custom = menu.pane == Pane::Custom;
        let width = if custom { CUSTOM_W } else { MENU_W };
        let left = if custom {
            ((f32::from(viewport.width) - width) / 2.).max(0.)
        } else {
            (self.grid_left() + self.state.header_width() + self.state.col_offset(col))
                .clamp(0., (f32::from(viewport.width) - MENU_W).max(0.))
        };
        // Below the bars above the grid, the column headers, and the
        // heading row, wherever frozen and hidden rows put it.
        let top = if custom {
            self.bar_height() + 24.
        } else {
            self.grid_top() + self.state.header_height() + self.row_y(header + 1)
        };

        let separator = || {
            div()
                .my_1()
                .h(px(tokens::STROKE_THIN))
                .bg(colors::stroke1())
        };
        let body = match menu.pane {
            Pane::Values => self.render_filter_values(menu, window, cx),
            Pane::Custom => self.render_filter_custom(menu, window, cx),
            Pane::Top => self.render_filter_top(menu, window, cx),
        };
        let ok = Self::filter_button("OK", cx, Self::confirm_filter_menu);
        let cancel = Self::filter_button("Cancel", cx, Self::close_filter_menu);
        let panel =
            self.text_keys(
                super::a11y_shell::Access::new(gpui::accesskit::Role::Dialog, "AutoFilter")
                    .apply(div().id("filter-menu"))
                    .key_context(MENU_CONTEXT)
                    .track_focus(&self.filter_focus)
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(width))
                    .py_1()
                    .flex()
                    .flex_col()
                    .bg(colors::bg1())
                    .border_1()
                    .border_color(colors::stroke_accessible())
                    .radius_medium()
                    .elevation(tokens::SHADOW16)
                    .text_color(colors::fg1())
                    .occlude()
                    .type_body()
                    .child(body)
                    .child(separator())
                    .child(
                        div()
                            .px_2()
                            .py_1()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(ok)
                            .child(cancel),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            window.focus(&this.filter_focus, cx);
                            // A click beside an open list or popup closes it.
                            this.edit_filter_menu(cx, |m| {
                                m.op_list = None;
                                m.colors_at = None;
                            });
                        }),
                    )
                    .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                        this.confirm_filter_menu(window, cx)
                    }))
                    .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                        this.close_filter_menu(window, cx)
                    })),
                TextTarget::Filter(menu.field),
                cx,
            );
        let backdrop = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.close_filter_menu(window, cx);
                }),
            );
        let popup = self.render_color_popup(menu, cx);
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(backdrop)
                .child(panel)
                .children(popup),
        )
    }

    /// The values pane: sorting, the conditions row, the search box and
    /// the ticked list of values.
    fn render_filter_values(
        &self,
        menu: &FilterMenu,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let col = menu.col;
        let scope = menu.scope.clone();
        let action = |label: &'static str, descending: bool, cx: &mut Context<Self>| {
            let scope = scope.clone();
            Self::menu_item(cx).child(label).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.close_filter_menu(window, cx);
                    let mut result = Ok(());
                    let scope = scope.clone();
                    this.update(cx, |s| {
                        result = s.sort_filter_column_in(&scope, col, descending);
                    });
                    this.report(result);
                }),
            )
        };
        let kind_label = match menu.kind {
            FilterKind::Number => "Number Filters",
            FilterKind::Text => "Text Filters",
            FilterKind::Date => "Date Filters",
        };
        let presets = presets(menu.kind);
        let conditions_row = Self::menu_item(cx)
            .justify_between()
            .child(kind_label)
            .child(div().text_color(colors::fg3()).child("\u{203a}"))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let items = presets
                        .iter()
                        .map(|(label, preset)| (*label, *preset))
                        .collect::<Vec<_>>();
                    this.open_filter_presets(items, event.position, cx);
                }),
            );
        let shown = menu.shown();
        let all = Self::checkbox(
            "(Select All)",
            menu.all_checked(),
            |m| m.set_all(!m.all_checked()),
            cx,
        );
        let list = uniform_list(
            "filter-values",
            shown.len(),
            cx.processor(move |this, range: Range<usize>, _, cx| {
                let Some(menu) = &this.filter_menu else {
                    return Vec::new();
                };
                let shown = menu.shown();
                range
                    .filter_map(|r| shown.get(r).copied())
                    .map(|i| {
                        let label = menu.values[i].clone();
                        Self::checkbox(
                            label,
                            menu.checked[i],
                            move |m| m.checked[i] = !m.checked[i],
                            cx,
                        )
                    })
                    .collect()
            }),
        )
        .h(px(LIST_H.min(ITEM_H * shown.len().max(1) as f32)));
        let blanks = menu
            .blanks
            .filter(|_| menu.search.text().is_empty())
            .map(|on| {
                Self::checkbox(
                    "(Blanks)",
                    on,
                    |m| {
                        if let Some(b) = &mut m.blanks {
                            *b = !*b;
                        }
                    },
                    cx,
                )
            });
        // A filter by a condition, which the list cannot show: say what it
        // is and offer to clear it.
        let criteria = menu.criteria.clone().map(|text| {
            div()
                .px_2()
                .py_1()
                .type_body()
                .text_color(colors::fg3())
                .child(SharedString::from(format!("Filtered: {text}")))
        });
        let clear = (menu.criteria.is_some() || menu.filter().is_some()).then(|| {
            Self::menu_item(cx).child("Clear Filter").on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.apply_column_filter(None, window, cx);
                }),
            )
        });
        let separator = || {
            div()
                .my_1()
                .h(px(tokens::STROKE_THIN))
                .bg(colors::stroke1())
        };
        div()
            .flex()
            .flex_col()
            .child(action("Sort Ascending", false, cx))
            .child(action("Sort Descending", true, cx))
            .child(separator())
            .child(self.render_color_row(menu, cx))
            .child(conditions_row)
            .children(clear)
            .children(criteria)
            .child(separator())
            .child(div().px_2().py_1().flex().child(self.filter_field(
                FilterField::Search,
                menu,
                "Search",
                window,
                cx,
            )))
            .child(all)
            .child(list)
            .children(blanks)
    }

    /// Opens the presets of the conditions row as a popup menu beside it.
    fn open_filter_presets(
        &mut self,
        items: Vec<(&'static str, Preset)>,
        position: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.filter_presets = Some((items, position));
        cx.notify();
    }

    /// The popup of condition presets, when open.
    pub(super) fn render_filter_presets(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (items, position) = self.filter_presets.as_ref()?;
        let rows: Vec<Div> = items
            .iter()
            .map(|(label, preset)| {
                let preset = *preset;
                Self::menu_item(cx).child(*label).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.filter_presets = None;
                        this.pick_filter_preset(preset, window, cx);
                    }),
                )
            })
            .collect();
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.filter_presets = None;
                        cx.notify();
                    }),
                )
                .child(gpui::deferred(
                    gpui::anchored()
                        .position(*position)
                        .snap_to_window_with_margin(px(4.))
                        .child(
                            // The date presets run long: they scroll.
                            div()
                                .id("filter-presets")
                                .min_w(px(200.))
                                .max_h(px(PRESETS_MAX_H))
                                .overflow_y_scroll()
                                .py_1()
                                .flex()
                                .flex_col()
                                .bg(colors::bg1())
                                .border_1()
                                .border_color(colors::stroke_accessible())
                                .radius_medium()
                                .elevation(tokens::SHADOW16)
                                .text_color(colors::fg1())
                                .type_body()
                                .children(rows),
                        ),
                )),
        )
    }

    /// Excel's Custom AutoFilter dialog: "Show rows where" the column
    /// meets one condition, and or or another, each an operator from
    /// Excel's list and a value, with its hint on wildcards.
    fn render_filter_custom(
        &self,
        menu: &FilterMenu,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let kind = menu.kind;
        let open_list = menu.op_list;
        // An operator box: the chosen operator, a click away from the list.
        let op_box = |second: bool, current: Option<CustomOp>, cx: &mut Context<Self>| {
            let label = current.map_or("", |op| op.label(kind));
            let list = (open_list == Some(second)).then(|| {
                let mut items: Vec<Option<CustomOp>> = Vec::new();
                if second {
                    items.push(None);
                }
                items.extend(CustomOp::ALL.into_iter().map(Some));
                div()
                    .absolute()
                    .top(px(ITEM_H))
                    .left_0()
                    .w(px(200.))
                    .py_1()
                    .flex()
                    .flex_col()
                    .bg(colors::bg1())
                    .border_1()
                    .border_color(colors::stroke_accessible())
                    .radius_medium()
                    .elevation(tokens::SHADOW16)
                    .type_body()
                    .text_color(colors::fg1())
                    .occlude()
                    .children(items.into_iter().map(|op| {
                        Self::menu_item(cx)
                            .when(op == current, |d| d.text_color(colors::brand_fg()))
                            .child(op.map_or("\u{a0}", |op| op.label(kind)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.edit_filter_menu(cx, |m| {
                                        m.op_list = None;
                                        match (second, op) {
                                            (true, op) => m.second_op = op,
                                            (false, Some(op)) => m.first_op = op,
                                            (false, None) => {}
                                        }
                                    });
                                }),
                            )
                    }))
            });
            div()
                .relative()
                .w(px(200.))
                .h(px(ITEM_H))
                .px_1()
                .flex()
                .items_center()
                .justify_between()
                .border_1()
                .border_color(colors::stroke_control())
                .radius_medium()
                .cursor_pointer()
                .child(div().whitespace_nowrap().child(label))
                .child(div().text_color(colors::fg3()).child("\u{25be}"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.edit_filter_menu(cx, |m| {
                            m.op_list = if m.op_list == Some(second) {
                                None
                            } else {
                                Some(second)
                            };
                        });
                    }),
                )
                // Over the rows below it.
                .children(list.map(gpui::deferred))
        };
        let and_or = div()
            .flex()
            .gap_2()
            .child(super::dialog::choice("And", menu.and, cx, |this, _, cx| {
                this.edit_filter_menu(cx, |m| m.and = true);
            }))
            .child(super::dialog::choice("Or", !menu.and, cx, |this, _, cx| {
                this.edit_filter_menu(cx, |m| m.and = false);
            }));
        let condition = |second: bool, op: Option<CustomOp>, field: Div, cx: &mut Context<Self>| {
            div()
                .px_2()
                .flex()
                .gap_2()
                .items_center()
                .child(op_box(second, op, cx))
                .child(field)
        };
        let first_field = self.filter_field(FilterField::First, menu, "", window, cx);
        let second_field = self.filter_field(FilterField::Second, menu, "", window, cx);
        let first = condition(false, Some(menu.first_op), first_field, cx);
        let second = condition(true, menu.second_op, second_field, cx);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().px_2().semibold().child("Custom Autofilter"))
            .child(div().px_2().child("Show rows where"))
            .child(div().px_2().child(SharedString::from(menu.heading.clone())))
            .child(first)
            .child(div().px_2().child(and_or))
            .child(second)
            .child(
                div()
                    .px_2()
                    .pt_1()
                    .type_body()
                    .text_color(colors::fg3())
                    .child("Use ? to represent any single character")
                    .child("Use * to represent any series of characters"),
            )
    }

    /// The Filter by Color row: a popup of the column's colours and icons,
    /// greyed when its cells show none, as Excel's is.
    fn render_color_row(&self, menu: &FilterMenu, cx: &mut Context<Self>) -> Div {
        let c = &menu.colors;
        let any = c.fills.iter().any(Option::is_some)
            || c.fonts.iter().any(Option::is_some)
            || c.icons.iter().any(Option::is_some);
        let row = Self::menu_item(cx)
            .justify_between()
            .child("Filter by Color")
            .child(div().text_color(colors::fg3()).child("\u{203a}"));
        if !any {
            return row.text_color(colors::fg3()).cursor_default();
        }
        row.on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let at = event.position;
                this.edit_filter_menu(cx, |m| m.colors_at = Some(at));
            }),
        )
    }

    /// The Filter by Color popup: Excel's Filter by Cell Color, by Font
    /// Color and by Cell Icon, each with what the column shows.
    fn render_color_popup(
        &self,
        menu: &FilterMenu,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let at = menu.colors_at?;
        let c = &menu.colors;
        let swatch = |color: Option<Color>, font: bool| {
            let base = div()
                .w(px(28.))
                .h(px(14.))
                .flex()
                .items_center()
                .justify_center()
                .border_1()
                .border_color(colors::stroke1());
            match (color, font) {
                (Some(color), false) => base.bg(gpui::rgb(color.to_rgb())),
                (Some(color), true) => base
                    .text_color(gpui::rgb(color.to_rgb()))
                    .semibold()
                    .child("A"),
                (None, _) => base,
            }
        };
        let pick = |pick: ColorPick, label: Div, cx: &mut Context<Self>| {
            Self::menu_item(cx).gap_2().child(label).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let filter = ColumnFilter::by(pick.criteria());
                    this.apply_column_filter(Some(filter), window, cx);
                }),
            )
        };
        let heading = |text: &'static str| {
            div()
                .px_2()
                .pt_1()
                .type_body()
                .text_color(colors::fg3())
                .child(text)
        };
        let mut body = div().flex().flex_col();
        if c.fills.iter().any(Option::is_some) {
            body = body.child(heading("Filter by Cell Color"));
            for &fill in &c.fills {
                let label = match fill {
                    Some(_) => div().child(swatch(fill, false)),
                    None => div().child("No Fill"),
                };
                body = body.child(pick(ColorPick::Fill(fill), label, cx));
            }
        }
        if c.fonts.iter().any(Option::is_some) {
            body = body.child(heading("Filter by Font Color"));
            for &font in &c.fonts {
                let label = match font {
                    Some(_) => div().child(swatch(font, true)),
                    None => div().child("Automatic"),
                };
                body = body.child(pick(ColorPick::Font(font), label, cx));
            }
        }
        if let Some((style, _)) = c.icons.iter().flatten().next().copied() {
            body = body.child(heading("Filter by Cell Icon"));
            for icon in &c.icons {
                let (pick_as, label) = match *icon {
                    Some((style, index)) => {
                        let (glyph, color) = style.glyph(usize::from(index));
                        (
                            ColorPick::Icon(style, Some(index)),
                            div().text_color(gpui::rgb(color)).child(glyph),
                        )
                    }
                    None => (ColorPick::Icon(style, None), div().child("No Icon")),
                };
                body = body.child(pick(pick_as, label, cx));
            }
        }
        Some(gpui::deferred(
            gpui::anchored()
                .position(at)
                .snap_to_window_with_margin(px(4.))
                .child(
                    div()
                        .id("filter-colors")
                        .min_w(px(160.))
                        .max_h(px(PRESETS_MAX_H))
                        .overflow_y_scroll()
                        .py_1()
                        .bg(colors::bg1())
                        .border_1()
                        .border_color(colors::stroke_accessible())
                        .radius_medium()
                        .elevation(tokens::SHADOW16)
                        .text_color(colors::fg1())
                        .occlude()
                        .type_body()
                        .child(body),
                ),
        ))
    }

    /// The top (or bottom) so many items or percent.
    fn render_filter_top(&self, menu: &FilterMenu, window: &Window, cx: &mut Context<Self>) -> Div {
        let back = Self::menu_item(cx)
            .child("\u{2039} Back to values")
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.edit_filter_menu(cx, |m| {
                        m.pane = Pane::Values;
                        m.field = FilterField::Search;
                    });
                }),
            );
        let which = div()
            .flex()
            .gap_1()
            .child(super::dialog::choice("Top", menu.top, cx, |this, _, cx| {
                this.edit_filter_menu(cx, |m| m.top = true);
            }))
            .child(super::dialog::choice(
                "Bottom",
                !menu.top,
                cx,
                |this, _, cx| {
                    this.edit_filter_menu(cx, |m| m.top = false);
                },
            ));
        let unit = div()
            .flex()
            .gap_1()
            .child(super::dialog::choice(
                "Items",
                !menu.percent,
                cx,
                |this, _, cx| {
                    this.edit_filter_menu(cx, |m| m.percent = false);
                },
            ))
            .child(super::dialog::choice(
                "Percent",
                menu.percent,
                cx,
                |this, _, cx| {
                    this.edit_filter_menu(cx, |m| m.percent = true);
                },
            ));
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(back)
            .child(div().px_2().child(which))
            .child(div().px_2().flex().child(self.filter_field(
                FilterField::Count,
                menu,
                "10",
                window,
                cx,
            )))
            .child(div().px_2().child(unit))
    }

    fn filter_button(
        label: &'static str,
        cx: &mut Context<Self>,
        press: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Div {
        div()
            .px_3()
            .py_0p5()
            .radius_medium()
            .border_1()
            .border_color(colors::stroke_control())
            .cursor_pointer()
            .hover(|d| d.bg(colors::bg1_hover()))
            .child(label)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    press(this, window, cx);
                }),
            )
    }

    fn menu_item(_: &mut Context<Self>) -> Div {
        div()
            .h(px(ITEM_H))
            .px_2()
            .flex()
            .items_center()
            .cursor_pointer()
            .hover(|d| d.bg(colors::bg1_hover()))
    }

    /// A ticked or unticked row of the menu; clicking runs `toggle`.
    fn checkbox(
        label: impl Into<SharedString>,
        checked: bool,
        toggle: impl Fn(&mut FilterMenu) + 'static,
        cx: &mut Context<Self>,
    ) -> Div {
        let tick = div()
            .size(px(12.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .radius_medium()
            .border_1()
            .border_color(if checked {
                colors::brand_bg()
            } else {
                colors::fg3()
            })
            .type_body()
            .when(checked, |d| {
                d.bg(colors::brand_bg())
                    .text_color(colors::fg_on_brand())
                    .child("\u{2713}")
            });
        Self::menu_item(cx)
            .gap_2()
            .child(tick)
            .child(
                div()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(label.into()),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.edit_filter_menu(cx, &toggle);
                }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu(kind: FilterKind, first: &str, second: Option<&str>) -> FilterMenu {
        FilterMenu {
            sheet: zcel_core::Book::new().first_sheet(),
            scope: FilterScope::Sheet,
            col: 0,
            kind,
            values: Vec::new(),
            checked: Vec::new(),
            blanks: None,
            criteria: None,
            pane: Pane::Custom,
            search: TextBuffer::default(),
            field: FilterField::First,
            first_op: CustomOp::GreaterOrEqual,
            first: TextBuffer::new(first.to_owned()),
            and: true,
            second_op: second.map(|_| CustomOp::LessOrEqual),
            second: TextBuffer::new(second.unwrap_or_default().to_owned()),
            op_list: None,
            colors: FilterColors::default(),
            colors_at: None,
            heading: String::new(),
            top: true,
            percent: false,
            count: TextBuffer::default(),
        }
    }

    fn values(c: Criteria) -> Vec<String> {
        match c {
            Criteria::Custom { first, second, .. } => std::iter::once(first)
                .chain(second)
                .map(|c| c.value)
                .collect(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn typed_dates_and_numbers_become_the_numbers_excel_writes() {
        let system = DateSystem::From1900;
        // Between two dates: their serials, as Excel's Date Filters write.
        let m = menu(FilterKind::Date, "2026-03-01", Some("2026-03-19"));
        assert_eq!(
            values(m.custom_criteria(system).unwrap()),
            ["46082", "46100"]
        );
        let m = menu(FilterKind::Number, "1,000", None);
        assert_eq!(values(m.custom_criteria(system).unwrap()), ["1000"]);
        // Text stays as typed, wildcards and all.
        let m = menu(FilterKind::Text, " 1,000* ", None);
        assert_eq!(values(m.custom_criteria(system).unwrap()), ["1,000*"]);
        assert!(
            menu(FilterKind::Date, " ", None)
                .custom_criteria(system)
                .is_err()
        );
    }

    #[test]
    fn the_custom_autofilters_operators_write_what_excel_writes() {
        // Excel's Custom AutoFilter wrote these for the operators chosen
        // (dialogs.xlsx): begins with "ap" is "ap*", ends with "ch" is
        // "*ch", does not contain "an" is "<>*an*".
        let cases = [
            (CustomOp::BeginsWith, "ap", FilterOp::Equal, "ap*"),
            (CustomOp::EndsWith, "ch", FilterOp::Equal, "*ch"),
            (CustomOp::NotContains, "an", FilterOp::NotEqual, "*an*"),
            (CustomOp::NotBeginsWith, "p", FilterOp::NotEqual, "p*"),
            (CustomOp::Contains, "e", FilterOp::Equal, "*e*"),
            (CustomOp::NotEndsWith, "y", FilterOp::NotEqual, "*y"),
            (CustomOp::NotEqual, "p?ar", FilterOp::NotEqual, "p?ar"),
            (
                CustomOp::GreaterOrEqual,
                "70",
                FilterOp::GreaterOrEqual,
                "70",
            ),
        ];
        for (op, typed, written, value) in cases {
            let c = op.condition(typed);
            assert_eq!((c.op, c.value.as_str()), (written, value), "{op:?}");
            // Opened again, the dialog shows the operator and what was typed.
            assert_eq!(CustomOp::of(&c), (op, typed.to_owned()), "{op:?}");
        }
        // A wildcard escaped with ~ is the character itself.
        let c = Condition {
            op: FilterOp::Equal,
            value: "5~*".to_owned(),
        };
        assert_eq!(CustomOp::of(&c), (CustomOp::Equals, "5~*".to_owned()));
        assert_eq!(CustomOp::Greater.label(FilterKind::Date), "is after");
        assert_eq!(
            CustomOp::Greater.label(FilterKind::Number),
            "is greater than"
        );
        // A blank second operator, or no value for it, is one condition.
        let mut m = menu(FilterKind::Number, "30", Some(""));
        m.and = false;
        let Criteria::Custom { second, .. } = m.custom_criteria(DateSystem::From1900).unwrap()
        else {
            panic!()
        };
        assert_eq!(second, None);
    }

    #[test]
    fn every_conditions_row_ends_with_custom_filter() {
        for kind in [FilterKind::Number, FilterKind::Text, FilterKind::Date] {
            assert_eq!(presets(kind).last().map(|p| p.1), Some(Preset::Custom));
        }
    }

    #[test]
    fn the_date_filters_offer_what_excels_do() {
        let labels: Vec<&str> = presets(FilterKind::Date).iter().map(|p| p.0).collect();
        for label in [
            "Equals…",
            "Before…",
            "After…",
            "Between…",
            "Next Quarter",
            "Quarter 1",
            "December",
        ] {
            assert!(labels.contains(&label), "{label}");
        }
    }
}
